use crate::{catalog::Entry, files};
use eframe::egui::{self, ColorImage};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
    time::Duration,
};

const MAX_LOGO_BYTES: u64 = 1024 * 1024;

pub fn scene(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory_with_format(
        include_bytes!("../assets/pixel-valley.png"),
        image::ImageFormat::Png,
    )
    .ok()?;
    Some(ctx.load_texture(
        "pixel-valley",
        pixels(&image),
        egui::TextureOptions::NEAREST,
    ))
}

pub fn block(ctx: &egui::Context, icon: &egui::IconData) -> egui::TextureHandle {
    let pixels =
        ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
    ctx.load_texture("grass-block", pixels, egui::TextureOptions::NEAREST)
}

pub fn window_icon() -> image::ImageResult<egui::IconData> {
    let rgba = image::load_from_memory_with_format(
        include_bytes!("../assets/mpm-icon.ico"),
        image::ImageFormat::Ico,
    )?
    .into_rgba8();
    Ok(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub fn logo(root: &Path, entry: &Entry, http: &ureq::Agent) -> Option<ColorImage> {
    let filename = format!("{}.png", entry.id);
    let local = root.join("modpacks").join(&filename);
    let cached = root.join("data/logos").join(filename);
    if let Some(image) = File::open(local)
        .ok()
        .and_then(|file| decode_logo(file).map(|(image, _)| image))
    {
        return Some(image);
    }
    if let Some(url) = &entry.logo
        && let Ok(mut response) = http
            .get(url)
            .config()
            .timeout_global(Some(Duration::from_secs(6)))
            .build()
            .call()
        && let Some((image, bytes)) = decode_logo(response.body_mut().as_reader())
    {
        let _ = files::atomic_write(&cached, &bytes);
        return Some(image);
    }
    File::open(cached)
        .ok()
        .and_then(|file| decode_logo(file).map(|(image, _)| image))
}

fn decode_logo(reader: impl Read) -> Option<(ColorImage, Vec<u8>)> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_LOGO_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_LOGO_BYTES {
        return None;
    }
    let mut decoder = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    decoder.limits(limits);
    let image = decoder.decode().ok()?;
    Some((pixels(&image), bytes))
}

fn pixels(image: &image::DynamicImage) -> ColorImage {
    let rgba = image.to_rgba8();
    ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    )
}
