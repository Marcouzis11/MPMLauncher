use crate::{files, language::Message, network, progress::Meter};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::NamedTempFile;
use ureq::Agent;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const PREPARED: &str = "mpm-prepared.json";
const MANIFEST: &str = "manifest.json";
const LINKED_PACK: &str = "mpmMinecraftModpack";
const MOD_INVENTORY: &str = ".mpm-mods.json";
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mpm_downloads: Vec<LinkedFile>,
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

#[derive(Clone, Deserialize, Serialize)]
struct LinkedFile {
    path: String,
    url: String,
    sha256: String,
}

impl LinkedFile {
    fn validate(&self) -> Result<()> {
        let (folder, name) = self
            .path
            .split_once('/')
            .context("Falta la carpeta del archivo enlazado")?;
        let extension = match folder {
            "mods" => ".jar",
            "shaderpacks" => ".zip",
            _ => anyhow::bail!("Carpeta no admitida para una descarga: {folder}"),
        };
        ensure!(
            !name.contains('/') && name.ends_with(extension),
            "Ruta no admitida para una descarga: {}",
            self.path
        );
        files::zip_path(&self.path)?;
        network::https(&self.url)?;
        ensure!(
            self.url.starts_with("https://cdn.modrinth.com/data/")
                || self
                    .url
                    .starts_with("https://mediafilez.forgecdn.net/files/"),
            "Origen no admitido para una descarga: {}",
            self.path
        );
        ensure!(
            self.sha256.len() == 64 && self.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "SHA-256 inválido para {}",
            self.path
        );
        Ok(())
    }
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
        manifest.manifest_version == 1
            && match manifest.manifest_type.as_str() {
                "minecraftModpack" => manifest.mpm_downloads.is_empty(),
                LINKED_PACK => !manifest.mpm_downloads.is_empty(),
                _ => false,
            },
        "Formato de modpack incompatible"
    );
    let mut paths = HashSet::new();
    for linked in &manifest.mpm_downloads {
        linked.validate()?;
        ensure!(
            paths.insert(linked.path.to_ascii_lowercase()),
            "Descarga repetida: {}",
            linked.path
        );
    }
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

