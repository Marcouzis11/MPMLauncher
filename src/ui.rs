use crate::{
    artwork,
    catalog::{self, ArchivePolicy, Catalog, Entry},
    language::{Language, Message, without_accents},
    network,
    offline::valid_nickname,
    pack::ModInventory,
    runtime::Portable,
};
use eframe::egui::{self, Color32, RichText, Stroke, emath::GuiRounding};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

mod icons;
mod pack_settings;
use pack_settings::SettingsPanel;

const BG: Color32 = Color32::from_rgb(23, 22, 21);
const BAR: Color32 = Color32::from_rgb(38, 36, 35);
const PANEL: Color32 = Color32::from_rgb(49, 45, 44);
const FIELD: Color32 = Color32::from_rgb(57, 53, 52);
const BORDER: Color32 = Color32::from_rgb(92, 87, 85);
const BORDER_WIDTH: f32 = 2.0;
const LETTER_SPACING: f32 = 0.25;
const TEXT: Color32 = Color32::from_rgb(245, 243, 241);
const MUTED: Color32 = Color32::from_rgb(190, 185, 182);
const ACCENT: Color32 = Color32::from_rgb(144, 208, 117);
const TINT: Color32 = Color32::from_rgb(68, 64, 62);
const PLAY_GREEN: Color32 = Color32::from_rgb(60, 133, 39);
const PLAY_HIGHLIGHT: Color32 = Color32::from_rgb(108, 195, 73);
const PLAY_SHADE: Color32 = Color32::from_rgb(42, 100, 28);
const AMBER: Color32 = Color32::from_rgb(245, 211, 142);
const ERROR: Color32 = Color32::from_rgb(255, 170, 155);
const DANGER: Color32 = Color32::from_rgb(143, 41, 43);

enum Event {
    Catalogue(Catalog),
    UpdatedEntry(Entry),
    Logo(String, egui::ColorImage),
    Gallery(String, Vec<egui::ColorImage>),
    Inventory(String, Instant, Result<ModInventory, String>),
    Progress(Message),
    Finished(Action, Message),
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Install,
    Update,
    Reinstall,
    Uninstall,
    PlayOffline,
    PlayPremium,
}

#[derive(Clone, Copy, PartialEq)]
enum PackState {
    Uninstalled,
    Current,
    NeedsUpdate,
}

fn primary_action(
    language: Language,
    allow_play: bool,
    state: PackState,
    premium: bool,
    has_archive: bool,
) -> (&'static str, Option<Action>) {
    if state == PackState::NeedsUpdate {
        return (
            language.text("Actualizar modpack", "Update modpack"),
            Some(Action::Update),
        );
    }
    if state == PackState::Uninstalled {
        let label = if has_archive || !allow_play {
            language.text("Instalar modpack", "Install modpack")
        } else {
            language.text("Descargar e instalar", "Download and install")
        };
        (label, Some(Action::Install))
    } else if allow_play {
        let action = if premium {
            Action::PlayPremium
        } else {
            Action::PlayOffline
        };
        (language.text("Jugar", "Play"), Some(action))
    } else {
        (language.text("Abrir instancia", "Open instance"), None)
    }
}

struct UninstallPrompt {
    entry: Entry,
    focus_cancel: bool,
}

pub struct Launcher {
    portable: Portable,
    local_only: bool,
    allow_play: bool,
    premium: bool,
    nickname: String,
    entries: Vec<Entry>,
    selected: Option<String>,
    notices: Vec<Message>,
    catalogue_tab: bool,
    installed: HashMap<String, String>,
    logos: HashMap<String, egui::TextureHandle>,
    pending_logos: Vec<(String, egui::ColorImage)>,
    block: egui::TextureHandle,
    scene: Option<egui::TextureHandle>,
    gallery_pack: Option<String>,
    gallery: Vec<egui::TextureHandle>,
    gallery_pending: Vec<egui::ColorImage>,
    gallery_loading: bool,
    slide: usize,
    slide_after: Instant,
    status: Option<Message>,
    language: Language,
    uninstall_prompt: Option<UninstallPrompt>,
    settings_panel: Option<SettingsPanel>,
    inventory: Option<(String, Result<ModInventory, String>)>,
    inventory_pending: Option<Instant>,
    scan_after: Instant,
    busy: bool,
    loading: bool,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
}

impl Launcher {
    pub fn new(
        portable: Portable,
        local_only: bool,
        allow_play: bool,
        icon: &egui::IconData,
        ctx: &egui::Context,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        configure_theme(ctx);
        let nickname = portable.nickname();
        let language = Language::load(&portable.data);
        let mut app = Self {
            portable,
            local_only,
            allow_play,
            premium: false,
            nickname,
            entries: Vec::new(),
            selected: None,
            notices: Vec::new(),
            catalogue_tab: false,
            installed: HashMap::new(),
            logos: HashMap::new(),
            pending_logos: Vec::new(),
            block: artwork::block(ctx, icon),
            scene: artwork::scene(ctx),
            gallery_pack: None,
            gallery: Vec::new(),
            gallery_pending: Vec::new(),
            gallery_loading: false,
            slide: 0,
            slide_after: Instant::now(),
            status: None,
            language,
            uninstall_prompt: None,
            settings_panel: None,
            inventory: None,
            inventory_pending: None,
            scan_after: Instant::now(),
            busy: false,
            loading: false,
            sender,
            receiver,
        };
        app.refresh(ctx);
        app
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        if self.loading {
            return;
        }
        self.loading = true;
        let root = self.portable.root.clone();
        let local_only = self.local_only;
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let catalog = catalog::load(&root, local_only);
            let entries = catalog.entries.clone();
            if sender.send(Event::Catalogue(catalog)).is_err() {
                return;
            }
            ctx.request_repaint();
            let http = network::agent();
            for entry in entries {
                if let Some(logo) = artwork::logo(&root, &entry, &http) {
                    if sender.send(Event::Logo(entry.id, logo)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            }
        });
    }

