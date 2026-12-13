use crate::{
    catalog::{ArchivePolicy, Entry},
    files,
    language::Message,
    multiplayer, network, offline, pack,
    settings::{PackSettings, SystemMemory},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::TempDir;

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
const PRISM_VERSION: &str = "12.0.0";

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
struct PrismRelease {
    archive: &'static str,
    sha256: &'static str,
    directory: &'static str,
    executable: &'static str,
}

#[cfg(all(windows, target_arch = "x86_64"))]
const PRISM_RELEASE: PrismRelease = PrismRelease {
    archive: "PrismLauncher-Windows-MinGW-w64-Portable-12.0.0.zip",
    sha256: "5bbcca31731ec5e267e8492899f51f983b4ee2ba79e220d1ba467c651073e593",
    directory: "prism-launcher",
    executable: "prismlauncher.exe",
};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PRISM_RELEASE: PrismRelease = PrismRelease {
    archive: "PrismLauncher-Linux-Qt6-Portable-12.0.0.tar.gz",
    sha256: "2a3e849fa41c1b19721c13d8b9a4058eb883ba75bcd8986982811fbb5b4390bb",
    directory: "prism-launcher-linux",
    executable: "PrismLauncher",
};

#[derive(Clone)]
pub struct Portable {
    pub root: PathBuf,
    pub data: PathBuf,
}

impl Portable {
    pub fn new(root: PathBuf) -> Result<Self> {
        let data = root.join("data");
        fs::create_dir_all(&data).with_context(|| {
            format!(
                "La carpeta necesita permiso de escritura: {}",
                root.display()
            )
        })?;
        Ok(Self { root, data })
    }

    pub fn lock(&self) -> Result<File> {
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.data.join("launcher.lock"))?;
        lock.try_lock()
            .context("MPMLauncher ya está abierto en esta carpeta")?;
        Ok(lock)
    }

    fn prism_data(&self) -> PathBuf {
        self.data.join("prism")
    }

    pub fn instance(&self, id: &str) -> PathBuf {
        self.prism_data().join("instances").join(id)
    }

    pub fn installed(&self, entry: &Entry) -> Option<String> {
        let instance = self.instance(&entry.id);
        if !instance.join("mmc-pack.json").is_file() || !instance.join("minecraft").is_dir() {
            return None;
        }
        fs::read_to_string(instance.join(".mpm-revision")).ok()
    }

    pub fn mod_inventory(&self, entry: &Entry, verify_all: bool) -> Result<pack::ModInventory> {
        let revision = self
            .installed(entry)
            .context("El modpack no esta instalado")?;
        let archive = entry.local_archive(&self.data, &revision);
        pack::inventory(&self.instance(&entry.id), archive.as_deref(), verify_all)
    }

    pub fn setup(
        &self,
        entry: &Entry,
        policy: ArchivePolicy,
        report: &impl Fn(Message),
    ) -> Result<()> {
        ensure!(
            !self.game_running(),
            "Cierra Minecraft y Prism antes de instalar o reinstalar."
        );
        let target = self.instance(&entry.id);
        let backup_folder = self.data.join("backups");
        let journal = self.data.join(format!("recovery-{}.txt", entry.id));
        if journal.is_file() {
            recover_instance(&journal, &backup_folder, &target, &entry.id)?;
        }
        report(Message::new(
            "Comprobando el ZIP del modpack...",
            "Checking the modpack ZIP...",
        ));
        let source = entry.archive(&self.data, &network::agent(), policy, report)?;
        let prism = self.prism_data();
        fs::create_dir_all(prism.join("instances"))?;
        let staging = self.data.join("staging");
        fs::create_dir_all(&staging)?;
        let temporary = TempDir::new_in(staging)?;
        let key = std::env::var("CURSEFORGE_API_KEY")
            .ok()
            .or_else(|| fs::read_to_string(self.data.join("curseforge-api-key.txt")).ok());
        pack::install(
            &source,
            temporary.path(),
            &target,
            &entry.name,
            key.as_deref().map(str::trim),
            report,
        )?;
        multiplayer::add_rosargenta(&temporary.path().join("minecraft"))?;
        report(Message::new(
            "Finalizando la instalacion...",
            "Finishing installation...",
        ));
        files::atomic_write(
            &temporary.path().join(".mpm-revision"),
            entry.fingerprint().as_bytes(),
        )?;
        fs::create_dir_all(&backup_folder)?;
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let backup_name = format!("{}-{timestamp}", entry.id);
        let backup = backup_folder.join(&backup_name);
        if target.exists() {
            files::atomic_write(&journal, backup_name.as_bytes())?;
        }
        files::replace_directory(temporary.path(), &target, &backup)?;
        if journal.exists() {
            fs::remove_file(journal)?;
        }
        Ok(())
    }

    pub fn uninstall(&self, entry: &Entry) -> Result<()> {
        ensure!(
            !self.game_running(),
            "Cierra Minecraft y Prism para desinstalar."
        );
        let target = self.instance(&entry.id);
        let backups = self.data.join("backups");
        let journal = self.data.join(format!("recovery-{}.txt", entry.id));
        if journal.is_file() {
            recover_instance(&journal, &backups, &target, &entry.id)?;
        }
        ensure!(
            self.installed(entry).is_some(),
            "El modpack no esta instalado."
        );
        let data = self.data.canonicalize()?;
        let target = target.canonicalize()?;
        ensure!(
            target == data.join("prism/instances").join(&entry.id),
            "La instancia queda fuera de la carpeta portable."
        );
        let staging = data.join("staging");
        fs::create_dir_all(&staging)?;
        ensure!(
            staging.canonicalize()? == staging,
            "La carpeta temporal esta redirigida."
        );
        let removal = TempDir::new_in(staging)?;
        // Detach the instance first so a partial delete cannot leave it marked as installed.
        fs::rename(target, removal.path().join("instance"))
            .context("No se pudo mover la instancia para borrarla")?;
        removal.close().context("El modpack se quito de Instalados, pero no se pudieron borrar todos sus archivos temporales")
    }

    pub fn nickname(&self) -> String {
        fs::read_to_string(self.data.join("nickname.txt"))
            .ok()
            .filter(|name| offline::valid_nickname(name))
            .unwrap_or_default()
    }

    pub fn launch_offline(
        &self,
        entry: &Entry,
        nickname: &str,
        report: impl Fn(Message) + Send + Sync + 'static,
    ) -> Result<()> {
        ensure!(
            offline::valid_nickname(nickname),
            "Escribí un nombre de jugador válido."
        );
        ensure!(
            !self.game_running(),
            "Ya hay una sesión de Minecraft abierta."
        );
        multiplayer::add_rosargenta(&self.instance(&entry.id).join("minecraft"))?;
        files::atomic_write(&self.data.join("nickname.txt"), nickname.as_bytes())?;
        let settings = PackSettings::load(&self.data, entry, SystemMemory::detect())?;
        let child = offline::launch(&self.prism_data(), &entry.id, nickname, &settings, report)?;
        self.track_game(child, "minecraft.pid")
    }

    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    fn engine(&self, report: &impl Fn(Message)) -> Result<PathBuf> {
        report(Message::new(
            "Comprobando Prism Launcher...",
            "Checking Prism Launcher...",
        ));
        let release = PRISM_RELEASE;
        let directory_name = format!("{}-{PRISM_VERSION}", release.directory);
        let directory = self.data.join(&directory_name);
        let binary = directory.join(release.executable);
        if binary.is_file() {
            return Ok(binary);
        }
        let url = format!(
            "https://github.com/PrismLauncher/PrismLauncher/releases/download/{PRISM_VERSION}/{}",
            release.archive
        );
        let temporary = network::download(
            &network::agent(),
            &url,
            &self.data,
            "Prism Launcher portátil",
        )?;
        ensure!(
            files::sha256(temporary.path())? == release.sha256,
            "El SHA-256 de Prism Launcher no coincide"
        );
        let stage = TempDir::new_in(&self.data)?;
        #[cfg(windows)]
        files::extract(
            &mut zip::ZipArchive::new(temporary.reopen()?)?,
            stage.path(),
            "",
        )?;
        #[cfg(target_os = "linux")]
        tar::Archive::new(flate2::read::GzDecoder::new(temporary.reopen()?))
            .unpack(stage.path())
            .context("No se pudo extraer Prism Launcher")?;
        ensure!(
            stage.path().join(release.executable).is_file(),
            "El archivo de Prism no incluye su ejecutable"
        );
        let prior = self.data.join(format!("{directory_name}.previous"));
        files::replace_directory(stage.path(), &directory, &prior)?;
        Ok(binary)
    }

    #[cfg(not(all(target_arch = "x86_64", any(windows, target_os = "linux"))))]
    fn engine(&self, _report: &impl Fn(Message)) -> Result<PathBuf> {
        anyhow::bail!("El modo Premium está disponible en Windows y Linux x86_64.")
    }

    pub fn launch_premium(&self, entry: &Entry, report: &impl Fn(Message)) -> Result<()> {
        ensure!(
            !self.game_running(),
            "Ya hay una sesión de Minecraft o Prism abierta."
        );
        multiplayer::add_rosargenta(&self.instance(&entry.id).join("minecraft"))?;
        let launcher = self.engine(report)?;
        let prism = self.prism_data();
        let config = prism.join("prismlauncher.cfg");
        if !config.exists() {
            files::atomic_write(&config, b"Language=es\nAutomaticJavaSwitch=true\nAutomaticJavaDownload=true\nQuitAfterGameStop=true\n")?;
        }
        PackSettings::load(&self.data, entry, SystemMemory::detect())?
            .apply_prism(&self.instance(&entry.id).join("instance.cfg"))?;
        let mut command = Command::new(&launcher);
        #[cfg(windows)]
        command.current_dir(
            launcher
                .parent()
                .context("No se encontró la carpeta de Prism")?,
        );
        // Prism's Linux wrapper adds its own --dir when run from its portable folder.
        #[cfg(target_os = "linux")]
        command.current_dir(&prism);
        command
            .arg("--dir")
            .arg(&prism)
            .arg("--launch")
            .arg(&entry.id);
        let child = command.spawn().context("No se pudo abrir Prism Launcher")?;
        self.track_game(child, "prism.pid")
    }

    fn track_game(&self, mut child: Child, pid_file: &str) -> Result<()> {
        if let Err(error) = process_record(child.id())
            .and_then(|record| files::atomic_write(&self.data.join(pid_file), record.as_bytes()))
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error).context("No se pudo guardar el estado de la sesión");
        }
        // The OS process remains alive even if the catalogue window is closed.
        detach(child);
        Ok(())
    }

    pub fn open_instance(&self, entry: &Entry) -> Result<()> {
        let folder = self.instance(&entry.id).join("minecraft");
        self.open_folder(&folder)
    }

    pub fn open_mods(&self, entry: &Entry) -> Result<()> {
        let instance = self.instance(&entry.id).join("minecraft");
        ensure!(instance.is_dir(), "La instancia no esta instalada");
        let mods = instance.join("mods");
        fs::create_dir_all(&mods)?;
        self.open_folder(&mods)
    }

    fn open_folder(&self, folder: &Path) -> Result<()> {
        ensure!(
            folder.is_dir(),
            "La carpeta de la instancia todavía no existe"
        );
        let file_manager = if cfg!(target_os = "windows") {
            "explorer.exe"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let child = Command::new(file_manager)
            .arg(folder)
            .spawn()
            .with_context(|| format!("No se pudo abrir {}", folder.display()))?;
        detach(child);
        Ok(())
    }

    pub fn game_running(&self) -> bool {
        ["minecraft.pid", "prism.pid"].iter().any(|file| {
            fs::read_to_string(self.data.join(file))
                .ok()
                .is_some_and(|record| recorded_process_alive(&record))
        })
    }
}

