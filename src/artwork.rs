use crate::{catalog::Entry, files, network};
use eframe::egui::{self, ColorImage};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Cursor, Read},
    path::Path,
    time::Duration,
};

const MAX_LOGO_BYTES: u64 = 1024 * 1024;
const MAX_GALLERY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SLIDES: usize = 8;
const COBBLEVERSE_GALLERY: &[&str] = &[
    "https://media.forgecdn.net/attachments/1244/549/cobbleverse-kanto-legendary-birds-towers-jpg.jpg",
    "https://media.forgecdn.net/attachments/1244/550/cobbleverse-bell-tower-burned-tower-jpg.jpg",
    "https://media.forgecdn.net/attachments/1244/554/cobbleverse-realistic-shaders-jpg.jpg",
];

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

pub fn gallery(root: &Path, entry: &Entry, local_only: bool) -> Vec<ColorImage> {
    let mut paths: Vec<_> = fs::read_dir(root.join("modpacks/gallery").join(&entry.id))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ["png", "jpg", "jpeg", "webp"]
                        .iter()
                        .any(|format| ext.eq_ignore_ascii_case(format))
                })
        })
        .collect();
    paths.sort();
    let local: Vec<_> = paths
        .into_iter()
        .take(MAX_SLIDES)
        .filter_map(|path| read_gallery_image(File::open(path).ok()?).map(|(image, _)| image))
        .collect();
    if !local.is_empty() {
        return local;
    }

    let mut urls: Vec<_> = entry
        .gallery
        .iter()
        .map(String::as_str)
        .take(MAX_SLIDES)
        .collect();
    if urls.is_empty() && entry.id == "cobbleverse" {
        urls.extend_from_slice(COBBLEVERSE_GALLERY);
    }
    let http = network::agent();
    let cache = root.join("data/gallery").join(&entry.id);
    urls.into_iter()
        .filter_map(|url| {
            network::https(url).ok()?;
            let key = format!("{:x}", Sha256::digest(url.as_bytes()));
            let path = cache.join(format!("{key}.image"));
            if let Some((image, _)) = File::open(&path).ok().and_then(read_gallery_image) {
                return Some(image);
            }
            if local_only {
                return None;
            }
            let mut response = http
                .get(url)
                .config()
                .timeout_global(Some(Duration::from_secs(8)))
                .build()
                .call()
                .ok()?;
            let (image, bytes) = read_gallery_image(response.body_mut().as_reader())?;
            let _ = files::atomic_write(&path, &bytes);
            Some(image)
        })
        .collect()
}

fn read_gallery_image(reader: impl Read) -> Option<(ColorImage, Vec<u8>)> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_GALLERY_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_GALLERY_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(1280, 720);
    Some((pixels(&image), bytes))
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
