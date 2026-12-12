use crate::{
    catalog::{self, ArchivePolicy},
    files, pack,
    runtime::Portable,
};
use anyhow::Result;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn test_pack(
    path: &Path,
    name: &str,
    overrides: &[(&str, &[u8])],
    has_reference: bool,
) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    let entries = if has_reference {
        serde_json::json!([{ "projectID": 10, "fileID": 20, "required": true }])
    } else {
        serde_json::json!([])
    };
    let manifest = serde_json::json!({
        "name": name, "version": "1.0", "manifestType": "minecraftModpack", "manifestVersion": 1,
        "minecraft": { "version": "1.21.4", "modLoaders": [{ "id": "fabric-0.16.10", "primary": true }] },
        "overrides": "overrides",
        "files": entries,
    });
    zip.start_file("manifest.json", SimpleFileOptions::default())?;
    serde_json::to_writer(&mut zip, &manifest)?;
    for (path, contents) in overrides {
        zip.start_file(format!("overrides/{path}"), SimpleFileOptions::default())?;
        zip.write_all(contents)?;
    }
    zip.finish()?;
    Ok(())
}

#[test]
fn catalogue_installs_separate_instances_and_repairs_only_selected_pack() -> Result<()> {
    let temp = TempDir::new()?;
    let packs = temp.path().join("modpacks");
    fs::create_dir(&packs)?;
    test_pack(
        &packs.join("primero.zip"),
        "Primero",
        &[("config/pack.txt", b"primero"), ("mods/pack.jar", b"pack")],
        false,
    )?;
    test_pack(
        &packs.join("segundo.zip"),
        "Segundo",
        &[("config/pack.txt", b"segundo")],
        false,
    )?;
    let app = Portable::new(temp.path().to_owned())?;
    let entries = catalog::load(temp.path(), true).entries;
    assert_eq!(entries.len(), 2);
    assert_eq!(catalog::publish(&packs)?, 2);
    for entry in &entries {
        app.setup(entry, ArchivePolicy::Reuse, &|_| {})?;
    }
    let first = app.instance("primero").join("minecraft");
    let second = app.instance("segundo").join("minecraft");
    assert_eq!(fs::read(first.join("config/pack.txt"))?, b"primero");
    assert_eq!(fs::read(second.join("config/pack.txt"))?, b"segundo");
    fs::write(first.join("mods/incompatible.jar"), b"custom")?;
    fs::write(first.join("config/pack.txt"), b"damaged")?;
    fs::create_dir_all(first.join("saves/mi-mundo"))?;
    fs::write(first.join("saves/mi-mundo/level.dat"), b"world")?;

    app.setup(&entries[0], ArchivePolicy::Redownload, &|_| {})?;
    assert_eq!(fs::read(first.join("saves/mi-mundo/level.dat"))?, b"world");
    assert_eq!(fs::read(first.join("config/pack.txt"))?, b"primero");
    assert_eq!(fs::read(first.join("mods/pack.jar"))?, b"pack");
    assert!(!first.join("mods/incompatible.jar").exists());
    assert_eq!(fs::read(second.join("config/pack.txt"))?, b"segundo");
    let backup = fs::read_dir(app.data.join("backups"))?
        .next()
        .unwrap()?
        .path();
    assert!(backup.join("minecraft/mods/incompatible.jar").is_file());
    assert_eq!(
        app.installed(&entries[0]).as_deref(),
        Some(entries[0].fingerprint())
    );

    fs::write(packs.join("primero.zip"), b"corrupted download")?;
    assert!(
        app.setup(&entries[0], ArchivePolicy::Reuse, &|_| {})
            .is_err()
    );
    assert_eq!(fs::read(first.join("saves/mi-mundo/level.dat"))?, b"world");
    let library = catalog::load(temp.path(), true);
    let installed_only = library
        .entries
        .iter()
        .find(|entry| entry.id == "primero")
        .unwrap();
    assert!(installed_only.installed_only);
    assert_eq!(installed_only.minecraft, "1.21.4");
    assert_eq!(installed_only.fingerprint(), entries[0].fingerprint());
    Ok(())
}