    fn act(&mut self, ctx: &egui::Context, entry: Entry, action: Action) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = Some(if action == Action::Uninstall {
            Message::new("Desinstalando el modpack...", "Uninstalling the modpack...")
        } else {
            Message::new("Preparando la instancia...", "Setting up the instance...")
        });
        let launcher = self.portable.clone();
        let local_only = self.local_only;
        let nickname = self.nickname.trim().to_owned();
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress_ctx = ctx.clone();
            let progress = move |message| {
                let _ = progress_sender.send(Event::Progress(message));
                progress_ctx.request_repaint();
            };
            let mut entry = entry;
            let mut action = action;
            let run = || {
                if !local_only
                    && action != Action::Uninstall
                    && let Some(latest) = catalog::latest_vps_entry(&entry, &launcher.data)
                {
                    entry = latest;
                    if action != Action::Reinstall && launcher.installed(&entry).is_some() {
                        action = Action::Update;
                    }
                    let _ = sender.send(Event::UpdatedEntry(entry.clone()));
                    ctx.request_repaint();
                }
                if matches!(action, Action::PlayOffline | Action::PlayPremium) {
                    let revision = launcher.installed(&entry).ok_or_else(|| {
                        anyhow::anyhow!("La instancia cambio. Instala el modpack antes de jugar.")
                    })?;
                    if !entry.installed_only
                        && (!revision.eq_ignore_ascii_case(entry.fingerprint())
                            || launcher.mod_inventory(&entry, true)?.needs_repair())
                    {
                        action = Action::Update;
                    }
                }
                match action {
                    Action::Install | Action::Update => {
                        launcher.setup(&entry, ArchivePolicy::Reuse, &progress)
                    }
                    Action::Reinstall => {
                        launcher.setup(&entry, ArchivePolicy::Redownload, &progress)
                    }
                    Action::Uninstall => launcher.uninstall(&entry),
                    Action::PlayOffline => launcher.launch_offline(&entry, &nickname, progress),
                    Action::PlayPremium => launcher.launch_premium(&entry, &progress),
                }
            };
            let status = match run() {
                Ok(()) => match action {
                    Action::Install | Action::Update => {
                        Message::new("Listo para jugar!", "Ready to play!")
                    }
                    Action::Reinstall => Message::new(
                        "Modpack reinstalado. Se conservaron tus mundos.",
                        "Modpack reinstalled. Your worlds were kept.",
                    ),
                    Action::Uninstall => {
                        Message::new("Modpack y mundos borrados.", "Modpack and worlds deleted.")
                    }
                    Action::PlayOffline | Action::PlayPremium => {
                        Message::new("Iniciando Minecraft.", "Starting Minecraft.")
                    }
                },
                Err(error) => {
                    let message = match action {
                        Action::Install => Message::new(
                            "No se pudo instalar el modpack.",
                            "Could not install the modpack.",
                        ),
                        Action::Update => Message::new(
                            "No se pudo actualizar el modpack.",
                            "Could not update the modpack.",
                        ),
                        Action::Reinstall => Message::new(
                            "No se pudo reinstalar el modpack.",
                            "Could not reinstall the modpack.",
                        ),
                        Action::Uninstall => Message::new(
                            "No se pudo desinstalar el modpack.",
                            "Could not uninstall the modpack.",
                        ),
                        Action::PlayOffline | Action::PlayPremium => Message::new(
                            "No se pudo iniciar Minecraft.",
                            "Could not start Minecraft.",
                        ),
                    };
                    message.with_detail(format!("{error:#}"))
                }
            };
            let _ = sender.send(Event::Finished(action, status));
            ctx.request_repaint();
        });
    }

    fn scan_mods(&mut self, ctx: &egui::Context) {
        let selected = self
            .settings_panel
            .as_ref()
            .map(|panel| panel.entry.id.as_str())
            .or(self.selected.as_deref());
        let Some(entry) = self.entries.iter().find(|entry| {
            selected == Some(entry.id.as_str()) && self.installed.contains_key(&entry.id)
        }) else {
            return;
        };
        if self.busy || self.inventory_pending.is_some() {
            return;
        }
        let now = Instant::now();
        if now < self.scan_after {
            ctx.request_repaint_after(self.scan_after - now);
            return;
        }
        self.inventory_pending = Some(now);
        self.scan_after = now + Duration::from_secs(2);
        let entry = entry.clone();
        let portable = self.portable.clone();
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let inventory = portable
                .mod_inventory(&entry, false)
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(Event::Inventory(entry.id, now, inventory));
            ctx.request_repaint();
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.image((self.block.id(), egui::vec2(32.0, 32.0)));
            ui.label(pixel_text("MPMLauncher").size(32.0));
            if !self.allow_play {
                ui.label(
                    pixel_text(self.language.text("Solo modpacks", "Modpacks only"))
                        .small()
                        .color(MUTED),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::language(ui, self.language).clicked() {
                    self.language = self.language.other();
                    if let Err(error) = self.language.save(&self.portable.data) {
                        self.status = Some(
                            Message::new(
                                "No se pudo guardar el idioma.",
                                "Could not save the language setting.",
                            )
                            .with_detail(format!("{error:#}")),
                        );
                    }
                    ui.ctx().request_repaint();
                }
            });
        });
    }

    fn visible(&self, entry: &Entry) -> bool {
        self.catalogue_tab || self.installed.contains_key(&entry.id)
    }

    fn keep_selection_visible(&mut self) {
        if !self
            .entries
            .iter()
            .any(|entry| self.selected.as_deref() == Some(&entry.id) && self.visible(entry))
        {
            self.selected = self
                .entries
                .iter()
                .find(|entry| self.visible(entry))
                .map(|entry| entry.id.clone());
        }
    }

    fn update_installed(&mut self) {
        self.installed = self
            .entries
            .iter()
            .filter_map(|entry| {
                self.portable
                    .installed(entry)
                    .map(|revision| (entry.id.clone(), revision))
            })
            .collect();
    }

    fn library(&mut self, ui: &mut egui::Ui) {
        let language = self.language;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), icons::REFRESH_SIZE.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.heading(pixel_text("Modpacks"));
                if icons::refresh(
                    ui,
                    language.text("Actualizar", "Refresh"),
                    !self.busy && !self.loading,
                )
                .clicked()
                {
                    self.refresh(ui.ctx());
                }
            },
        );
        ui.add_enabled_ui(!self.busy, |ui| {
            ui.horizontal(|ui| {
                let before = self.catalogue_tab;
                if ui
                    .add(select(language.text("Instalados", "Installed"), !before))
                    .clicked()
                {
                    self.catalogue_tab = false;
                }
                if ui
                    .add(select(language.text("Catalogo", "Catalog"), before))
                    .clicked()
                {
                    self.catalogue_tab = true;
                }
                if self.catalogue_tab != before {
                    self.keep_selection_visible();
                    self.status = None;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in &self.entries {
                    if !self.visible(entry) {
                        continue;
                    }
                    let selected = self.selected.as_deref() == Some(&entry.id);
                    let has_settings = self.installed.contains_key(&entry.id);
                    let size = if has_settings { 30.0 } else { 36.0 };
                    let icon = egui::Image::new((self.icon(entry).id(), egui::Vec2::splat(size)));
                    let label = pixel_text(&entry.name).size(16.0);
                    let tile = egui::Button::image_and_text(icon, label)
                        .selected(selected)
                        .fill(if selected { TINT } else { FIELD })
                        .stroke(Stroke::new(
                            BORDER_WIDTH,
                            if selected { ACCENT } else { BORDER },
                        ))
                        .corner_radius(0)
                        .truncate();
                    let row = ui
                        .horizontal(|ui| {
                            let reserved = if has_settings {
                                32.0 + ui.spacing().item_spacing.x
                            } else {
                                0.0
                            };
                            let width = ui.available_width() - reserved;
                            let tile_response = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(width, 48.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add_enabled(
                                            !self.busy,
                                            tile.min_size(egui::vec2(width, 48.0)),
                                        )
                                        .on_hover_text(pixel_text(&entry.name))
                                    },
                                )
                                .inner;
                            let more = has_settings
                                && icons::more(
                                    ui,
                                    language.text("Configurar modpack", "Modpack settings"),
                                    !self.busy,
                                )
                                .clicked();
                            (tile_response.clicked(), more)
                        })
                        .inner;
                    if row.0 || row.1 {
                        self.selected = Some(entry.id.clone());
                        self.status = None;
                        self.scan_after = Instant::now();
                        if row.1 {
                            self.settings_panel =
                                Some(SettingsPanel::new(&self.portable, entry.clone()));
                        }
                        break;
                    }
                }
                if self.loading {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(13.0).color(ACCENT));
                        ui.label(
                            pixel_text(language.text("Cargando...", "Loading...")).color(MUTED),
                        );
                    });
                }
                if !self.loading && !self.entries.iter().any(|entry| self.visible(entry)) {
                    let text = if self.catalogue_tab {
                        language.text("El catalogo no tiene modpacks.", "The catalog is empty.")
                    } else {
                        language.text(
                            "Aun no hay modpacks instalados.",
                            "No modpacks installed yet.",
                        )
                    };
                    ui.label(pixel_text(text).color(MUTED));
                }
                if self.catalogue_tab {
                    for notice in &self.notices {
                        show_message(ui, language, notice, MUTED);
                    }
                }
            });
    }

    fn icon(&self, entry: &Entry) -> &egui::TextureHandle {
        self.logos.get(&entry.id).unwrap_or(&self.block)
    }

    fn load_gallery(&mut self, ctx: &egui::Context, entry: &Entry) {
        if self.gallery_pack.as_ref() == Some(&entry.id) {
            return;
        }
        self.gallery_pack = Some(entry.id.clone());
        self.gallery.clear();
        self.gallery_pending.clear();
        self.gallery_loading = true;
        self.slide = 0;
        self.slide_after = Instant::now() + Duration::from_secs(7);
        let root = self.portable.root.clone();
        let local_only = self.local_only;
        let entry = entry.clone();
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let images = artwork::gallery(&root, &entry, local_only);
            let _ = sender.send(Event::Gallery(entry.id, images));
            ctx.request_repaint();
        });
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        let language = self.language;
        let entry = self
            .entries
            .iter()
            .find(|entry| self.selected.as_deref() == Some(&entry.id))
            .cloned();
        let running = self.portable.game_running();
        if let Some(entry) = entry {
            self.load_gallery(ui.ctx(), &entry);
            let installed = self.installed.get(&entry.id);
            let mods = self
                .inventory
                .as_ref()
                .filter(|(id, _)| *id == entry.id)
                .and_then(|(_, inventory)| inventory.as_ref().ok());
            let needs_update = installed
                .is_some_and(|hash| !hash.eq_ignore_ascii_case(entry.fingerprint()))
                || (!entry.installed_only && mods.is_some_and(ModInventory::needs_repair));
            let state = if installed.is_none() {
                PackState::Uninstalled
            } else if needs_update {
                PackState::NeedsUpdate
            } else {
                PackState::Current
            };
            let badge = if state == PackState::NeedsUpdate {
                (
                    language.text("Actualizacion disponible", "Update available"),
                    AMBER,
                )
            } else if mods.is_some_and(|mods| !mods.external.is_empty()) {
                (
                    language.text("Mods externos detectados", "External mods detected"),
                    AMBER,
                )
            } else if state == PackState::Current {
                (language.text("Instalado", "Installed"), ACCENT)
            } else {
                (language.text("Disponible", "Available"), TEXT)
            };
            egui::Panel::bottom("pack-controls")
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(PANEL)
                        .stroke(Stroke::new(BORDER_WIDTH, BORDER))
                        .inner_margin(egui::Margin::symmetric(13, 10)),
                )
                .show_inside(ui, |ui| self.controls(ui, &entry, state, running));

            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show_inside(ui, |ui| self.preview(ui, Some(&entry), badge));
        } else {
            self.preview(ui, None, ("", TEXT));
            ui.add_space(4.0);
            if self.loading {
                ui.label(pixel_text(
                    language.text("Cargando modpacks...", "Loading modpacks..."),
                ));
            } else if self.catalogue_tab && self.entries.is_empty() {
                ui.label(pixel_text(language.text(
                    "Agrega un ZIP de CurseForge a modpacks y pulsa Actualizar.",
                    "Add a CurseForge ZIP to modpacks and click Refresh.",
                )));
            } else {
                ui.label(pixel_text(language.text(
                    "Elige un modpack del catalogo para instalarlo.",
                    "Choose a modpack from the catalog to install it.",
                )));
            }
            self.feedback(ui, running);
        }
        if running || self.busy {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    fn preview(
        &mut self,
        ui: &mut egui::Ui,
        entry: Option<&Entry>,
        (state, color): (&str, Color32),
    ) {
        let width = ui.available_width();
        let room = if entry.is_some() { 12.0 } else { 62.0 };
        let height = (ui.available_height() - room).clamp(84.0, 340.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        if entry.is_some() && self.gallery.len() > 1 {
            let now = Instant::now();
            if ui.rect_contains_pointer(rect) {
                self.slide_after = now + Duration::from_secs(7);
            } else if now >= self.slide_after {
                self.step_slide(1);
            }
            ui.ctx()
                .request_repaint_after(self.slide_after.saturating_duration_since(now));
        }
        let paint = ui.painter();
        paint.rect_filled(rect, 0, BG);
        if let Some(entry) = entry {
            if let Some(texture) = self.gallery.get(self.slide) {
                let size = texture.size_vec2();
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
                egui::Image::new((texture.id(), image_rect.size())).paint_at(ui, image_rect);
            } else {
                let size = egui::Vec2::splat(rect.height().min(128.0) * 0.63);
                egui::Image::new((self.icon(entry).id(), size))
                    .paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
            }
        } else if let Some(texture) = &self.scene {
            let size = texture.size_vec2();
            let scale = (rect.width() / size.x).max(rect.height() / size.y);
            let uv =
                egui::Rect::from_center_size(egui::pos2(0.5, 0.5), rect.size() / (size * scale));
            egui::Image::new((texture.id(), rect.size()))
                .uv(uv)
                .paint_at(ui, rect);
        }
        paint.rect_stroke(
            rect,
            0,
            Stroke::new(BORDER_WIDTH, BORDER),
            egui::StrokeKind::Inside,
        );
        if entry.is_some() && self.gallery.len() > 1 {
            let inner = rect.shrink(BORDER_WIDTH);
            let edge_width = 50.0_f32.min(inner.width() / 3.0);
            let language = self.language;
            for (previous, edge, label) in [
                (
                    true,
                    inner.with_max_x(inner.left() + edge_width),
                    language.text("Imagen anterior", "Previous image"),
                ),
                (
                    false,
                    inner.with_min_x(inner.right() - edge_width),
                    language.text("Imagen siguiente", "Next image"),
                ),
            ] {
                if icons::carousel_edge(ui, edge, previous, label).clicked() {
                    self.step_slide(if previous { -1 } else { 1 });
                    ui.request_repaint();
                }
            }
        }
        if !state.is_empty() {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(11.0))
                    .layout(egui::Layout::bottom_up(egui::Align::Min)),
                |ui| {
                    egui::Frame::new()
                        .fill(BG)
                        .stroke(Stroke::new(BORDER_WIDTH, BORDER))
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.label(pixel_text(state).small().color(color));
                        });
                },
            );
        }
        if entry.is_some() && (self.gallery.len() > 1 || self.gallery_loading) {
            let language = self.language;
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(11.0))
                    .layout(egui::Layout::bottom_up(egui::Align::Max)),
                |ui| {
                    if self.gallery_loading {
                        ui.label(
                            pixel_text(language.text("Cargando imagenes...", "Loading images..."))
                                .small()
                                .color(MUTED),
                        );
                    } else {
                        egui::Frame::new()
                            .fill(BG)
                            .stroke(Stroke::new(BORDER_WIDTH, BORDER))
                            .inner_margin(egui::Margin::symmetric(5, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    pixel_text(format!(
                                        "{}/{}",
                                        self.slide + 1,
                                        self.gallery.len()
                                    ))
                                    .small(),
                                );
                            });
                    }
                },
            );
        }
    }

    fn step_slide(&mut self, direction: isize) {
        self.slide =
            (self.slide as isize + direction).rem_euclid(self.gallery.len() as isize) as usize;
        self.slide_after = Instant::now() + Duration::from_secs(7);
    }

    fn controls(&mut self, ui: &mut egui::Ui, entry: &Entry, state: PackState, running: bool) {
        let language = self.language;
        let installed = state != PackState::Uninstalled;
        let current = state == PackState::Current;
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.image((self.icon(entry).id(), egui::vec2(40.0, 40.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(pixel_text(&entry.name).size(32.0)).truncate())
                    .on_hover_text(pixel_text(&entry.name));
                let version = if entry.minecraft.is_empty() {
                    "Minecraft Java".into()
                } else {
                    format!("Minecraft {}", entry.minecraft)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(pixel_text(version).small().color(ACCENT));
                    if !entry.loader.is_empty() {
                        ui.label(pixel_text(&entry.loader).small().color(MUTED));
                    }
                    if !entry.version.is_empty() {
                        ui.label(
                            pixel_text(format!("Pack {}", entry.version))
                                .small()
                                .color(MUTED),
                        );
                    }
                });
            });
        });
        ui.separator();
        let enabled = !self.busy && !self.loading && !running;
        if self.allow_play {
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(select(
                            language.text("No Premium", "Offline"),
                            !self.premium,
                        ))
                        .clicked()
                    {
                        self.premium = false;
                    }
                    if ui
                        .add(select("Premium", self.premium))
                        .on_hover_text(language.text(
                            "Entra con Microsoft mediante Prism.",
                            "Sign in to Microsoft through Prism.",
                        ))
                        .clicked()
                    {
                        self.premium = true;
                    }
                    if !self.premium {
                        let label = ui.label(pixel_text(language.text("Jugador", "Player")));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.nickname)
                                .hint_text(pixel_text(language.text("Tu nombre", "Your name")))
                                .layouter(&mut layout_player_name)
                                .desired_width(115.0)
                                .min_size(egui::vec2(115.0, 28.0)),
                        )
                        .labelled_by(label.id);
                    }
                });
            });
        } else if current
            && ui
                .add(button(language.text("Copiar ruta", "Copy path")))
                .clicked()
        {
            let path = self.portable.instance(&entry.id).join("minecraft");
            ui.ctx().copy_text(path.display().to_string());
        }

        let has_archive = !current
            && entry
                .local_archive(&self.portable.data, entry.fingerprint())
                .is_some();
        let (label, action) =
            primary_action(language, self.allow_play, state, self.premium, has_archive);
        let nickname_ready =
            action != Some(Action::PlayOffline) || valid_nickname(self.nickname.trim());
        let (_, (primary, reinstall, uninstall)) =
            egui::containers::Sides::new()
                .shrink_left()
                .height(34.0)
                .show(
                    ui,
                    |ui| {
                        if self.status.is_some() || running {
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 34.0),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| {
                                    if self
                                        .status
                                        .as_ref()
                                        .is_none_or(|message| message.progress.is_none())
                                    {
                                        ui.add_space(7.0);
                                    }
                                    self.feedback(ui, running);
                                },
                            );
                        } else if !nickname_ready {
                            let color = if self.nickname.trim().is_empty() {
                                MUTED
                            } else {
                                ERROR
                            };
                            ui.add(
                                egui::Label::new(
                                    pixel_text(language.text(
                                        "3-16 letras, cifras o _",
                                        "3-16 letters, digits or _",
                                    ))
                                    .small()
                                    .color(color),
                                )
                                .truncate(),
                            )
                            .on_hover_text(language.text(
                                "Usa letras de A a Z, cifras o guiones bajos.",
                                "Use letters A to Z, digits or underscores.",
                            ));
                        }
                    },
                    |ui| {
                        let can_play = enabled && nickname_ready;
                        let chosen = if self.allow_play {
                            pixel_play_button(
                                ui,
                                label,
                                can_play && (current || !entry.installed_only),
                                state,
                            )
                        } else {
                            ui.add_enabled(enabled, button(label).min_size(egui::vec2(82.0, 34.0)))
                        };
                        let reinstall = ui
                            .add_enabled(
                                enabled && !entry.installed_only && installed,
                                button(language.text("Reinstalar", "Reinstall"))
                                    .min_size(egui::vec2(98.0, 34.0)),
                            )
                            .on_hover_text(language.text(
                                "Descarga de nuevo los packs en linea y conserva tus mundos.",
                                "Downloads online packs again and keeps your worlds.",
                            ))
                            .on_disabled_hover_text(language.text(
                                "Requiere un pack instalado, su ZIP disponible y el juego cerrado.",
                                "Requires an installed pack, an available ZIP and a closed game.",
                            ))
                            .clicked();
                        let uninstall = icons::trash(
                            ui,
                            language.text("Desinstalar", "Uninstall"),
                            enabled && installed,
                        )
                        .clicked();
                        (chosen.clicked(), reinstall, uninstall)
                    },
                );
        if primary {
            if let Some(action) = action {
                self.act(ui.ctx(), entry.clone(), action);
            } else if let Err(error) = self.portable.open_instance(entry) {
                self.status = Some(
                    Message::new(
                        "No se pudo abrir la instancia.",
                        "Could not open the instance.",
                    )
                    .with_detail(format!("{error:#}")),
                );
            }
        } else if reinstall {
            self.act(ui.ctx(), entry.clone(), Action::Reinstall);
        } else if uninstall {
            self.uninstall_prompt = Some(UninstallPrompt {
                entry: entry.clone(),
                focus_cancel: true,
            });
        }
    }

    fn uninstall_dialog(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.uninstall_prompt else {
            return;
        };
        let language = self.language;
        let focus_cancel = std::mem::take(&mut prompt.focus_cancel);
        let modal = egui::Modal::new(egui::Id::new("uninstall-modpack"))
            .backdrop_color(Color32::from_black_alpha(174))
            .frame(egui::Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(3.0_f32, BORDER))
                .inner_margin(egui::Margin::same(18))
                .shadow(egui::epaint::Shadow { offset: [4, 4], blur: 0, spread: 0, color: Color32::BLACK }))
            .show(ctx, |ui| {
                ui.set_width(355.0);
                ui.heading(pixel_text(language.text("Seguro que quieres borrarlo?", "Are you sure you want to remove it?")));
                ui.label(pixel_text(&prompt.entry.name).color(ACCENT));
                ui.label(pixel_text(language.text(
                    "Tus mundos se van a borrar con el modpack. Guardalos antes de continuar si no quieres perderlos.",
                    "Your worlds will be deleted with the modpack. Back them up before continuing if you want to keep them.",
                )).color(ERROR));
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let uninstall = ui.add(button(language.text("Desinstalar", "Uninstall"))
                        .fill(DANGER).stroke(Stroke::new(BORDER_WIDTH, ERROR))
                        .min_size(egui::vec2(110.0, 34.0)));
                    let cancel = ui.add(button(language.text("Cancelar", "Cancel")).min_size(egui::vec2(86.0, 34.0)));
                    if focus_cancel {
                        cancel.request_focus();
                    }
                    (cancel.clicked(), uninstall.clicked())
                }).inner
            });
        let (cancel, uninstall) = modal.inner;
        if uninstall {
            if let Some(prompt) = self.uninstall_prompt.take() {
                self.act(ctx, prompt.entry, Action::Uninstall);
            }
        } else if cancel || modal.should_close() {
            self.uninstall_prompt = None;
        }
    }

    fn feedback(&self, ui: &mut egui::Ui, running: bool) {
        if let Some(message) = &self.status {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let color = if message.detail.is_some() {
                    ERROR
                } else {
                    TEXT
                };
                let status = ui.add(
                    egui::Label::new(pixel_text(message.text(self.language)).small().color(color))
                        .truncate(),
                );
                if let Some(detail) = &message.detail {
                    status.on_hover_text(pixel_text(detail));
                }
                if let Some(progress) = message.progress {
                    let fraction = progress
                        .total
                        .map(|total| (progress.completed as f64 / total as f64).clamp(0.0, 1.0));
                    let (stats, tooltip) = if let Some(fraction) = fraction {
                        let percent = (fraction * 100.0).floor() as u8;
                        if let Some(remaining) = progress.remaining {
                            let seconds = remaining.as_secs_f64().ceil() as u64;
                            let time = if seconds >= 3600 {
                                format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
                            } else if seconds >= 60 {
                                format!("{}m {:02}s", seconds / 60, seconds % 60)
                            } else {
                                format!("{seconds}s")
                            };
                            (
                                format!("{percent}% | ~{time}"),
                                self.language
                                    .text("Tiempo estimado restante", "Estimated time remaining"),
                            )
                        } else {
                            (
                                format!("{percent}% | ..."),
                                self.language
                                    .text("Calculando tiempo...", "Estimating time..."),
                            )
                        }
                    } else {
                        (
                            format!("{:.1} MiB", progress.completed as f64 / 1_048_576.0),
                            self.language.text("Datos descargados", "Downloaded data"),
                        )
                    };
                    let stats = egui::WidgetText::from(pixel_text(stats).small().color(MUTED))
                        .into_galley(
                            ui,
                            Some(egui::TextWrapMode::Extend),
                            f32::INFINITY,
                            egui::TextStyle::Small,
                        );
                    let gap = ui.spacing().item_spacing.x;
                    let indicator_width = if fraction.is_some() {
                        (ui.available_width() - stats.size().x - gap).clamp(0.0, 108.0)
                    } else {
                        13.0
                    };
                    ui.allocate_ui_with_layout(
                        egui::vec2(indicator_width + gap + stats.size().x, stats.size().y),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if let Some(fraction) = fraction {
                                ui.add(
                                    egui::ProgressBar::new(fraction as f32)
                                        .desired_width(indicator_width)
                                        .desired_height(8.0)
                                        .corner_radius(0)
                                        .fill(ACCENT),
                                );
                            } else {
                                ui.add(egui::Spinner::new().size(indicator_width).color(ACCENT));
                            }
                            ui.label(stats).on_hover_text(pixel_text(tooltip));
                        },
                    );
                }
            });
        } else if running {
            ui.vertical_centered(|ui| {
                ui.label(
                    pixel_text(
                        self.language
                            .text("Minecraft sigue abierto.", "Minecraft is running."),
                    )
                    .small()
                    .color(MUTED),
                );
            });
        }
    }
}

