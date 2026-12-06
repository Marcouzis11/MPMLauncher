use crate::{files, network};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use ureq::Agent;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const PREPARED: &str = "mpm-prepared.json";
const MANIFEST: &str = "manifest.json";
const PERSONAL: &[&str] = &[
    "saves",
    "screenshots",
    "options.txt",
    "servers.dat",
    "servers.dat_old",
];

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub minecraft: Minecraft,
    pub overrides: String,
    files: Vec<Dependency>,
    manifest_type: String,
    manifest_version: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Minecraft {
    pub version: String,
    pub mod_loaders: Vec<ModLoader>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ModLoader {
    id: String,
    primary: bool,
}

#[derive(Clone, Deserialize, Serialize)]
struct Dependency {
    #[serde(rename = "projectID")]
    project_id: u64,
    #[serde(rename = "fileID")]
    file_id: u64,
    required: bool,
}

#[derive(Clone)]
pub struct Components {
    pub game: String,
    pub loader: Option<(&'static str, &'static str, String)>,
}

const LOADERS: [(&str, &str, &str); 4] = [
    ("forge", "net.minecraftforge", "Forge"),
    ("neoforge", "net.neoforged", "NeoForge"),
    ("fabric", "net.fabricmc.fabric-loader", "Fabric"),
    ("quilt", "org.quiltmc.quilt-loader", "Quilt"),
];

impl Components {
    pub fn from_instance(instance: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct Instance {
            components: Vec<Component>,
        }

        #[derive(Deserialize)]
        struct Component {
            uid: String,
            version: String,
        }

        let Instance { components } =
            serde_json::from_reader(BufReader::new(File::open(instance.join("mmc-pack.json"))?))
                .context("No se pudo leer la versión instalada del modpack")?;
        let mut game = None;
        let mut loader = None;
        for component in components {
            ensure!(
                valid_version(&component.version),
                "Versión instalada inválida"
            );
            if component.uid == "net.minecraft" {
                game = Some(component.version);
            } else {
                let &(_, uid, name) = LOADERS
                    .iter()
                    .find(|(_, uid, _)| *uid == component.uid)
                    .with_context(|| format!("Cargador no compatible: {}", component.uid))?;
                ensure!(loader.is_none(), "La instancia contiene más de un cargador");
                loader = Some((uid, name, component.version));
            }
        }
        Ok(Self {
            game: game.context("Falta la versión de Minecraft en la instancia")?,
            loader,
        })
    }
}

impl Manifest {
    pub fn components(&self) -> Result<Components> {
        ensure!(
            valid_version(&self.minecraft.version),
            "Versión de Minecraft inválida"
        );
        let primary = self
            .minecraft
            .mod_loaders
            .iter()
            .find(|loader| loader.primary)
            .or_else(|| self.minecraft.mod_loaders.first());
        let loader = if let Some(primary) = primary {
            let (key, version) = primary.id.split_once('-').context("Cargador inválido")?;
            let &(_, uid, display) = LOADERS
                .iter()
                .find(|(loader, _, _)| *loader == key)
                .with_context(|| format!("Cargador no compatible: {key}"))?;
            ensure!(valid_version(version), "Versión del cargador inválida");
            Some((uid, display, version.to_owned()))
        } else {
            None
        };
        Ok(Components {
            game: self.minecraft.version.clone(),
            loader,
        })
    }
}

fn valid_version(version: &str) -> bool {
    version.len() <= 95
        && version
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".+_-".contains(&byte))
}

fn open(path: &Path) -> Result<(ZipArchive<File>, Manifest)> {
    let mut zip = ZipArchive::new(File::open(path)?)
        .with_context(|| format!("ZIP inválido: {}", path.display()))?;
    let manifest: Manifest =
        network::parse_json(zip.by_name(MANIFEST).context(
            "El ZIP debe ser una exportación de cliente de CurseForge con manifest.json",
        )?)?;
    ensure!(
        manifest.manifest_type == "minecraftModpack" && manifest.manifest_version == 1,
        "Formato de exportación de CurseForge incompatible"
    );
    ensure!(
        !manifest.name.trim().is_empty()
            && !manifest.name.chars().any(char::is_control)
            && !manifest.version.trim().is_empty()
            && !manifest.version.chars().any(char::is_control),
        "El manifest.json necesita un nombre y una versión"
    );
    files::zip_path(&manifest.overrides)?;
    manifest.components()?;
    Ok((zip, manifest))
}

