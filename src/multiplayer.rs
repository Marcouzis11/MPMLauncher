use crate::files;
use anyhow::{Context, Result, bail};
use fastnbt::Value;
use std::{collections::HashMap, fs, io, path::Path};

const NAME: &str = "Rosargenta";
const ADDRESS: &str = "java.rosargenta.playit.plus";
const OLD_ADDRESSES: &[&str] = &["31.97.21.168", "31.97.21.168:25565"];

pub fn add_rosargenta(game: &Path) -> Result<()> {
    let path = game.join("servers.dat");
    let mut document: HashMap<String, Value> = match fs::read(&path) {
        Ok(bytes) => fastnbt::from_bytes(&bytes).with_context(|| {
            format!("No se pudo leer la lista de servidores {}", path.display())
        })?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => HashMap::new(),
        Err(error) => {
            return Err(error).with_context(|| format!("No se pudo abrir {}", path.display()));
        }
    };
    let Value::List(servers) = document
        .entry("servers".into())
        .or_insert_with(|| Value::List(Vec::new()))
    else {
        bail!(
            "La lista de servidores de {} tiene un formato inesperado",
            path.display()
        );
    };
    let existing = servers.iter_mut().find_map(|item| match item {
        Value::Compound(server)
            if matches!(server.get("ip"), Some(Value::String(ip))
                if ip.eq_ignore_ascii_case(ADDRESS) || OLD_ADDRESSES.contains(&ip.as_str())) =>
        {
            Some(server)
        }
        _ => None,
    });
    if let Some(server) = existing {
        if matches!(server.get("name"), Some(Value::String(name)) if name == NAME)
            && matches!(server.get("ip"), Some(Value::String(ip)) if ip == ADDRESS)
            && !matches!(server.get("hidden"), Some(Value::Byte(1)))
        {
            return Ok(());
        }
        server.insert("name".into(), Value::String(NAME.into()));
        server.insert("ip".into(), Value::String(ADDRESS.into()));
        server.insert("hidden".into(), Value::Byte(0));
    } else {
        servers.insert(
            0,
            Value::Compound(HashMap::from([
                ("name".into(), Value::String(NAME.into())),
                ("ip".into(), Value::String(ADDRESS.into())),
                ("hidden".into(), Value::Byte(0)),
            ])),
        );
    }
    files::atomic_write(&path, &fastnbt::to_bytes(&document)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_rosargenta_once_and_preserves_other_servers() -> Result<()> {
        let game = tempfile::tempdir()?;
        let path = game.path().join("servers.dat");
        let other = fastnbt::nbt!({
            "name": "Mi servidor",
            "ip": "localhost",
            "acceptTextures": Value::Byte(0),
        });
        let document = fastnbt::nbt!({"servers": [other.clone()]});
        fs::write(&path, fastnbt::to_bytes(&document)?)?;

        add_rosargenta(game.path())?;
        let updated = fs::read(&path)?;
        let actual: Value = fastnbt::from_bytes(&updated)?;
        let expected = fastnbt::nbt!({"servers": [
            {"name": NAME, "ip": ADDRESS, "hidden": Value::Byte(0)},
            other,
        ]});
        assert_eq!(actual, expected);
        add_rosargenta(game.path())?;
        assert_eq!(fs::read(path)?, updated);
        Ok(())
    }

    #[test]
    fn migrates_the_direct_address_to_the_playit_domain() -> Result<()> {
        let game = tempfile::tempdir()?;
        let path = game.path().join("servers.dat");
        let original = fastnbt::nbt!({"servers": [{
            "name": "Rosargenta",
            "ip": "31.97.21.168:25565",
            "hidden": Value::Byte(1),
            "acceptTextures": Value::Byte(0),
        }]});
        fs::write(&path, fastnbt::to_bytes(&original)?)?;

        add_rosargenta(game.path())?;
        let actual: Value = fastnbt::from_bytes(&fs::read(path)?)?;
        let expected = fastnbt::nbt!({"servers": [{
            "name": NAME,
            "ip": ADDRESS,
            "hidden": Value::Byte(0),
            "acceptTextures": Value::Byte(0),
        }]});
        assert_eq!(actual, expected);
        Ok(())
    }
}