fn download_linked(
    http: &Agent,
    manifest: &Manifest,
    game: &Path,
    report: &impl Fn(Message),
) -> Result<()> {
    for file in &manifest.mpm_downloads {
        let target = game.join(files::zip_path(&file.path)?);
        ensure!(
            !target.exists(),
            "Archivo enlazado repetido en el ZIP: {}",
            file.path
        );
        let directory = target.parent().context("Falta la carpeta de descarga")?;
        fs::create_dir_all(directory)?;
        let label = target
            .file_name()
            .and_then(|name| name.to_str())
            .context("Nombre de archivo inválido")?;
        let temporary =
            network::download_progress(http, &file.url, directory, label, &|progress| {
                report(
                    Message::new(
                        format!("Descargando {label}..."),
                        format!("Downloading {label}..."),
                    )
                    .with_progress(progress),
                );
            })?;
        ensure!(
            files::sha256(temporary.path())?.eq_ignore_ascii_case(&file.sha256),
            "El SHA-256 de {label} no coincide"
        );
        temporary
            .persist_noclobber(&target)
            .with_context(|| format!("No se pudo instalar {label}"))?;
    }
    Ok(())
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
    report: &impl Fn(Message),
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
    let mut meter = Meter::new(Some(required.len() as u64));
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
            let (count, total) = (installed.len(), required.len());
            report(
                Message::new(
                    format!("Descargando mod {count} de {total}..."),
                    format!("Downloading mod {count} of {total}..."),
                )
                .with_progress(meter.snapshot()),
            );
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
            meter.advance(1);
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
    report: &impl Fn(Message),
) -> Result<()> {
    let (mut zip, manifest) = open(source)?;
    let components = manifest.components()?;
    let game = stage.join("minecraft");
    fs::create_dir_all(&game)?;
    let prepared = zip.by_name(PREPARED).is_ok();
    let overrides = format!("{}/", manifest.overrides.trim_end_matches('/'));
    let mut total = 0_u64;
    for index in 0..zip.len() {
        let file = zip.by_index_raw(index)?;
        if !file.is_dir()
            && (file.name().starts_with(&overrides)
                || (prepared && file.name().starts_with("mpm-mods/")))
        {
            total = total.saturating_add(file.size());
        }
    }
    let mut meter = Meter::new(Some(total));
    let extraction = |progress| {
        report(
            Message::new(
                "Instalando archivos del modpack...",
                "Installing modpack files...",
            )
            .with_progress(progress),
        );
    };
    extraction(meter.snapshot());
    {
        let mut on_read = |amount| {
            if let Some(progress) = meter.advance(amount) {
                extraction(progress);
            }
        };
        files::extract_progress(&mut zip, &game, &overrides, &mut on_read)?;
        if prepared {
            files::extract_progress(&mut zip, &game, "mpm-mods/", &mut on_read)?;
        }
    }
    extraction(meter.snapshot());
    if !prepared || !manifest.mpm_downloads.is_empty() {
        let http = network::agent();
        if !prepared {
            download_mods(&http, &manifest, &game, key, report)?;
        }
        download_linked(&http, &manifest, &game, report)?;
    }
    let mods = game.join("mods");
    let original = mod_names(&mods)?
        .into_iter()
        .map(|name| VerifiedMod::read(&mods, name))
        .collect::<Result<Vec<_>>>()?;
    files::atomic_write(&stage.join(MOD_INVENTORY), &serde_json::to_vec(&original)?)?;

    if old.is_dir() {
        report(Message::new(
            "Conservando mundos y preferencias...",
            "Keeping worlds and preferences...",
        ));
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

pub struct ModInventory {
    pub total: usize,
    pub original: Option<usize>,
    pub external: Vec<String>,
    pub missing: Vec<String>,
    pub changed: Vec<String>,
}

impl ModInventory {
    pub fn needs_repair(&self) -> bool {
        !self.missing.is_empty() || !self.changed.is_empty()
    }
}

#[derive(Deserialize, Serialize)]
struct VerifiedMod {
    name: String,
    size: u64,
    modified: Option<SystemTime>,
    sha256: String,
}

impl VerifiedMod {
    fn read(directory: &Path, name: String) -> Result<Self> {
        let path = directory.join(&name);
        let metadata = fs::metadata(&path)?;
        let sha256 = files::sha256(&path)?;
        Ok(Self {
            name,
            size: metadata.len(),
            modified: metadata.modified().ok(),
            sha256,
        })
    }

    fn matches(&self, path: &Path, verify_all: bool) -> Result<bool> {
        let metadata = fs::metadata(path)?;
        if self.size != metadata.len() {
            return Ok(false);
        }
        if !verify_all && self.modified.is_some() && self.modified == metadata.modified().ok() {
            return Ok(true);
        }
        Ok(files::sha256(path)? == self.sha256)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ExpectedMods {
    Verified(Vec<VerifiedMod>),
    Names(Vec<String>),
}

pub fn inventory(
    instance: &Path,
    archive: Option<&Path>,
    verify_all: bool,
) -> Result<ModInventory> {
    let directory = instance.join("minecraft/mods");
    let current = mod_names(&directory)?;
    let original = match fs::read(instance.join(MOD_INVENTORY)) {
        Ok(bytes) => Some(serde_json::from_slice::<ExpectedMods>(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => archive
            .map(mod_names_from_archive)
            .transpose()?
            .flatten()
            .map(ExpectedMods::Names),
        Err(error) => return Err(error.into()),
    };
    let present: HashMap<_, _> = current
        .iter()
        .map(|name| (name.to_ascii_lowercase(), name.as_str()))
        .collect();
    let expected: Vec<_> = match original.as_ref() {
        Some(ExpectedMods::Verified(mods)) => mods
            .iter()
            .map(|item| (item.name.as_str(), Some(item)))
            .collect(),
        Some(ExpectedMods::Names(names)) => {
            names.iter().map(|name| (name.as_str(), None)).collect()
        }
        None => Vec::new(),
    };
    let mut known = HashSet::new();
    let mut missing = Vec::new();
    let mut changed = Vec::new();
    for (name, verification) in &expected {
        if let Some(key) = mod_key(name) {
            if name.eq_ignore_ascii_case(&key) {
                if let Some(actual) = present.get(&key) {
                    if let Some(verification) = verification
                        && !verification.matches(&directory.join(actual), verify_all)?
                    {
                        changed.push((*name).to_owned());
                    }
                } else {
                    missing.push((*name).to_owned());
                }
            }
            known.insert(key);
        }
    }
    let external = if original.is_some() {
        current
            .iter()
            .filter(|name| mod_key(name).is_some_and(|name| !known.contains(&name)))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    Ok(ModInventory {
        total: current.len(),
        original: original.as_ref().map(|_| expected.len()),
        external,
        missing,
        changed,
    })
}

fn mod_key(filename: &str) -> Option<String> {
    let filename = filename.to_ascii_lowercase();
    let filename = filename.strip_suffix(".disabled").unwrap_or(&filename);
    filename.ends_with(".jar").then(|| filename.to_owned())
}

fn mod_names(directory: &Path) -> Result<Vec<String>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type()?.is_dir() && mod_key(&name).is_some() {
            names.push(name);
        }
    }
    names.sort_unstable_by_key(|name| name.to_ascii_lowercase());
    Ok(names)
}

fn mod_names_from_archive(path: &Path) -> Result<Option<Vec<String>>> {
    let (mut archive, manifest) = open(path)?;
    if archive.by_name(PREPARED).is_err() && manifest.files.iter().any(|file| file.required) {
        return Ok(None);
    }
    let overrides = format!("{}/mods/", manifest.overrides.trim_end_matches('/'));
    let mut names = Vec::new();
    for path in archive.file_names() {
        if let Some(name) = path
            .strip_prefix(&overrides)
            .or_else(|| path.strip_prefix("mpm-mods/mods/"))
            && !name.contains('/')
            && mod_key(name).is_some()
        {
            names.push(name.to_owned());
        }
    }
    names.extend(
        manifest
            .mpm_downloads
            .iter()
            .filter_map(|file| file.path.strip_prefix("mods/"))
            .map(str::to_owned),
    );
    Ok(Some(names))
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
