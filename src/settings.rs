use crate::{catalog::Entry, files};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

pub const MIN_RAM_MIB: u32 = 512;
pub const MAX_RAM_MIB: u32 = 65_536;
const DEFAULT_RAM_MIB: u32 = 4096;
const SYSTEM_RESERVE_MIB: u32 = 1024;

#[derive(Clone, Copy, Default)]
pub struct SystemMemory {
    pub installed_mib: Option<u32>,
    pub usable_mib: Option<u32>,
}

impl SystemMemory {
    #[cfg(windows)]
    pub fn detect() -> Self {
        use windows_sys::Win32::System::SystemInformation::{
            GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
        };
        let mut installed_kib = 0;
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // Both APIs write into initialized storage sized for their documented output.
        let installed = unsafe { GetPhysicallyInstalledSystemMemory(&mut installed_kib) } != 0;
        let usable = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
        Self {
            installed_mib: installed.then(|| mib_from_kib(installed_kib)).flatten(),
            usable_mib: usable
                .then(|| mib_from_kib(status.ullTotalPhys / 1024))
                .flatten(),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn detect() -> Self {
        let usable_mib = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|contents| {
                let kib = contents
                    .lines()
                    .find_map(|line| line.strip_prefix("MemTotal:"))?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()?;
                mib_from_kib(kib)
            });
        Self {
            installed_mib: None,
            usable_mib,
        }
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    pub fn detect() -> Self {
        Self::default()
    }

    fn total_mib(self) -> Option<u32> {
        self.usable_mib.or(self.installed_mib)
    }

    pub fn limit_mib(self) -> u32 {
        self.total_mib().unwrap_or(DEFAULT_RAM_MIB)
    }

    pub fn minimum_mib(self) -> u32 {
        MIN_RAM_MIB.min(self.limit_mib())
    }

    fn create_plus_default(self) -> u32 {
        let installed_gib = self
            .installed_mib
            .map(|mib| mib / 1024)
            // Usable memory excludes hardware reserves. Estimate the installed tier when necessary.
            .or_else(|| self.usable_mib.map(|mib| mib.div_ceil(1024)));
        match installed_gib {
            Some(16..) => 10_240,
            Some(8..=15) => 4096,
            Some(4..=7) => 2600,
            Some(_) => self
                .limit_mib()
                .saturating_sub(SYSTEM_RESERVE_MIB)
                .min(2600),
            None => DEFAULT_RAM_MIB,
        }
    }

    pub fn needs_warning(self, max_ram_mib: u32) -> bool {
        self.total_mib()
            .is_some_and(|total| total.saturating_sub(max_ram_mib) <= SYSTEM_RESERVE_MIB)
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn mib_from_kib(kib: u64) -> Option<u32> {
    let mib = (kib / 1024).min(u64::from(u32::MAX)) as u32;
    (mib > 0).then_some(mib)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PackSettings {
    pub max_ram_mib: u32,
    pub initial_ram_mib: u32,
    pub custom_window: bool,
    pub width: u32,
    pub height: u32,
}

impl PackSettings {
    pub fn defaults(entry: &Entry, memory: SystemMemory) -> Self {
        let recommended = if entry.id == "create-plus" {
            memory.create_plus_default()
        } else {
            entry.recommended_ram().unwrap_or(DEFAULT_RAM_MIB)
        };
        let max_ram_mib = recommended.clamp(memory.minimum_mib(), memory.limit_mib());
        Self {
            max_ram_mib,
            initial_ram_mib: 1024.min(max_ram_mib),
            custom_window: false,
            width: 1280,
            height: 720,
        }
    }

    pub fn load(data: &Path, entry: &Entry, memory: SystemMemory) -> Result<Self> {
        let path = data.join("settings").join(format!("{}.json", entry.id));
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Self::defaults(entry, memory));
            }
            Err(error) => {
                return Err(error).context("No se pudo leer la configuracion del modpack");
            }
        };
        let mut settings: Self =
            serde_json::from_slice(&bytes).context("Configuracion invalida")?;
        // The portable installation may have been configured on a computer with more RAM.
        settings.max_ram_mib = settings
            .max_ram_mib
            .clamp(memory.minimum_mib(), memory.limit_mib());
        settings.initial_ram_mib = settings
            .initial_ram_mib
            .clamp(memory.minimum_mib(), settings.max_ram_mib);
        settings.validate(memory)?;
        Ok(settings)
    }

    pub fn save(&self, data: &Path, entry: &Entry, memory: SystemMemory) -> Result<()> {
        self.validate(memory)?;
        files::atomic_write(
            &data.join("settings").join(format!("{}.json", entry.id)),
            &serde_json::to_vec_pretty(self)?,
        )
    }

    fn validate(&self, memory: SystemMemory) -> Result<()> {
        ensure!(
            (memory.minimum_mib()..=memory.limit_mib()).contains(&self.max_ram_mib),
            "La RAM maxima supera el rango disponible en este equipo"
        );
        ensure!(
            (memory.minimum_mib()..=self.max_ram_mib).contains(&self.initial_ram_mib),
            "La RAM inicial debe ser menor o igual al maximo"
        );
        ensure!(
            (320..=7680).contains(&self.width) && (240..=4320).contains(&self.height),
            "El tamano de la ventana esta fuera del rango permitido"
        );
        Ok(())
    }

    pub fn apply_prism(&self, path: &Path) -> Result<()> {
        let config = fs::read_to_string(path)?;
        let overrides = [
            ("OverrideMemory", "true".to_owned()),
            ("MinMemAlloc", self.initial_ram_mib.to_string()),
            ("MaxMemAlloc", self.max_ram_mib.to_string()),
            ("OverrideWindow", self.custom_window.to_string()),
            ("LaunchMaximized", "false".to_owned()),
            ("MinecraftWinWidth", self.width.to_string()),
            ("MinecraftWinHeight", self.height.to_string()),
        ];
        let mut lines: Vec<_> = config
            .lines()
            .filter(|line| {
                !line.split_once('=').is_some_and(|(key, _)| {
                    overrides
                        .iter()
                        .any(|(override_key, _)| key.trim() == *override_key)
                })
            })
            .collect();
        // Prism's flat INI also accepts a General header from older Qt versions.
        let position = lines
            .iter()
            .position(|line| line.trim() == "[General]")
            .map_or(0, |index| index + 1);
        let values: Vec<_> = overrides
            .into_iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        lines.splice(position..position, values.iter().map(String::as_str));
        files::atomic_write(path, (lines.join("\n") + "\n").as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Result<Entry> {
        Ok(serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "recommended_ram_mib": 6144,
        }))?)
    }

    #[test]
    fn create_plus_uses_the_installed_ram_tier() -> Result<()> {
        let create_plus = entry("create-plus")?;
        let other = entry("other")?;
        for (installed, usable, maximum) in [
            (4096, 3700, 2600),
            (8192, 7900, 4096),
            (12_288, 12_000, 4096),
            (16_384, 16_000, 10_240),
            (32_768, 32_000, 10_240),
        ] {
            let memory = SystemMemory {
                installed_mib: Some(installed),
                usable_mib: Some(usable),
            };
            assert_eq!(
                PackSettings::defaults(&create_plus, memory).max_ram_mib,
                maximum
            );
            assert_eq!(
                PackSettings::defaults(&other, memory).max_ram_mib,
                6144.min(usable)
            );
        }
        Ok(())
    }

    #[test]
    fn portable_settings_respect_the_current_computer_limit() -> Result<()> {
        let pack = entry("create-plus")?;
        let folder = tempfile::tempdir()?;
        let large = SystemMemory {
            installed_mib: Some(32_768),
            usable_mib: Some(32_000),
        };
        let small = SystemMemory {
            installed_mib: Some(4096),
            usable_mib: Some(3800),
        };
        let settings = PackSettings {
            initial_ram_mib: 4096,
            max_ram_mib: 8192,
            ..PackSettings::defaults(&pack, large)
        };
        assert!(settings.save(folder.path(), &pack, small).is_err());
        settings.save(folder.path(), &pack, large)?;

        let capped = PackSettings::load(folder.path(), &pack, small)?;
        assert_eq!((capped.initial_ram_mib, capped.max_ram_mib), (3800, 3800));
        assert!(small.needs_warning(capped.max_ram_mib));
        assert!(!small.needs_warning(2600));
        let original = PackSettings::load(folder.path(), &pack, large)?;
        assert_eq!(original.max_ram_mib, settings.max_ram_mib);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_reports_usable_system_memory() {
        let memory = SystemMemory::detect();
        assert!(memory.usable_mib.is_some());
    }
}
