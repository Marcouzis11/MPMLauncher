use crate::{files, network, pack};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
};
use ureq::Agent;

const DIRECTORY: &str =
    "https://api.github.com/repos/Marcouzis11/MPMLauncher/contents/modpacks?ref=main";
const REPO: &str = "https://raw.githubusercontent.com/Marcouzis11/MPMLauncher/main/modpacks";
const VPS_CATALOG: &str = "https://srv921711.hstgr.cloud/modpacks/catalog.json";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArchivePolicy {
    Reuse,
    Redownload,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub minecraft: String,
    #[serde(default)]
    pub loader: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    git_blob_sha1: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(skip)]
    pub installed_only: bool,
    #[serde(skip)]
    local: Option<PathBuf>,
}

impl Entry {
    fn validate(&self) -> Result<()> {
        let id_is_valid = self.id.len() <= 60
            && self
                .id
                .bytes()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric())
            && self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && !self.id.ends_with('-');
        let filename = format!("{}.zip", self.id);
        ensure!(
            id_is_valid && files::zip_path(&filename).is_ok(),
            "ID de modpack inválido: {}",
            self.id
        );
        ensure!(
            (self.sha256.is_empty() && is_hex(&self.git_blob_sha1, 40))
                || (is_hex(&self.sha256, 64)
                    && (self.git_blob_sha1.is_empty() || is_hex(&self.git_blob_sha1, 40))),
            "Identificador de archivo inválido para {}",
            self.id
        );
        ensure!(!self.name.trim().is_empty(), "Nombre vacío en el catálogo");
        for label in [&self.name, &self.version, &self.minecraft, &self.loader] {
            ensure!(
                !label.chars().any(char::is_control),
                "Datos de catálogo inválidos para {}",
                self.id
            );
        }
        for url in [&self.url, &self.logo].into_iter().flatten() {
            network::https(url)?;
        }
        Ok(())
    }

    fn from_instance(path: &Path, downloads: &Path) -> Option<Self> {
        if !path.join("minecraft").is_dir() {
            return None;
        }
        let components = pack::Components::from_instance(path).ok()?;
        let id = path.file_name()?.to_str()?.to_owned();
        let revision = fs::read_to_string(path.join(".mpm-revision")).ok()?;
        if !is_hex(&revision, 40) && !is_hex(&revision, 64) {
            return None;
        }
        let name = fs::read_to_string(path.join("instance.cfg"))
            .ok()
            .and_then(|config| {
                config
                    .lines()
                    .find_map(|line| line.strip_prefix("name="))
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| id.replace('-', " "));
        let local = downloads.join(format!("{}.zip", revision.to_ascii_lowercase()));
        let local = local.is_file().then_some(local);
        let entry = Self {
            id,
            name,
            version: String::new(),
            minecraft: components.game,
            loader: components.loader.map_or_else(
                || "Vanilla".into(),
                |(_, name, version)| format!("{name} {version}"),
            ),
            sha256: if is_hex(&revision, 64) {
                revision.clone()
            } else {
                String::new()
            },
            git_blob_sha1: if is_hex(&revision, 40) {
                revision
            } else {
                String::new()
            },
            url: None,
            logo: None,
            installed_only: local.is_none(),
            local,
        };
        entry.validate().ok()?;
        Some(entry)
    }

    pub fn fingerprint(&self) -> &str {
        if self.git_blob_sha1.is_empty() {
            &self.sha256
        } else {
            &self.git_blob_sha1
        }
    }

    fn verify(&self, path: &Path) -> Result<bool> {
        if !self.sha256.is_empty() {
            return Ok(files::sha256(path)?.eq_ignore_ascii_case(&self.sha256));
        }
        Ok(files::git_blob_sha1(path)?.eq_ignore_ascii_case(&self.git_blob_sha1))
    }

    pub fn archive(
        &self,
        data: &Path,
        http: &Agent,
        policy: ArchivePolicy,
        report: &impl Fn(String),
    ) -> Result<PathBuf> {
        ensure!(
            !self.installed_only,
            "No está disponible el ZIP de este modpack."
        );
        if let Some(local) = &self.local
            && (policy == ArchivePolicy::Reuse || self.url.is_none())
        {
            ensure!(
                self.verify(local)?,
                "El ZIP local cambió. Actualiza el catálogo antes de instalar."
            );
            return Ok(local.clone());
        }
        let directory = data.join("downloads");
        fs::create_dir_all(&directory)?;
        let current = directory.join(format!("{}.zip", self.fingerprint().to_ascii_lowercase()));
        if policy == ArchivePolicy::Reuse && current.is_file() && self.verify(&current)? {
            return Ok(current);
        }
        let default_url = format!("{REPO}/{}.zip", self.id);
        let url = self.url.as_deref().unwrap_or(&default_url);
        report(format!("Descargando el ZIP de {}…", self.name));
        let temporary = network::download(http, url, &directory, &self.name)?;
        ensure!(
            self.verify(temporary.path())?,
            "El archivo descargado no coincide con el catálogo. Actualiza y vuelve a intentarlo."
        );
        temporary
            .persist(&current)
            .context("No se pudo guardar la descarga")?;
        Ok(current)
    }
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Deserialize)]
struct GitHubFile {
    name: String,
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

fn load_remote() -> Result<Vec<Entry>> {
    let http = network::agent();
    let vps = network::json::<Vec<Entry>>(&http, VPS_CATALOG).and_then(|entries| {
        validate(&entries)?;
        ensure!(
            entries.iter().all(|entry| entry.url.is_some()),
            "El catálogo de la VPS contiene modpacks sin enlace de descarga."
        );
        Ok(entries)
    });
    let github = load_github(&http);
    match (vps, github) {
        (Ok(vps), Ok(mut github)) => {
            let vps_ids: HashSet<_> = vps.iter().map(|entry| entry.id.as_str()).collect();
            github.retain(|entry| !vps_ids.contains(entry.id.as_str()));
            github.extend(vps);
            Ok(github)
        }
        (Ok(vps), Err(_)) => Ok(vps),
        (Err(_), Ok(github)) if !github.is_empty() => Ok(github),
        (Err(error), _) => Err(error),
    }
}

fn load_github(http: &Agent) -> Result<Vec<Entry>> {
    let index =
        network::json::<Vec<Entry>>(http, &format!("{REPO}/catalog.json")).and_then(|entries| {
            validate(&entries)?;
            Ok(entries)
        });
    let files = match network::json::<Vec<GitHubFile>>(http, DIRECTORY) {
        Ok(files) => files,
        Err(error) => return index.or(Err(error)),
    };
    let mut metadata: HashMap<_, _> = index
        .unwrap_or_default()
        .into_iter()
        .map(|entry| (entry.id.clone(), entry))
        .collect();
    let logos: HashSet<_> = files
        .iter()
        .filter(|file| file.kind == "file")
        .filter_map(|file| file.name.strip_suffix(".png").map(str::to_owned))
        .collect();
    let mut entries = Vec::new();
    for file in files {
        if file.kind != "file" {
            continue;
        }
        let Some(id) = file.name.strip_suffix(".zip") else {
            continue;
        };
        let logo = logos.contains(id).then(|| format!("{REPO}/{id}.png"));
        if let Some(mut entry) = metadata.remove(id) {
            if entry.url.is_some() || entry.git_blob_sha1.eq_ignore_ascii_case(&file.sha) {
                entry.logo = entry.logo.or(logo);
                entries.push(entry);
                continue;
            }
        }
        let entry = Entry {
            id: id.to_owned(),
            name: id.replace('-', " "),
            version: String::new(),
            minecraft: String::new(),
            loader: String::new(),
            sha256: String::new(),
            git_blob_sha1: file.sha,
            url: None,
            logo,
            installed_only: false,
            local: None,
        };
        if entry.validate().is_ok() {
            entries.push(entry);
        }
    }
    entries.extend(
        metadata
            .into_values()
            .filter(|entry| entry.url.is_some())
            .map(|mut entry| {
                if entry.logo.is_none() && logos.contains(&entry.id) {
                    entry.logo = Some(format!("{REPO}/{}.png", entry.id));
                }
                entry
            }),
    );
    validate(&entries)?;
    Ok(entries)
}

fn read_local(path: &Path) -> Result<Entry> {
    let manifest = pack::manifest(path)?;
    let components = manifest.components()?;
    let loader = components
        .loader
        .as_ref()
        .map(|(_, name, version)| format!("{name} {version}"))
        .unwrap_or_else(|| "Vanilla".into());
    let id = path
        .file_stem()
        .and_then(|name| name.to_str())
        .context("Nombre de ZIP inválido")?
        .to_owned();
    let entry = Entry {
        id,
        name: manifest.name,
        version: manifest.version,
        minecraft: components.game,
        loader,
        sha256: files::sha256(path)?,
        git_blob_sha1: files::git_blob_sha1(path)?,
        url: None,
        logo: None,
        installed_only: false,
        local: Some(path.to_owned()),
    };
    entry.validate()?;
    Ok(entry)
}

fn archives(folder: &Path) -> Result<Vec<PathBuf>> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|extension| extension == "zip")
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn validate(entries: &[Entry]) -> Result<()> {
    let mut seen = HashSet::new();
    for entry in entries {
        entry.validate()?;
        ensure!(
            seen.insert(&entry.id),
            "El catálogo repite el ID {}",
            entry.id
        );
    }
    Ok(())
}