fn configure_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, data) in [
        (
            "Minecraft",
            include_bytes!("../assets/fonts/Minecraft.ttf").as_slice(),
        ),
        (
            "Pixelify Sans",
            include_bytes!("../assets/fonts/PixelifySans.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), egui::FontData::from_static(data).into());
    }
    for family in fonts.families.values_mut() {
        family.splice(0..0, ["Minecraft".to_owned(), "Pixelify Sans".to_owned()]);
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.text_options.alpha_from_coverage = egui::epaint::AlphaFromCoverage::Linear;
    style.visuals.panel_fill = BG;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.extreme_bg_color = BG;
    style.visuals.selection.bg_fill = TINT;
    style.visuals.selection.stroke = Stroke::new(BORDER_WIDTH, ACCENT);
    style.visuals.window_corner_radius = 0.into();
    style.visuals.menu_corner_radius = 0.into();
    for widget in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.corner_radius = 0.into();
        widget.bg_fill = FIELD;
        widget.weak_bg_fill = FIELD;
        widget.bg_stroke = Stroke::new(BORDER_WIDTH, BORDER);
        widget.fg_stroke = Stroke::new(BORDER_WIDTH, TEXT);
        widget.expansion = 0.0;
    }
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(BORDER_WIDTH, ACCENT);
    style.visuals.widgets.hovered.weak_bg_fill = TINT;
    style.visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, ACCENT);
    style.visuals.widgets.active.weak_bg_fill = TINT;
    style.spacing.item_spacing = egui::vec2(7.0, 7.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.interact_size.y = 29.0;
    for (text, size) in [
        (egui::TextStyle::Heading, 24.0),
        (egui::TextStyle::Body, 16.0),
        (egui::TextStyle::Button, 16.0),
        (egui::TextStyle::Small, 16.0),
    ] {
        style
            .text_styles
            .insert(text, egui::FontId::proportional(size));
    }
    ctx.set_global_style(style);
}

fn pixel_text(text: impl Into<String>) -> RichText {
    RichText::new(without_accents(text.into())).extra_letter_spacing(LETTER_SPACING)
}

fn show_message(ui: &mut egui::Ui, language: Language, message: &Message, color: Color32) {
    let label = ui.label(pixel_text(message.text(language)).small().color(color));
    if let Some(detail) = &message.detail {
        label.on_hover_text(pixel_text(detail));
    }
}

fn layout_player_name(
    ui: &egui::Ui,
    text: &dyn egui::TextBuffer,
    _: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::simple_singleline(text.as_str().to_owned(), font, TEXT);
    job.sections[0].format.extra_letter_spacing = LETTER_SPACING;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn button(label: &str) -> egui::Button<'_> {
    egui::Button::new(pixel_text(label)).corner_radius(0)
}

fn pixel_play_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    state: PackState,
) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_response(egui::vec2(82.0, 34.0), egui::Sense::click())
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    let pressed = response.is_pointer_button_down_on();
    let (body, top, edge, icon) = if !response.enabled() {
        (FIELD, BORDER, BG, MUTED)
    } else if pressed {
        (PLAY_GREEN, PLAY_SHADE, PLAY_SHADE, Color32::WHITE)
    } else {
        let body = if response.hovered() {
            Color32::from_rgb(70, 147, 45)
        } else {
            PLAY_GREEN
        };
        (body, PLAY_HIGHLIGHT, PLAY_SHADE, Color32::WHITE)
    };

    let painter = ui.painter();
    let scale = painter.pixels_per_point();
    let rect = response.rect.round_to_pixels(scale);
    let bevel = rect.shrink(2.0);
    let face = bevel.shrink(2.0);
    painter.rect_filled(rect, 0, Color32::BLACK);
    painter.rect_filled(bevel, 0, edge);
    painter.rect_filled(face, 0, body);
    painter.rect_filled(
        egui::Rect::from_min_max(bevel.left_top(), egui::pos2(bevel.right(), face.top())),
        0,
        top,
    );
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            0,
            Stroke::new(BORDER_WIDTH, TEXT),
            egui::StrokeKind::Inside,
        );
    }

    let pixel = 2.0_f32.round_to_pixels(scale);
    let center = rect.center() + egui::vec2(0.0, if pressed { pixel } else { 0.0 });
    match state {
        PackState::Uninstalled => {
            icons::download(painter, center, icon);
            return response.on_hover_text(label);
        }
        PackState::NeedsUpdate => {
            icons::refresh_symbol(painter, center, icon);
            return response.on_hover_text(label);
        }
        PackState::Current => {}
    }
    let left = (center.x - 3.5 * pixel).round_to_pixels(scale);
    // Stacks of square pixels form a stepped triangle at any display scale.
    for (column, rows) in [9.0, 9.0, 7.0, 7.0, 5.0, 3.0, 1.0].into_iter().enumerate() {
        let height = rows * pixel;
        let y = (center.y - height / 2.0).round_to_pixels(scale);
        let position = egui::pos2(left + column as f32 * pixel, y);
        painter.rect_filled(
            egui::Rect::from_min_size(position, egui::vec2(pixel, height)),
            0,
            icon,
        );
    }

    response.on_hover_text(label)
}