fn detach(child: Child) {
    #[cfg(target_os = "linux")]
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    #[cfg(not(target_os = "linux"))]
    drop(child);
}

#[cfg(target_os = "linux")]
fn linux_process(pid: u32) -> Option<(u64, bool)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The process name can contain spaces and parentheses. State and start time are fields 3 and 22.
    let (_, fields) = stat.rsplit_once(')')?;
    let mut fields = fields.split_whitespace();
    let state = fields.next()?;
    let start_time = fields.nth(18)?.parse().ok()?;
    Some((start_time, !matches!(state, "Z" | "X" | "x")))
}

#[cfg(target_os = "linux")]
fn process_record(pid: u32) -> Result<String> {
    let (start_time, _) = linux_process(pid).context("No se pudo identificar el proceso")?;
    Ok(format!("{pid} {start_time}"))
}

#[cfg(not(target_os = "linux"))]
fn process_record(pid: u32) -> Result<String> {
    Ok(pid.to_string())
}

#[cfg(target_os = "linux")]
fn recorded_process_alive(record: &str) -> bool {
    let Some((pid, start_time)) = record.split_once(' ') else {
        return false;
    };
    pid.parse()
        .ok()
        .and_then(linux_process)
        .is_some_and(|(started, running)| running && start_time.parse() == Ok(started))
}

