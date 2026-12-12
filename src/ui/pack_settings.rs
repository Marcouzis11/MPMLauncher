use super::{
    ACCENT, AMBER, BG, BORDER, BORDER_WIDTH, ERROR, MUTED, PANEL, TEXT, button, pixel_text,
    show_message,
};
use crate::{
    catalog::Entry,
    language::{Language, Message},
    pack::ModInventory,
    runtime::Portable,
    settings::{PackSettings, SystemMemory},
};
use eframe::egui::{self, Color32, Stroke, emath::GuiRounding};

pub(super) struct SettingsPanel {
    pub entry: Entry,
    draft: PackSettings,
    memory: SystemMemory,
    error: Option<Message>,
}

impl SettingsPanel {
    pub fn new(portable: &Portable, entry: Entry) -> Self {
        let memory = SystemMemory::detect();
        let (draft, error) = match PackSettings::load(&portable.data, &entry, memory) {
            Ok(settings) => (settings, None),
            Err(error) => (
                PackSettings::defaults(&entry, memory),
                Some(
                    Message::new(
                        "No se pudieron leer los ajustes guardados.",
                        "Could not load saved settings.",
                    )
                    .with_detail(format!("{error:#}")),
                ),
            ),
        };
        Self {
            entry,
            draft,
            memory,
            error,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        portable: &Portable,
        language: Language,
        inventory: Option<&Result<ModInventory, String>>,
    ) -> bool {
        let modal = egui::Modal::new(egui::Id::new("pack-settings"))
            .backdrop_color(Color32::from_black_alpha(166))
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(BORDER_WIDTH, BORDER))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(397.0);
                ui.heading(pixel_text(self.entry.name.as_str()));
                ui.separator();
                let height = (ctx.content_rect().height() - 142.0).clamp(180.0, 390.0);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        self.memory(ui, language);
                        ui.separator();
                        self.window(ui, language);
                        ui.separator();
                        show_inventory(ui, language, inventory);
                        if ui
                            .add(button(
                                language.text("Abrir carpeta de mods", "Open mods folder"),
                            ))
                            .clicked()
                            && let Err(error) = portable.open_mods(&self.entry)
                        {
                            self.error = Some(
                                Message::new(
                                    "No se pudo abrir la carpeta de mods.",
                                    "Could not open the mods folder.",
                                )
                                .with_detail(format!("{error:#}")),
                            );
                        }
                    });
                if let Some(error) = &self.error {
                    show_message(ui, language, error, ERROR);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(button(language.text("Restaurar valores", "Reset defaults")))
                        .clicked()
                    {
                        self.draft = PackSettings::defaults(&self.entry, self.memory);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save = ui.add(button(language.text("Guardar", "Save"))).clicked();
                        let cancel = ui
                            .add(button(language.text("Cancelar", "Cancel")))
                            .clicked();
                        (save, cancel)
                    })
                    .inner
                })
                .inner
            });
        let (save, cancel) = modal.inner;
        if save {
            match self.draft.save(&portable.data, &self.entry, self.memory) {
                Ok(()) => return true,
                Err(error) => {
                    self.error = Some(
                        Message::new(
                            "No se pudieron guardar los ajustes.",
                            "Could not save the settings.",
                        )
                        .with_detail(format!("{error:#}")),
                    )
                }
            }
        }
        cancel || modal.should_close()
    }

    fn memory(&mut self, ui: &mut egui::Ui, language: Language) {
        ui.heading(pixel_text("RAM").size(20.0));
        let limit = self.memory.limit_mib();
        let minimum = self.memory.minimum_mib();
        let detected = match (self.memory.installed_mib, self.memory.usable_mib) {
            (Some(installed), Some(usable)) if installed != usable => language
                .text(
                    &format!("{installed} MiB instalados | {usable} MiB utilizables"),
                    &format!("{installed} MiB installed | {usable} MiB usable"),
                )
                .to_owned(),
            (Some(_), _) | (_, Some(_)) => language
                .text(
                    &format!("{limit} MiB de RAM en el equipo"),
                    &format!("{limit} MiB of system RAM"),
                )
                .to_owned(),
            (None, None) => language
                .text(
                    "RAM del equipo sin detectar",
                    "System RAM could not be detected",
                )
                .to_owned(),
        };
        ui.label(pixel_text(detected).small().color(MUTED));
        if self.entry.id == "create-plus" {
            let ram = PackSettings::defaults(&self.entry, self.memory).max_ram_mib;
            ui.label(
                pixel_text(language.text(
                    &format!("{ram} MiB recomendados para este equipo"),
                    &format!("{ram} MiB recommended for this computer"),
                ))
                .small()
                .color(MUTED),
            );
        } else if let Some(ram) = self.entry.recommended_ram() {
            ui.label(
                pixel_text(format!(
                    "{} {ram} MiB",
                    language.text("El autor recomienda", "The author recommends"),
                ))
                .small()
                .color(MUTED),
            );
        }
        ram_range(ui, &mut self.draft, minimum, limit);
        ui.horizontal_wrapped(|ui| {
            let initial = ui.label(pixel_text(language.text("Inicial", "Initial")));
            ui.add(
                egui::DragValue::new(&mut self.draft.initial_ram_mib)
                    .range(minimum..=self.draft.max_ram_mib)
                    .speed(64)
                    .suffix(" MiB"),
            )
            .labelled_by(initial.id);
            let maximum = ui.label(pixel_text(language.text("Maxima", "Maximum")));
            ui.add(
                egui::DragValue::new(&mut self.draft.max_ram_mib)
                    .range(self.draft.initial_ram_mib..=limit)
                    .speed(64)
                    .suffix(" MiB"),
            )
            .labelled_by(maximum.id);
        });
        if self.memory.needs_warning(self.draft.max_ram_mib) {
            ui.label(
                pixel_text(language.text(
                    "Dejas 1 GiB o menos para el sistema. Minecraft o el equipo pueden trabarse.",
                    "This leaves 1 GiB or less for the system. Minecraft or the computer may freeze.",
                ))
                .color(AMBER),
            );
        }
    }

    fn window(&mut self, ui: &mut egui::Ui, language: Language) {
        ui.checkbox(
            &mut self.draft.custom_window,
            pixel_text(language.text("Tamano de ventana personalizado", "Custom window size")),
        );
        ui.add_enabled_ui(self.draft.custom_window, |ui| {
            ui.horizontal_wrapped(|ui| {
                let width = ui.label(pixel_text(language.text("Ancho", "Width")));
                ui.add(
                    egui::DragValue::new(&mut self.draft.width)
                        .range(320..=7680)
                        .suffix(" px"),
                )
                .labelled_by(width.id);
                let height = ui.label(pixel_text(language.text("Alto", "Height")));
                ui.add(
                    egui::DragValue::new(&mut self.draft.height)
                        .range(240..=4320)
                        .suffix(" px"),
                )
                .labelled_by(height.id);
            });
        });
    }
}

