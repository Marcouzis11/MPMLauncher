use crate::{language::Message, pack::Components, settings::PackSettings};
use anyhow::{Context, Result, ensure};
use crust_core::{
    authenticator::{Account, Yggdrasil},
    foundation::events::Event,
    launcher::{Launch, LaunchOptions, LoaderKind},
};
use md5::{Digest, Md5};
use std::{
    fs::File,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub fn valid_nickname(name: &str) -> bool {
    (3..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn account(name: &str) -> Account {
    // Java's nameUUIDFromBytes for OfflinePlayer, matching offline-mode servers.
    let mut uuid = Md5::digest(format!("OfflinePlayer:{name}"));
    uuid[6] = (uuid[6] & 0x0f) | 0x30;
    uuid[8] = (uuid[8] & 0x3f) | 0x80;
    let mut account = Yggdrasil::offline(name);
    account.uuid = format!("{:032x}", u128::from_be_bytes(uuid.into()));
    account.access_token = "0".to_owned();
    account.client_token.clear();
    account
}

pub fn launch(
    root: &Path,
    id: &str,
    nickname: &str,
    settings: &PackSettings,
    report: impl Fn(Message) + Send + Sync + 'static,
) -> Result<Child> {
    ensure!(
        valid_nickname(nickname),
        "Escribí un nombre de jugador válido."
    );
    let components = Components::from_instance(&root.join("instances").join(id))?;
    let mut options = LaunchOptions::new(root, components.game);
    options.instance = Some(format!("{id}/minecraft"));
    options.download_concurrency = 16;
    options.timeout = Duration::from_secs(45);
    options.memory.max = format!("{}M", settings.max_ram_mib);
    options.memory.min = format!("{}M", settings.initial_ram_mib);
    options.screen.width = settings.custom_window.then_some(settings.width);
    options.screen.height = settings.custom_window.then_some(settings.height);
    if let Some((_, loader, version)) = components.loader {
        let kind = LoaderKind::parse(loader).context("Cargador no compatible")?;
        options.loader.kind = Some(kind);
        options.loader.build = version;
        options.loader.enable = true;
        options.loader.path = format!("loader/{id}");
    }

    report(Message::new(
        "Comprobando Minecraft, el cargador y Java...",
        "Checking Minecraft, the mod loader and Java...",
    ));
    let started = Mutex::new(None::<Instant>);
    let launch = Launch::new(options, account(nickname))?.with_events(Arc::new(move |event| {
        let message = match event {
            Event::Progress {
                downloaded, total, ..
            } if total > 0 => {
                let percent = downloaded.saturating_mul(100) / total;
                Message::new(
                    format!("Descargando archivos del juego... {percent}%"),
                    format!("Downloading game files... {percent}%"),
                )
            }
            Event::Patch(_) => {
                Message::new("Preparando el cargador...", "Setting up the mod loader...")
            }
            _ => return,
        };
        if let Ok(mut last) = started.lock()
            && last.is_none_or(|previous| previous.elapsed() >= Duration::from_millis(250))
        {
            *last = Some(Instant::now());
            report(message);
        }
    }));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let prepared = runtime.block_on(launch.prepare()).context(
        "No se pudo preparar Minecraft. El motor necesita conexión para consultar la versión y descargar los archivos que falten.",
    )?;
    let plan = launch
        .plan(&prepared)
        .context("No se pudo preparar el arranque de Java")?;
    let log_path = plan.working_dir.join("mpm-launch.log");
    let log = File::create(&log_path).context("No se pudo crear el registro de arranque")?;
    let mut command = Command::new(&plan.java);
    command
        .args(&plan.args)
        .current_dir(&plan.working_dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command.spawn().with_context(|| {
        format!(
            "No se pudo iniciar Minecraft. Registro: {}",
            log_path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{account, valid_nickname};

    #[test]
    fn offline_profile_has_the_standard_uuid_and_no_authentication() {
        let player = account("Steve");
        assert_eq!(player.uuid, "5627dd98e6be3c21b8a8e92344183641");
        assert_eq!(player.access_token, "0");
        assert_eq!(player.meta.online, Some(false));
        assert!(!player.meta.demo);
    }

    #[test]
    fn validates_minecraft_nicknames() {
        assert!(valid_nickname("Mi_Jugador12"));
        for invalid in ["", "ab", "ñame", "con espacios", "Jugador1234567890"] {
            assert!(!valid_nickname(invalid), "{invalid}");
        }
    }
}