fn select(label: &str, selected: bool) -> egui::Button<'_> {
    button(label)
        .selected(selected)
        .fill(if selected { TINT } else { FIELD })
        .stroke(Stroke::new(
            BORDER_WIDTH,
            if selected { ACCENT } else { BORDER },
        ))
}

impl eframe::App for Launcher {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                Event::Catalogue(catalog) => {
                    let first_load = self.entries.is_empty();
                    self.loading = false;
                    self.entries = catalog.entries;
                    self.notices = catalog.notices;
                    self.gallery_pack = None;
                    self.update_installed();
                    if first_load {
                        self.catalogue_tab = self.installed.is_empty();
                    }
                    self.keep_selection_visible();
                }
                Event::UpdatedEntry(entry) => {
                    if let Some(current) = self
                        .entries
                        .iter_mut()
                        .find(|current| current.id == entry.id)
                    {
                        *current = entry;
                    }
                }
                Event::Logo(id, image) => self.pending_logos.push((id, image)),
                Event::Gallery(id, images) => {
                    if self.gallery_pack.as_ref() == Some(&id) {
                        self.gallery_loading = false;
                        self.gallery_pending = images;
                        self.slide_after = Instant::now() + Duration::from_secs(7);
                    }
                }
                Event::Inventory(id, started, inventory) => {
                    if self.inventory_pending == Some(started) {
                        self.inventory_pending = None;
                        self.inventory = Some((id, inventory));
                    }
                }
                Event::Progress(status) => self.status = Some(status),
                Event::Finished(action, status) => {
                    self.busy = false;
                    self.update_installed();
                    if action == Action::Uninstall {
                        self.entries.retain(|entry| {
                            !entry.installed_only || self.installed.contains_key(&entry.id)
                        });
                        self.keep_selection_visible();
                        self.inventory = None;
                    }
                    if status.detail.is_none() {
                        match action {
                            Action::Install | Action::Update | Action::Reinstall => {
                                notify_installation(ctx)
                            }
                            _ => {}
                        }
                        if matches!(
                            action,
                            Action::Install
                                | Action::Update
                                | Action::Reinstall
                                | Action::Uninstall
                        ) {
                            self.inventory = None;
                            self.inventory_pending = None;
                            self.scan_after = Instant::now();
                        }
                    }
                    self.status = Some(status);
                }
            }
        }
        self.scan_mods(ctx);
        if self.busy && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        for (index, image) in self.gallery_pending.drain(..).enumerate() {
            self.gallery.push(ui.ctx().load_texture(
                format!("gallery-{index}"),
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
        // Upload when a frame will be painted, including after a minimized startup.
        for (id, image) in self.pending_logos.drain(..) {
            if self.entries.iter().any(|entry| entry.id == id) {
                let texture = ui
                    .ctx()
                    .load_texture(&id, image, egui::TextureOptions::LINEAR);
                self.logos.insert(id, texture);
            }
        }
        egui::Panel::top("top-bar")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(54.0)
            .frame(
                egui::Frame::new()
                    .fill(BAR)
                    .stroke(Stroke::new(BORDER_WIDTH, BORDER))
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show_inside(ui, |ui| self.header(ui));
        egui::Panel::left("pack-library")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(222.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(BORDER_WIDTH, BORDER))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show_inside(ui, |ui| self.library(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show_inside(ui, |ui| self.detail(ui));
        self.uninstall_dialog(ui.ctx());
        if let Some(panel) = &mut self.settings_panel {
            let inventory = self
                .inventory
                .as_ref()
                .filter(|(id, _)| *id == panel.entry.id)
                .map(|(_, mods)| mods);
            if panel.show(ui.ctx(), &self.portable, self.language, inventory) {
                self.settings_panel = None;
            }
        }
    }
}

fn notify_installation(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
        egui::UserAttentionType::Informational,
    ));
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::MB_OK,
        };
        // MessageBeep queues the configured Windows system sound and returns immediately.
        unsafe {
            MessageBeep(MB_OK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, PackState, primary_action};
    use crate::artwork;
    use crate::language::Language;

    #[test]
    fn install_only_never_chooses_minecraft_launch() {
        assert!(matches!(
            primary_action(
                Language::Spanish,
                false,
                PackState::Uninstalled,
                false,
                false
            )
            .1,
            Some(Action::Install)
        ));
        assert!(
            primary_action(Language::Spanish, false, PackState::Current, true, true)
                .1
                .is_none()
        );
        assert!(matches!(
            primary_action(Language::Spanish, true, PackState::Current, false, true).1,
            Some(Action::PlayOffline)
        ));
        assert!(matches!(
            primary_action(Language::Spanish, true, PackState::Current, true, true).1,
            Some(Action::PlayPremium)
        ));
        assert!(matches!(
            primary_action(
                Language::Spanish,
                true,
                PackState::Uninstalled,
                false,
                false
            ),
            ("Descargar e instalar", Some(Action::Install))
        ));
        assert!(matches!(
            primary_action(Language::Spanish, true, PackState::NeedsUpdate, false, true),
            ("Actualizar modpack", Some(Action::Update))
        ));
    }

    #[test]
    fn pixel_landscape_is_embedded_and_decodable() {
        let scene = artwork::scene(&eframe::egui::Context::default()).unwrap();
        let [width, height] = scene.size();
        assert!(width > height * 2);
    }
}
