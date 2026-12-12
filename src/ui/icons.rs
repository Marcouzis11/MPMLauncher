use super::{ACCENT, BG, BORDER, BORDER_WIDTH, FIELD, MUTED, TEXT, TINT, pixel_text};
use crate::language::Language;
use eframe::egui::{self, Color32, Stroke, emath::GuiRounding};

const RED: Color32 = Color32::from_rgb(229, 79, 67);
const RED_LIGHT: Color32 = Color32::from_rgb(255, 152, 133);
const RED_DARK: Color32 = Color32::from_rgb(149, 40, 40);

pub(super) const REFRESH_SIZE: egui::Vec2 = egui::vec2(34.0, 32.0);

const REFRESH: &[&str] = &[
    "...####....",
    "..##..##...",
    ".##....#..#",
    ".#.....####",
    "........###",
    ".#.......#.",
    "###........",
    "####.....#.",
    "#..#....##.",
    "...##..##..",
    "....####...",
];
const TRASH: &[&str] = &[
    "...hhh...",
    "...h.h...",
    "hhhhhhhhh",
    ".rrrrrrr.",
    ".rdrdrdr.",
    ".rdrdrdr.",
    ".rdrdrdr.",
    ".rrrrrrr.",
    "..ddddd..",
];
const SPANISH: &[&str] = &[
    "rrrrrrrrrrrr",
    "rrrrrrrrrrrr",
    "yyyyyyyyyyyy",
    "yycrcyyyyyyy",
    "yyyryyyyyyyy",
    "yyyyyyyyyyyy",
    "rrrrrrrrrrrr",
    "rrrrrrrrrrrr",
];
const ENGLISH: &[&str] = &[
    "wwnnwrrwnnww",
    "rwwnwrrwnwwr",
    "nwrrwrrwrrwn",
    "wwwwwrrwwwww",
    "rrrrrrrrrrrr",
    "wwwwwrrwwwww",
    "nwrrwrrwrrwn",
    "rwwnwrrwnwwr",
    "wwnnwrrwnnww",
];

const DOWNLOAD: &[&str] = &[
    "....###....",
    "....###....",
    "....###....",
    "....###....",
    "....###....",
    ".#########.",
    "..#######..",
    "...#####...",
    "....###....",
    ".....#.....",
];

pub(super) fn download(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    sprite(painter, center, DOWNLOAD, &[(b'#', color)]);
}

pub(super) fn refresh_symbol(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    sprite(painter, center, REFRESH, &[(b'#', color)]);
}

pub(super) fn carousel_edge(
    ui: &egui::Ui,
    rect: egui::Rect,
    previous: bool,
    label: &str,
) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.id().with(("carousel-edge", previous)),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect.round_to_pixels(painter.pixels_per_point()), 0, BG);
    }
    let chevron: &[&str] = if previous {
        &[
            "....##", "...##.", "..##..", ".##...", "##....", ".##...", "..##..", "...##.",
            "....##",
        ]
    } else {
        &[
            "##....", ".##...", "..##..", "...##.", "....##", "...##.", "..##..", ".##...",
            "##....",
        ]
    };
    let center = rect.center();
    sprite(
        painter,
        center + egui::vec2(1.0, 1.0),
        chevron,
        &[(b'#', BG)],
    );
    let ink = if response.has_focus() { ACCENT } else { TEXT };
    sprite(painter, center, chevron, &[(b'#', ink)]);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(pixel_text(label))
}

pub(super) fn more(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let response = control(ui, label, egui::vec2(32.0, 48.0), enabled);
    let ink = if response.enabled() { TEXT } else { MUTED };
    sprite(
        ui.painter(),
        response.rect.center(),
        &["##.##.##", "##.##.##"],
        &[(b'#', ink)],
    );
    response
}

pub(super) fn refresh(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let response = control(ui, label, REFRESH_SIZE, enabled);
    let ink = if !response.enabled() {
        MUTED
    } else if response.hovered() {
        ACCENT
    } else {
        TEXT
    };
    refresh_symbol(ui.painter(), response.rect.center(), ink);
    response
}