pub fn manifest(path: &Path) -> Result<Manifest> {
    Ok(open(path)?.1)
}

#[derive(Deserialize)]
struct ApiResult {
    data: Vec<CurseFile>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseFile {
    id: u64,
    mod_id: u64,
    file_name: String,
    download_url: Option<String>,
    file_length: u64,
    hashes: Vec<CurseHash>,
}
#[derive(Deserialize)]
struct CurseHash {
    algo: u8,
    value: String,
}

fn download_mods(
    http: &Agent,
    manifest: &Manifest,
    game: &Path,
    key: Option<&str>,
    report: &impl Fn(String),
) -> Result<()> {
    let required: Vec<_> = manifest.files.iter().filter(|file| file.required).collect();
    if required.is_empty() {
        return Ok(());
    }
    let api_key = key.filter(|key| !key.trim().is_empty()).context(
        "Este ZIP referencia mods de CurseForge. Usa una edición preparada del pack o configura una clave personal de la API de CurseForge.",
    )?;
    let mods = game.join("mods");
    fs::create_dir_all(&mods)?;
    let mut installed = HashSet::new();
    for batch in required.chunks(50) {
        let ids: Vec<_> = batch.iter().map(|file| file.file_id).collect();
        let body = serde_json::to_string(&serde_json::json!({ "fileIds": ids }))?;
        let mut reply = http
            .post("https://api.curseforge.com/v1/mods/files")
            .config()
            .max_redirects(0)
            .build()
            .header("x-api-key", api_key)
            .header("Content-Type", "application/json")
            .send(body.as_str())
            .map_err(|error| match error {
                ureq::Error::StatusCode(status) => anyhow::anyhow!(
                    "CurseForge respondió HTTP {status}. Revisa el acceso de la clave a la API."
                ),
                _ => anyhow::anyhow!("No se pudo consultar la API de CurseForge"),
            })?;
        let result: ApiResult = network::parse_json(reply.body_mut().as_reader())?;
        let metadata: HashMap<_, _> = result
            .data
            .into_iter()
            .map(|file| ((file.mod_id, file.id), file))
            .collect();
        for dep in batch {
            let file = metadata
                .get(&(dep.project_id, dep.file_id))
                .with_context(|| {
                    format!(
                        "CurseForge no devolvió el archivo {} del proyecto {}",
                        dep.file_id, dep.project_id
                    )
                })?;
            let url = file.download_url.as_deref()
                .with_context(|| format!("{} requiere descarga manual porque CurseForge restringe su distribución por API.", file.file_name))?;
            let name = files::zip_path(&file.file_name)?;
            ensure!(
                name.components().count() == 1
                    && name
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("jar")),
                "Nombre de mod inválido: {}",
                file.file_name
            );
            ensure!(
                installed.insert(file.file_name.to_ascii_lowercase()),
                "Mod duplicado: {}",
                file.file_name
            );
            report(format!(
                "Descargando {} de {} mods…",
                installed.len(),
                required.len()
            ));
            let download = network::download(http, url, &mods, &file.file_name)?;
            let expected = file
                .hashes
                .iter()
                .find(|hash| hash.algo == 1)
                .context("CurseForge no devolvió un SHA-1")?;
            let mut sha1 = Sha1::new();
            let bytes = io::copy(&mut BufReader::new(download.reopen()?), &mut sha1)?;
            ensure!(
                bytes == file.file_length
                    && format!("{:x}", sha1.finalize()).eq_ignore_ascii_case(&expected.value),
                "El tamaño o SHA-1 de {} no coincide",
                file.file_name
            );
            download
                .persist_noclobber(mods.join(name))
                .context("El mod ya está incluido en overrides")?;
        }
    }
    Ok(())
}