#[derive(Clone, Copy)]
enum RamHandle {
    Initial,
    Maximum,
}

fn ram_range(ui: &mut egui::Ui, draft: &mut PackSettings, minimum: u32, limit: u32) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 30.0),
        egui::Sense::click_and_drag(),
    );
    let track = rect.shrink2(egui::vec2(8.0, 10.0));
    let span = (limit - minimum).max(1) as f32;
    // Give small heaps more room while keeping the entire RAM range draggable.
    let to_x = |ram: u32| track.left() + track.width() * ((ram - minimum) as f32 / span).sqrt();
    let dragging = response.is_pointer_button_down_on();
    if (dragging || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let initial_x = to_x(draft.initial_ram_mib);
        let maximum_x = to_x(draft.max_ram_mib);
        let handle = ui.ctx().data_mut(|data| {
            let handle = data.get_temp::<RamHandle>(response.id).unwrap_or_else(|| {
                if pointer.x <= (initial_x + maximum_x) / 2.0 {
                    RamHandle::Initial
                } else {
                    RamHandle::Maximum
                }
            });
            if dragging {
                data.insert_temp(response.id, handle);
            }
            handle
        });
        let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let amount = if fraction == 1.0 {
            limit
        } else {
            let offset = ((fraction * fraction * span / 128.0).round() * 128.0) as u32;
            minimum.saturating_add(offset).min(limit)
        };
        match handle {
            RamHandle::Initial => draft.initial_ram_mib = amount.clamp(minimum, draft.max_ram_mib),
            RamHandle::Maximum => draft.max_ram_mib = amount.clamp(draft.initial_ram_mib, limit),
        }
    }
    if !dragging {
        ui.ctx()
            .data_mut(|data| data.remove::<RamHandle>(response.id));
    }
    if dragging || response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }

    let painter = ui.painter();
    let scale = painter.pixels_per_point();
    let track = track.round_to_pixels(scale);
    let start = to_x(draft.initial_ram_mib).round_to_pixels(scale);
    let end = to_x(draft.max_ram_mib).round_to_pixels(scale);
    painter.rect_filled(track, 0, BG);
    painter.rect_stroke(
        track,
        0,
        Stroke::new(BORDER_WIDTH, BORDER),
        egui::StrokeKind::Inside,
    );
    let selection = egui::Rect::from_min_max(
        egui::pos2(start, track.top() + 2.0),
        egui::pos2(end, track.bottom() - 2.0),
    );
    painter.rect_filled(selection, 0, ACCENT);
    let gap = if end - start < 10.0 { 3.0 } else { 0.0 };
    for (position, color) in [(start - gap, TEXT), (end + gap, ACCENT)] {
        let handle = egui::Rect::from_center_size(
            egui::pos2(position, track.center().y),
            egui::vec2(10.0, 22.0),
        )
        .round_to_pixels(scale);
        painter.rect_filled(handle, 0, color);
        painter.rect_stroke(
            handle,
            0,
            Stroke::new(BORDER_WIDTH, BG),
            egui::StrokeKind::Inside,
        );
    }
}

