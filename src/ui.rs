use crate::{
    artwork,
    catalog::{self, ArchivePolicy, Catalog, Entry},
    network,
    offline::valid_nickname,
    runtime::Portable,
};
use eframe::egui::{self, Color32, RichText, Stroke, emath::GuiRounding};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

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

enum Event {
    Catalogue(Catalog),
    Logo(String, egui::ColorImage),
    Progress(String),
    Finished(Result<String, String>),
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Install,
    Reinstall,
    PlayOffline,
    PlayPremium,
}

fn primary_action(
    allow_play: bool,
    current: bool,
    premium: bool,
) -> (&'static str, Option<Action>) {
    if allow_play {
        let action = if premium {
            Action::PlayPremium
        } else {
            Action::PlayOffline
        };
        ("Jugar", Some(action))
    } else if current {
        ("Abrir instancia", None)
    } else {
        ("Instalar modpack", Some(Action::Install))
    }
}

pub struct Launcher {
    portable: Portable,
    local_only: bool,
    allow_play: bool,
    premium: bool,
    nickname: String,
    entries: Vec<Entry>,
    selected: Option<String>,
    notice: String,
    catalogue_tab: bool,
    installed: HashMap<String, String>,
    logos: HashMap<String, egui::TextureHandle>,
    pending_logos: Vec<(String, egui::ColorImage)>,
    block: egui::TextureHandle,
    scene: Option<egui::TextureHandle>,
    status: Option<(String, bool)>,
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
        let mut app = Self {
            portable,
            local_only,
            allow_play,
            premium: false,
            nickname,
            entries: Vec::new(),
            selected: None,
            notice: String::new(),
            catalogue_tab: false,
            installed: HashMap::new(),
            logos: HashMap::new(),
            pending_logos: Vec::new(),
            block: artwork::block(ctx, icon),
            scene: artwork::scene(ctx),
            status: None,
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
        self.status = Some(("Preparando la instancia…".into(), false));
        let launcher = self.portable.clone();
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
            let run = || {
                if matches!(action, Action::Install | Action::Reinstall)
                    || launcher
                        .installed(&entry)
                        .as_deref()
                        .is_none_or(|installed| {
                            !installed.eq_ignore_ascii_case(entry.fingerprint())
                        })
                {
                    let policy = if action == Action::Reinstall {
                        ArchivePolicy::Redownload
                    } else {
                        ArchivePolicy::Reuse
                    };
                    launcher.setup(&entry, policy, &progress)?;
                }
                match action {
                    Action::Install => Ok("Modpack instalado en su propia carpeta.".into()),
                    Action::Reinstall => {
                        Ok("Modpack reinstalado. Se conservaron tus mundos.".into())
                    }
                    Action::PlayOffline => {
                        launcher.launch_offline(&entry, &nickname, progress)?;
                        Ok("Se inició el arranque de Minecraft.".into())
                    }
                    Action::PlayPremium => {
                        launcher.launch_premium(&entry, &progress)?;
                        Ok("Se inició el arranque de Minecraft.".into())
                    }
                }
            };
            let result: anyhow::Result<String> = run();
            let _ = sender.send(Event::Finished(
                result.map_err(|error| format!("{error:#}")),
            ));
            ctx.request_repaint();
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.image((self.block.id(), egui::vec2(32.0, 32.0)));
            ui.label(pixel_text("MPMLauncher").size(32.0));
            if !self.allow_play {
                ui.label(pixel_text("Solo modpacks").small().color(MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.busy && !self.loading, button("Actualizar"))
                    .clicked()
                {
                    self.refresh(ui.ctx());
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
        ui.heading(pixel_text("Modpacks"));
        ui.add_enabled_ui(!self.busy, |ui| {
            ui.horizontal(|ui| {
                let before = self.catalogue_tab;
                if ui.add(select("Instalados", !before)).clicked() {
                    self.catalogue_tab = false;
                }
                if ui.add(select("Catálogo", before)).clicked() {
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
                    let icon = egui::Image::new((self.icon(entry).id(), egui::vec2(36.0, 36.0)));
                    let label = pixel_text(&entry.name).size(16.0);
                    let tile = egui::Button::image_and_text(icon, label)
                        .selected(selected)
                        .fill(if selected { TINT } else { FIELD })
                        .stroke(Stroke::new(
                            BORDER_WIDTH,
                            if selected { ACCENT } else { BORDER },
                        ))
                        .corner_radius(0)
                        .truncate()
                        .min_size(egui::vec2(ui.available_width(), 48.0));
                    if ui
                        .add_enabled(!self.busy, tile)
                        .on_hover_text(&entry.name)
                        .clicked()
                    {
                        self.selected = Some(entry.id.clone());
                        self.status = None;
                        break;
                    }
                }
                if self.loading {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(13.0).color(ACCENT));
                        ui.label(pixel_text("Cargando…").color(MUTED));
                    });
                }
                if !self.loading && !self.entries.iter().any(|entry| self.visible(entry)) {
                    let text = if self.catalogue_tab {
                        "El catálogo está vacío."
                    } else {
                        "Todavía no instalaste modpacks."
                    };
                    ui.label(pixel_text(text).color(MUTED));
                }
                if self.catalogue_tab && !self.notice.is_empty() {
                    ui.label(pixel_text(&self.notice).small().color(MUTED));
                }
            });
    }

    fn icon(&self, entry: &Entry) -> &egui::TextureHandle {
        self.logos.get(&entry.id).unwrap_or(&self.block)
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        let entry = self
            .entries
            .iter()
            .find(|entry| self.selected.as_deref() == Some(&entry.id))
            .cloned();
        let running = self.portable.game_running();
        if let Some(entry) = entry {
            let installed = self.installed.get(&entry.id);
            let current =
                installed.is_some_and(|hash| hash.eq_ignore_ascii_case(entry.fingerprint()));
            let state = if current {
                ("Instalado", ACCENT)
            } else if installed.is_some() {
                ("Hay una actualización", AMBER)
            } else {
                ("Disponible", TEXT)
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
                .show_inside(ui, |ui| self.controls(ui, &entry, current, running));

            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show_inside(ui, |ui| {
                    self.preview(ui, state);
                    self.feedback(ui, running);
                });
        } else {
            self.preview(ui, ("", TEXT));
            ui.add_space(4.0);
            if self.loading {
                ui.label(pixel_text("Cargando modpacks…"));
            } else if self.catalogue_tab && self.entries.is_empty() {
                ui.label(pixel_text(
                    "Agregá un ZIP de CurseForge a modpacks y pulsá Actualizar.",
                ));
            } else {
                ui.label(pixel_text("Elegí un modpack del catálogo para instalarlo."));
            }
        }
        if running || self.busy {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    fn preview(&self, ui: &mut egui::Ui, (state, color): (&str, Color32)) {
        let width = ui.available_width();
        let room = if self.status.is_some() { 52.0 } else { 16.0 };
        let height = (ui.available_height() - room).clamp(84.0, 340.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let paint = ui.painter();
        paint.rect_filled(rect, 0, FIELD);
        if let Some(texture) = &self.scene {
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
    }

    fn controls(&mut self, ui: &mut egui::Ui, entry: &Entry, current: bool, running: bool) {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.image((self.icon(entry).id(), egui::vec2(40.0, 40.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(pixel_text(&entry.name).size(32.0)).truncate())
                    .on_hover_text(&entry.name);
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
        let enabled = !self.busy && !running;
        if self.allow_play {
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(select("No Premium", !self.premium)).clicked() {
                        self.premium = false;
                    }
                    if ui
                        .add(select("Premium", self.premium))
                        .on_hover_text("Iniciá sesión con Microsoft mediante Prism.")
                        .clicked()
                    {
                        self.premium = true;
                    }
                    if !self.premium {
                        let label = ui.label(pixel_text("Jugador"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.nickname)
                                .hint_text(pixel_text("Tu nombre"))
                                .layouter(&mut layout_player_name)
                                .desired_width(115.0)
                                .min_size(egui::vec2(115.0, 28.0)),
                        )
                        .labelled_by(label.id);
                    }
                });
            });
        }

        let (label, action) = primary_action(self.allow_play, current, self.premium);
        let nickname_ready =
            action != Some(Action::PlayOffline) || valid_nickname(self.nickname.trim());
        ui.horizontal_wrapped(|ui| {
            if !self.allow_play && current && ui.add(button("Copiar ruta")).clicked() {
                let path = self.portable.instance(&entry.id).join("minecraft");
                ui.ctx().copy_text(path.display().to_string());
            }
            if !nickname_ready {
                let color = if self.nickname.trim().is_empty() {
                    MUTED
                } else {
                    ERROR
                };
                ui.label(pixel_text("3–16 letras, números o _").small().color(color))
                    .on_hover_text("Usá letras sin acentos, números o guiones bajos.");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_play = enabled && nickname_ready;
                let chosen = if self.allow_play {
                    pixel_play_button(ui, label, can_play)
                } else {
                    ui.add_enabled(enabled, button(label).min_size(egui::vec2(82.0, 34.0)))
                };
                if chosen.clicked() {
                    if let Some(action) = action {
                        self.act(ui.ctx(), entry.clone(), action);
                    } else if let Err(error) = self.portable.open_instance(entry) {
                        self.status = Some((format!("{error:#}"), true));
                    }
                }
                if ui
                    .add_enabled(
                        enabled && !entry.installed_only && self.installed.contains_key(&entry.id),
                        button("Reinstalar").min_size(egui::vec2(98.0, 34.0)),
                    )
                    .on_hover_text("Vuelve a descargar los packs en línea y conserva tus mundos.")
                    .on_disabled_hover_text(
                        "Hace falta una instancia instalada, su ZIP disponible y el juego cerrado.",
                    )
                    .clicked()
                {
                    self.act(ui.ctx(), entry.clone(), Action::Reinstall);
                }
            });
        });
    }

    fn feedback(&self, ui: &mut egui::Ui, running: bool) {
        if let Some((message, error)) = &self.status {
            egui::ScrollArea::vertical()
                .max_height(45.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if self.busy {
                            ui.add(egui::Spinner::new().size(13.0).color(ACCENT));
                        }
                        ui.label(pixel_text(message).small().color(if *error {
                            ERROR
                        } else {
                            MUTED
                        }));
                    });
                });
        } else if running {
            ui.label(pixel_text("Minecraft está abierto.").small().color(MUTED));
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
    RichText::new(text).extra_letter_spacing(LETTER_SPACING)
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

fn pixel_play_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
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
                    self.notice = catalog.notice;
                    self.update_installed();
                    if first_load {
                        self.catalogue_tab = self.installed.is_empty();
                    }
                    self.keep_selection_visible();
                }
                Event::Logo(id, image) => self.pending_logos.push((id, image)),
                Event::Progress(status) => self.status = Some((status, false)),
                Event::Finished(result) => {
                    self.busy = false;
                    self.update_installed();
                    self.status = Some(match result {
                        Ok(status) => (status, false),
                        Err(error) => (error, true),
                    });
                }
            }
        }
        if self.busy && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, primary_action};
    use crate::artwork;

    #[test]
    fn install_only_never_chooses_minecraft_launch() {
        assert!(matches!(
            primary_action(false, false, false).1,
            Some(Action::Install)
        ));
        assert!(primary_action(false, true, true).1.is_none());
        assert!(matches!(
            primary_action(true, true, false).1,
            Some(Action::PlayOffline)
        ));
        assert!(matches!(
            primary_action(true, true, true).1,
            Some(Action::PlayPremium)
        ));
    }

    #[test]
    fn pixel_landscape_is_embedded_and_decodable() {
        let scene = artwork::scene(&eframe::egui::Context::default()).unwrap();
        let [width, height] = scene.size();
        assert!(width > height * 2);
    }
}