pub fn publish(folder: &Path) -> Result<usize> {
    let entries: Vec<_> = archives(folder)?
        .iter()
        .map(|path| {
            let mut entry = read_local(path)?;
            if path.with_extension("png").is_file() {
                entry.logo = Some(format!("{REPO}/{}.png", entry.id));
            }
            Ok(entry)
        })
        .collect::<Result<_>>()?;
    validate(&entries)?;
    files::atomic_write(
        &folder.join("catalog.json"),
        &serde_json::to_vec_pretty(&entries)?,
    )?;
    Ok(entries.len())
}

pub struct Catalog {
    pub entries: Vec<Entry>,
    pub notice: String,
}

pub fn load(root: &Path, local_only: bool) -> Catalog {
    let mut notices = Vec::new();
    let mut entries = HashMap::new();
    let cache = root.join("data").join("catalog.json");
    if !local_only {
        let available = match load_remote() {
            Ok(remote) => {
                if let Ok(bytes) = serde_json::to_vec_pretty(&remote) {
                    if let Err(error) = files::atomic_write(&cache, &bytes) {
                        notices.push(format!("No se pudo guardar el catálogo: {error:#}"));
                    }
                }
                remote
            }
            Err(error) => {
                let unpublished = error
                    .downcast_ref::<ureq::Error>()
                    .is_some_and(|error| matches!(error, ureq::Error::StatusCode(404)));
                if cache.is_file() {
                    notices.push(
                        "Catálogo sin conexión. Se muestra la última versión guardada.".into(),
                    );
                    File::open(&cache)
                        .ok()
                        .and_then(|file| network::parse_json::<Vec<Entry>>(file).ok())
                        .filter(|cached| validate(cached).is_ok())
                        .unwrap_or_default()
                } else {
                    notices.push(if unpublished {
                        "El catálogo remoto aún no está publicado.".into()
                    } else {
                        format!("No se pudo cargar el catálogo remoto: {error:#}")
                    });
                    Vec::new()
                }
            }
        };
        entries.extend(available.into_iter().map(|entry| (entry.id.clone(), entry)));
    }
    match archives(&root.join("modpacks")) {
        Ok(paths) => {
            for path in paths {
                match read_local(&path) {
                    Ok(mut entry) => {
                        if let Some(remote) = entries.get(&entry.id) {
                            entry.logo.clone_from(&remote.logo);
                            if remote.url.is_some() {
                                let same_archive = if remote.sha256.is_empty() {
                                    entry
                                        .git_blob_sha1
                                        .eq_ignore_ascii_case(&remote.git_blob_sha1)
                                } else {
                                    entry.sha256.eq_ignore_ascii_case(&remote.sha256)
                                };
                                if !same_archive {
                                    continue;
                                }
                                entry.url.clone_from(&remote.url);
                            }
                        }
                        entries.insert(entry.id.clone(), entry);
                    }
                    Err(error) => notices.push(format!(
                        "{}: {error:#}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )),
                }
            }
        }
        Err(error) => notices.push(format!("No se pudo leer modpacks/: {error:#}")),
    }
    let downloads = root.join("data/downloads");
    if let Ok(instances) = fs::read_dir(root.join("data/prism/instances")) {
        for instance in instances.flatten() {
            if let Some(entry) = Entry::from_instance(&instance.path(), &downloads) {
                if let Some(listed) = entries.get_mut(&entry.id) {
                    if listed.minecraft.is_empty() {
                        listed.minecraft = entry.minecraft;
                        listed.loader = entry.loader;
                    }
                } else {
                    entries.insert(entry.id.clone(), entry);
                }
            }
        }
    }
    let mut entries: Vec<_> = entries.into_values().collect();
    entries.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    Catalog {
        entries,
        notice: notices.join("\n"),
    }
}
