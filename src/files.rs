use crate::progress;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::ZipArchive;

pub fn sha256(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut BufReader::new(File::open(path)?), &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn git_blob_sha1(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut hash = sha1::Sha1::new();
    hash.update(format!("blob {}\0", file.metadata()?.len()).as_bytes());
    io::copy(&mut BufReader::new(file), &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn atomic_write(path: &Path, value: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().context("Falta el directorio de destino")?;
    fs::create_dir_all(parent)?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(value)?;
    temporary
        .persist(path)
        .with_context(|| format!("No se pudo guardar {}", path.display()))?;
    Ok(())
}

pub fn zip_path(raw: &str) -> Result<PathBuf> {
    let mut path = PathBuf::new();
    for component in raw.trim_end_matches('/').split('/') {
        let stem = component
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (["COM", "LPT"].iter().any(|prefix| stem.starts_with(prefix))
                && stem.chars().count() == 4
                && stem.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c)));
        ensure!(
            !component.is_empty()
                && !component.ends_with([' ', '.'])
                && !component
                    .chars()
                    .any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
                && !device,
            "Ruta inválida en el ZIP: {raw}"
        );
        path.push(component);
    }
    Ok(path)
}

#[cfg(windows)]
pub fn extract(
    archive: &mut ZipArchive<impl Read + io::Seek>,
    root: &Path,
    prefix: &str,
) -> Result<()> {
    extract_progress(archive, root, prefix, &mut |_| {})
}

pub fn extract_progress(
    archive: &mut ZipArchive<impl Read + io::Seek>,
    root: &Path,
    prefix: &str,
    on_read: &mut impl FnMut(u64),
) -> Result<()> {
    let mut written = HashSet::new();
    for index in 0..archive.len() {
        let mut member = archive.by_index(index)?;
        let Some(relative) = member.name().strip_prefix(prefix) else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        let path = zip_path(relative)?;
        ensure!(
            !member.is_symlink(),
            "El ZIP contiene un enlace en {}",
            path.display()
        );
        if member.is_dir() {
            fs::create_dir_all(root.join(path))?;
            continue;
        }
        let key = path.to_string_lossy().to_lowercase();
        ensure!(
            written.insert(key),
            "Archivo repetido en el ZIP: {}",
            path.display()
        );
        let destination = root.join(path);
        fs::create_dir_all(
            destination
                .parent()
                .context("El archivo no tiene un directorio")?,
        )?;
        let mut output = File::options()
            .write(true)
            .create_new(true)
            .open(&destination)
            .with_context(|| format!("No se pudo extraer {}", destination.display()))?;
        let expected = member.size();
        let written = progress::copy(&mut member, &mut output, on_read)?;
        ensure!(
            written == expected,
            "Archivo incompleto: {}",
            destination.display()
        );
    }
    Ok(())
}

pub fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    ensure!(
        !is_link(&metadata),
        "La carpeta portátil contiene un enlace: {}",
        source.display()
    );
    if metadata.is_dir() {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else {
        ensure!(
            metadata.is_file(),
            "Archivo no compatible: {}",
            source.display()
        );
        fs::copy(source, destination)?;
    }
    Ok(())
}

pub fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

pub fn replace_directory(stage: &Path, target: &Path, backup: &Path) -> Result<()> {
    ensure!(
        !backup.exists(),
        "Ya existe el respaldo {}",
        backup.display()
    );
    let had_target = target.exists();
    if had_target {
        fs::rename(target, backup)
            .context("No se pudo respaldar la instancia. Cierra Minecraft y vuelve a intentar.")?;
    }
    if let Err(error) = fs::rename(stage, target) {
        if had_target {
            fs::rename(backup, target).with_context(|| format!(
                "No se pudo restaurar la instancia automáticamente. El respaldo está en {}. Error inicial: {error}",
                backup.display()
            ))?;
        }
        return Err(error).context("No se pudo activar la nueva instancia");
    }
    Ok(())
}