pub(super) fn trash(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let response = control(ui, label, egui::vec2(36.0, 34.0), enabled);
    let fade = if response.enabled() { 1.0 } else { 0.45 };
    sprite(
        ui.painter(),
        response.rect.center(),
        TRASH,
        &[
            (b'h', RED_LIGHT.gamma_multiply(fade)),
            (b'r', RED.gamma_multiply(fade)),
            (b'd', RED_DARK.gamma_multiply(fade)),
        ],
    );
    response
}

pub(super) fn language(ui: &mut egui::Ui, current: Language) -> egui::Response {
    let label = current.text("Cambiar a ingles", "Switch to Spanish");
    let response = control(ui, label, egui::vec2(68.0, 32.0), true);
    let center = response.rect.center();
    let es = center - egui::vec2(15.0, 0.0);
    let en = center + egui::vec2(15.0, 0.0);
    let painter = ui.painter();
    sprite(
        painter,
        es,
        SPANISH,
        &[
            (b'r', Color32::from_rgb(189, 35, 53)),
            (b'y', Color32::from_rgb(248, 199, 53)),
            (b'c', Color32::from_rgb(255, 229, 136)),
        ],
    );
    sprite(
        painter,
        en,
        ENGLISH,
        &[
            (b'n', Color32::from_rgb(47, 64, 131)),
            (b'r', Color32::from_rgb(208, 45, 68)),
            (b'w', Color32::from_rgb(248, 239, 234)),
        ],
    );
    let active = match current {
        Language::Spanish => es,
        Language::English => en,
    };
    let active_rect = egui::Rect::from_center_size(active, egui::vec2(28.0, 24.0))
        .round_to_pixels(painter.pixels_per_point());
    painter.rect_stroke(
        active_rect,
        0,
        Stroke::new(2.0_f32, ACCENT),
        egui::StrokeKind::Inside,
    );
    response
}

fn control(ui: &mut egui::Ui, label: &str, size: egui::Vec2, enabled: bool) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_response(size, egui::Sense::click())
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    let painter = ui.painter();
    let rect = response.rect.round_to_pixels(painter.pixels_per_point());
    let active = response.hovered() || response.has_focus();
    painter.rect_filled(rect, 0, if active { TINT } else { FIELD });
    painter.rect_stroke(
        rect,
        0,
        Stroke::new(BORDER_WIDTH, if active { ACCENT } else { BORDER }),
        egui::StrokeKind::Inside,
    );
    response
        .on_hover_text(pixel_text(label))
        .on_disabled_hover_text(pixel_text(label))
}

fn sprite(painter: &egui::Painter, center: egui::Pos2, rows: &[&str], colors: &[(u8, Color32)]) {
    let scale = painter.pixels_per_point();
    let pixel = 2.0_f32.round_to_pixels(scale);
    let size = egui::vec2(rows[0].len() as f32, rows.len() as f32) * pixel;
    let origin = (center - size / 2.0).round_to_pixels(scale);
    // The rectangle tessellator can reduce one-pixel squares to zero-length lines.
    let mut mesh = egui::Mesh::default();
    for (y, row) in rows.iter().enumerate() {
        for (x, ink) in row.bytes().enumerate() {
            if let Some((_, color)) = colors.iter().find(|(symbol, _)| *symbol == ink) {
                let min = origin + egui::vec2(x as f32, y as f32) * pixel;
                mesh.add_colored_rect(
                    egui::Rect::from_min_size(min, egui::Vec2::splat(pixel)).round_to_pixels(scale),
                    *color,
                );
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_arrows_paint_opaque_pixels_at_default_scale() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            refresh(ui, "Refresh", true);
        });
        let painted_pixels = ctx
            .tessellate(output.shapes, output.pixels_per_point)
            .iter()
            .filter_map(|primitive| match &primitive.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
                egui::epaint::Primitive::Callback(_) => None,
            })
            .flat_map(|mesh| {
                mesh.indices.chunks_exact(3).map(|triangle| {
                    [
                        mesh.vertices[triangle[0] as usize],
                        mesh.vertices[triangle[1] as usize],
                        mesh.vertices[triangle[2] as usize],
                    ]
                })
            })
            .filter(|[a, b, c]| {
                let ab = b.pos - a.pos;
                let ac = c.pos - a.pos;
                a.color == TEXT && b.color == TEXT && c.color == TEXT && ab.x * ac.y != ab.y * ac.x
            })
            .count();
        assert!(
            painted_pixels > 0,
            "the refresh arrows should have visible fill"
        );
    }
}