fn show_inventory(
    ui: &mut egui::Ui,
    language: Language,
    inventory: Option<&Result<ModInventory, String>>,
) {
    ui.heading(pixel_text("Mods").size(20.0));
    match inventory {
        Some(Ok(inventory)) => {
            let total = inventory.total;
            ui.label(pixel_text(language.text(
                &format!("{total} archivos de mods en la instancia."),
                &format!("{total} mod files in the instance."),
            )));
            if let Some(original) = inventory.original {
                ui.label(
                    pixel_text(language.text(
                        &format!("{original} incluidos en el modpack original."),
                        &format!("{original} included in the original modpack."),
                    ))
                    .color(MUTED),
                );
            } else {
                ui.label(pixel_text(language.text(
                    "No hay una lista original para comparar. Reinstala el modpack para generarla.",
                    "No original list to compare. Reinstall the modpack to generate one.",
                )).color(MUTED));
            }
            for (label, files) in [
                (
                    language.text("Mods faltantes", "Missing mods"),
                    &inventory.missing,
                ),
                (
                    language.text("Mods con archivos distintos", "Mods with different files"),
                    &inventory.changed,
                ),
            ] {
                if !files.is_empty() {
                    ui.label(pixel_text(label).color(AMBER));
                    for file in files {
                        ui.label(pixel_text(file).small());
                    }
                }
            }
            if !inventory.external.is_empty() {
                ui.label(pixel_text(language.text(
                    "Mods externos detectados. Los fallos que provoquen quedan fuera del soporte del modpack.",
                    "External mods detected. Issues caused by them are outside modpack support.",
                )).color(AMBER));
                for file in &inventory.external {
                    ui.label(pixel_text(file).small());
                }
            }
        }
        Some(Err(error)) => {
            ui.label(
                pixel_text(
                    language.text("No se pudieron leer los mods.", "Could not read the mods."),
                )
                .color(ERROR),
            )
            .on_hover_text(pixel_text(error));
        }
        None => {
            ui.label(
                pixel_text(language.text("Revisando mods...", "Checking mods...")).color(MUTED),
            );
        }
    }
}