pub fn install(
    source: &Path,
    stage: &Path,
    old: &Path,
    title: &str,
    key: Option<&str>,
    report: &impl Fn(String),
) -> Result<()> {
    let (mut zip, manifest) = open(source)?;
    let components = manifest.components()?;
    let game = stage.join("minecraft");
    fs::create_dir_all(&game)?;
    report("Extrayendo configuración y archivos del modpack…".into());
    files::extract(
        &mut zip,
        &game,
        &format!("{}/", manifest.overrides.trim_end_matches('/')),
    )?;
    let prepared = zip.by_name(PREPARED).is_ok();
    if prepared {
        files::extract(&mut zip, &game, "mpm-mods/")?;
    } else {
        download_mods(&network::agent(), &manifest, &game, key, report)?;
    }

    if old.is_dir() {
        report("Conservando mundos y preferencias del jugador…".into());
        for filename in PERSONAL {
            let source = old.join("minecraft").join(filename);
            let source = if source.exists() {
                source
            } else {
                old.join(".minecraft").join(filename)
            };
            if source.exists() {
                files::copy_tree(&source, &game.join(filename))?;
            }
        }
    }

    let mut entries = vec![serde_json::json!({
        "uid": "net.minecraft", "version": components.game, "important": true
    })];
    if let Some((uid, _, version)) = components.loader {
        entries.push(serde_json::json!({ "uid": uid, "version": version }));
    }
    files::atomic_write(
        &stage.join("mmc-pack.json"),
        &serde_json::to_vec_pretty(&serde_json::json!({
            "formatVersion": 1, "components": entries
        }))?,
    )?;
    files::atomic_write(
        &stage.join("instance.cfg"),
        format!("InstanceType=OneSix\nname={title}\nOverrideJavaLocation=false\n").as_bytes(),
    )?;
    Ok(())
}

pub fn prepare(input: &Path, installed_mods: &Path, output: &Path) -> Result<()> {
    let (mut original, manifest) = open(input)?;
    ensure!(
        !output.exists(),
        "La salida ya existe: {}",
        output.display()
    );
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    let mut zip = ZipWriter::new(temporary.as_file_mut());
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    zip.start_file(MANIFEST, options)?;
    serde_json::to_writer(&mut zip, &manifest)?;
    zip.start_file(PREPARED, options)?;
    zip.write_all(br#"{"format":1}"#)?;
    let prefix = format!("{}/", manifest.overrides.trim_end_matches('/'));
    let mut overrides = HashSet::new();
    for index in 0..original.len() {
        let mut entry = original.by_index(index)?;
        if entry.is_dir() || !entry.name().starts_with(&prefix) {
            continue;
        }
        ensure!(!entry.is_symlink(), "No se admiten enlaces en el ZIP");
        let relative = &entry.name()[prefix.len()..];
        files::zip_path(relative)?;
        overrides.insert(relative.to_ascii_lowercase());
        zip.start_file(entry.name(), options)?;
        io::copy(&mut entry, &mut zip)?;
    }
    let mut mods: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(installed_mods).context("La carpeta de mods de origen no existe")? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            && entry.file_type()?.is_file()
            && !files::is_link(&entry.metadata()?)
        {
            mods.push(path);
        }
    }
    ensure!(
        manifest.files.iter().all(|file| !file.required) || !mods.is_empty(),
        "La carpeta no contiene mods .jar"
    );
    mods.sort();
    for source in mods {
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .context("Nombre de mod inválido")?;
        files::zip_path(name)?;
        if overrides.contains(&format!("mods/{}", name.to_ascii_lowercase())) {
            continue;
        }
        zip.start_file(format!("mpm-mods/mods/{name}"), options)?;
        io::copy(&mut File::open(source)?, &mut zip)?;
    }
    zip.finish()?;
    temporary
        .persist_noclobber(output)
        .context("No se pudo guardar el pack preparado")?;
    Ok(())
}
