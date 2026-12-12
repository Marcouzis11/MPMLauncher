#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod artwork;
mod catalog;
mod files;
mod language;
mod multiplayer;
mod network;
mod offline;
mod pack;
mod progress;
mod runtime;
mod settings;
#[cfg(test)]
mod tests;
mod ui;

use anyhow::{Context, Result, bail};
use std::{ffi::OsString, path::Path, sync::Arc};

fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        if std::env::args_os().len() <= 1 {
            show_error(&language::without_accents(format!("{error:#}")));
        }
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let title: Vec<u16> = "MPMLauncher\0".encode_utf16().collect();
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // Both UTF-16 buffers are null-terminated and remain valid until the dialog is dismissed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error(_message: &str) {}

fn run() -> Result<()> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut local_only = false;
    let mut allow_play = true;
    match args.first().and_then(|arg| arg.to_str()) {
        None if args.is_empty() => {}
        Some("--local" | "--solo-modpacks")
            if args
                .iter()
                .all(|arg| arg == "--local" || arg == "--solo-modpacks") =>
        {
            local_only = args.iter().any(|arg| arg == "--local");
            allow_play = !args.iter().any(|arg| arg == "--solo-modpacks");
        }
        Some("--catalogo") if args.len() <= 2 => {
            let folder = args
                .get(1)
                .map(Path::new)
                .unwrap_or_else(|| Path::new("modpacks"));
            println!(
                "{} modpacks en {}",
                catalog::publish(folder)?,
                folder.join("catalog.json").display()
            );
            return Ok(());
        }
        Some("--preparar") if args.len() == 4 => {
            pack::prepare(
                Path::new(&args[1]),
                Path::new(&args[2]),
                Path::new(&args[3]),
            )?;
            println!("Modpack preparado: {}", Path::new(&args[3]).display());
            return Ok(());
        }
        Some("--help") => {
            println!(
                "MPMLauncher [--local] [--solo-modpacks]\n  --catalogo [carpeta]\n  --preparar <curseforge.zip> <carpeta mods> <salida.zip>"
            );
            return Ok(());
        }
        _ => bail!("Argumentos desconocidos. Usa --help."),
    }
    let exe = std::env::current_exe()?;
    let root = exe
        .parent()
        .context("El ejecutable necesita una carpeta de origen.")?;
    let portable = runtime::Portable::new(root.to_owned())?;
    let _lock = portable.lock()?;
    let icon = Arc::new(artwork::window_icon().context("No se pudo leer el ícono del launcher")?);
    let native = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([780.0, 510.0])
            .with_min_inner_size([670.0, 450.0])
            .with_maximized(false)
            .with_icon(Arc::clone(&icon)),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "MPMLauncher",
        native,
        Box::new(move |creation| {
            Ok(Box::new(ui::Launcher::new(
                portable,
                local_only,
                allow_play,
                &icon,
                &creation.egui_ctx,
            )))
        }),
    )
    .map_err(|error| anyhow::anyhow!("No se pudo abrir la ventana: {error}"))
}