#[test]
fn update_restores_required_mods_and_keeps_existing_worlds() -> Result<()> {
    let temp = TempDir::new()?;
    let packs = temp.path().join("modpacks");
    fs::create_dir(&packs)?;
    let zip = packs.join("create-plus.zip");
    test_pack(
        &zip,
        "Create+",
        &[
            ("mods/missing.jar", b"required"),
            ("mods/changed.jar", b"v1"),
        ],
        false,
    )?;
    let app = Portable::new(temp.path().to_owned())?;
    let initial = catalog::load(temp.path(), true).entries.remove(0);
    app.setup(&initial, ArchivePolicy::Reuse, &|_| {})?;
    let game = app.instance("create-plus").join("minecraft");
    fs::create_dir_all(game.join("saves/demo"))?;
    fs::write(game.join("saves/demo/level.dat"), b"world")?;
    fs::remove_file(game.join("mods/missing.jar"))?;
    fs::write(game.join("mods/changed.jar"), b"v0")?;
    fs::write(game.join("mods/custom.jar"), b"custom")?;

    let inventory = app.mod_inventory(&initial, true)?;
    assert_eq!(inventory.missing, ["missing.jar"]);
    assert_eq!(inventory.changed, ["changed.jar"]);
    assert_eq!(inventory.external, ["custom.jar"]);
    assert!(inventory.needs_repair());

    test_pack(
        &zip,
        "Create+",
        &[
            ("mods/missing.jar", b"required"),
            ("mods/changed-v2.jar", b"v2"),
        ],
        false,
    )?;
    let latest = catalog::load(temp.path(), true).entries.remove(0);
    assert_ne!(
        app.installed(&latest).as_deref(),
        Some(latest.fingerprint())
    );
    app.setup(&latest, ArchivePolicy::Reuse, &|_| {})?;

    assert_eq!(
        app.installed(&latest).as_deref(),
        Some(latest.fingerprint())
    );
    assert!(!app.mod_inventory(&latest, true)?.needs_repair());
    assert!(!game.join("mods/changed.jar").exists());
    assert_eq!(fs::read(game.join("mods/changed-v2.jar"))?, b"v2");
    assert_eq!(fs::read(game.join("saves/demo/level.dat"))?, b"world");
    Ok(())
}

#[test]
fn prepared_curseforge_pack_installs_its_referenced_mods_without_api_key() -> Result<()> {
    let temp = TempDir::new()?;
    let input = temp.path().join("export.zip");
    let output = temp.path().join("prepared.zip");
    let mods = temp.path().join("instance/mods");
    fs::create_dir_all(&mods)?;
    fs::write(mods.join("example.jar"), b"mod contents")?;
    test_pack(
        &input,
        "CurseForge",
        &[("config/example.txt", b"config")],
        true,
    )?;
    let missing_key = pack::install(
        &input,
        &temp.path().join("raw"),
        &temp.path().join("old"),
        "Example",
        None,
        &|_| {},
    );
    assert!(missing_key.is_err());
    pack::prepare(&input, &mods, &output)?;
    let stage = temp.path().join("stage");
    pack::install(
        &output,
        &stage,
        &temp.path().join("old"),
        "Example",
        None,
        &|_| {},
    )?;
    assert_eq!(
        fs::read(stage.join("minecraft/mods/example.jar"))?,
        b"mod contents"
    );
    assert_eq!(
        fs::read(stage.join("minecraft/config/example.txt"))?,
        b"config"
    );
    let profile: serde_json::Value =
        serde_json::from_slice(&fs::read(stage.join("mmc-pack.json"))?)?;
    assert_eq!(profile["components"][0]["version"], "1.21.4");
    assert_eq!(
        profile["components"][1]["uid"],
        "net.fabricmc.fabric-loader"
    );
    assert_eq!(profile["components"][1]["version"], "0.16.10");
    Ok(())
}

#[test]
fn rejects_windows_aliases_and_zip_traversal() -> Result<()> {
    for invalid in [
        "../bad",
        "/absolute",
        "mods/./file",
        "mods/config.txt:stream",
        "mods/CON.jar",
        "dir./bad",
        r"mods\bad",
    ] {
        assert!(files::zip_path(invalid).is_err(), "{invalid}");
    }
    let temp = TempDir::new()?;
    let archive = temp.path().join("bad.zip");
    test_pack(&archive, "Bad pack", &[("../../bad", b"escaped")], false)?;
    assert!(
        pack::install(
            &archive,
            &temp.path().join("stage"),
            &temp.path().join("old"),
            "Bad pack",
            None,
            &|_| {}
        )
        .is_err()
    );
    assert!(!temp.path().join("bad").exists());
    let blob = temp.path().join("blob");
    fs::write(&blob, b"hello\n")?;
    assert_eq!(
        files::git_blob_sha1(&blob)?,
        "ce013625030ba8dba906f756967f9e9ca394464a"
    );
    Ok(())
}

#[test]
fn linked_modpack_rejects_paths_outside_mods_and_shaderpacks() -> Result<()> {
    let temp = TempDir::new()?;
    let archive = temp.path().join("linked.zip");
    let mut zip = ZipWriter::new(File::create(&archive)?);
    zip.start_file("manifest.json", SimpleFileOptions::default())?;
    serde_json::to_writer(
        &mut zip,
        &serde_json::json!({
            "name": "Linked", "version": "1.0", "manifestType": "mpmMinecraftModpack", "manifestVersion": 1,
            "minecraft": { "version": "1.21.1", "modLoaders": [{ "id": "neoforge-21.1.233", "primary": true }] },
            "overrides": "overrides", "files": [],
            "mpmDownloads": [{
                "path": "mods/../options.txt",
                "url": "https://cdn.modrinth.com/data/test",
                "sha256": "0".repeat(64),
            }],
        }),
    )?;
    zip.finish()?;
    assert!(pack::manifest(&archive).is_err());
    Ok(())
}