#[cfg(windows)]
fn recorded_process_alive(record: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, WaitForSingleObject},
    };
    let Ok(pid) = record.parse() else {
        return false;
    };
    const SYNCHRONIZE: u32 = 0x0010_0000;
    // The handle is opened for synchronization only and closed on both wait outcomes.
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let running = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
        CloseHandle(handle);
        running
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn recorded_process_alive(_record: &str) -> bool {
    false
}

fn recover_instance(journal: &Path, backups: &Path, target: &Path, id: &str) -> Result<()> {
    let name = fs::read_to_string(journal)?;
    let prefix = format!("{id}-");
    ensure!(
        name.strip_prefix(&prefix).is_some_and(
            |suffix| !suffix.is_empty() && suffix.bytes().all(|value| value.is_ascii_digit())
        ),
        "Registro de recuperación inválido: {}",
        journal.display()
    );
    if !target.exists() {
        fs::rename(backups.join(name), target)
            .context("No se pudo recuperar la instancia anterior")?;
    }
    fs::remove_file(journal)?;
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn tracks_and_reaps_a_linux_process() -> Result<()> {
        let folder = TempDir::new()?;
        let portable = Portable::new(folder.path().to_owned())?;
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let pid = child.id();
        let input = child.stdin.take();

        portable.track_game(child, "minecraft.pid")?;
        assert!(portable.game_running());
        assert!(!recorded_process_alive(&format!("{pid} {}", u64::MAX)));
        drop(input);

        let until = Instant::now() + Duration::from_secs(3);
        while linux_process(pid).is_some() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(linux_process(pid).is_none());
        assert!(!portable.game_running());
        Ok(())
    }
}
