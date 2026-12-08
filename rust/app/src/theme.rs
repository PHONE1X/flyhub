//! Look and feel: "bench instrument" (docs/DESIGN.md).
//!
//! Matte warm-black chassis, flat surfaces, 1 px hairlines instead of shadows,
//! one acid-lime accent used for live/primary only, numbers in a mono face.

use eframe::egui::{self, Color32, CornerRadius, Stroke};

pub const INK0: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0B);
pub const INK1: Color32 = Color32::from_rgb(0x11, 0x11, 0x10);
pub const INK2: Color32 = Color32::from_rgb(0x17, 0x17, 0x15);
pub const INK3: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1B);
pub const INK4: Color32 = Color32::from_rgb(0x26, 0x26, 0x22);
pub const RULE1: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x29);
pub const RULE2: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x33);
pub const TXT1: Color32 = Color32::from_rgb(0xF3, 0xF1, 0xE9);
pub const TXT2: Color32 = Color32::from_rgb(0xB4, 0xB1, 0xA5);
pub const TXT3: Color32 = Color32::from_rgb(0x8C, 0x89, 0x7C);
pub const LIME: Color32 = Color32::from_rgb(0xC8, 0xF0, 0x4A);
pub const LIME_DIM: Color32 = Color32::from_rgb(0x93, 0xAF, 0x3B);
pub const ON_LIME: Color32 = Color32::from_rgb(0x12, 0x12, 0x11);
pub const AMBER: Color32 = Color32::from_rgb(0xE9, 0xB4, 0x5C);
pub const CLAY: Color32 = Color32::from_rgb(0xEF, 0x6E, 0x5F);

fn first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

/// Cyrillic-capable faces. egui's bundled fonts have no Russian glyphs.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let sans = first_existing(&[
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/NotoSans-Regular.ttf",
        "/usr/share/fonts/inter/InterVariable.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "C:/Windows/Fonts/segoeui.ttf",
    ]);
    let mono = first_existing(&[
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf",
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "C:/Windows/Fonts/consola.ttf",
    ]);
    if let Some(b) = sans {
        fonts.font_data.insert("sans".into(), egui::FontData::from_owned(b).into());
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "sans".into());
    }
    if let Some(b) = mono {
        fonts.font_data.insert("mono".into(), egui::FontData::from_owned(b).into());
        fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, "mono".into());
        // Fallback for Cyrillic inside mono text.
        if fonts.font_data.contains_key("sans") {
            fonts.families.entry(egui::FontFamily::Monospace).or_default().push("sans".into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let v = &mut style.visuals;
    v.dark_mode = true;
    v.override_text_color = Some(TXT1);
    v.panel_fill = INK1;
    v.window_fill = INK2;
    v.extreme_bg_color = INK0;
    v.faint_bg_color = INK2;
    v.window_stroke = Stroke::new(1.0, RULE2);
    v.selection.bg_fill = INK4;
    v.selection.stroke = Stroke::new(1.0, LIME);
    v.hyperlink_color = LIME;
    let r = CornerRadius::same(4);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_fill = INK2;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, RULE1);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TXT2);
    v.widgets.inactive.bg_fill = INK3;
    v.widgets.inactive.weak_bg_fill = INK3;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, RULE2);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TXT1);
    v.widgets.hovered.bg_fill = INK4;
    v.widgets.hovered.weak_bg_fill = INK4;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, TXT3);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TXT1);
    v.widgets.active.bg_fill = INK4;
    v.widgets.active.weak_bg_fill = INK4;
    v.widgets.active.bg_stroke = Stroke::new(1.0, LIME);
    v.widgets.active.fg_stroke = Stroke::new(1.5, LIME);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(4);
    v.slider_trailing_fill = true;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.slider_width = 260.0;
    style.spacing.interact_size.y = 26.0;
    style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
    style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
    style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
    style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
    ctx.set_style(style);
}

/// Silk-screened group label: small, spaced, upper case, mono.
pub fn label_caps(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).monospace().size(10.5).color(TXT3));
}

/// A flat panel with a hairline edge and a caps title.
pub fn card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(INK2)
        .stroke(Stroke::new(1.0, RULE1))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            label_caps(ui, title);
            ui.add_space(6.0);
            body(ui);
        });
    ui.add_space(10.0);
}

pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(12.5).color(TXT2)).wrap());
}

pub fn head(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.label(egui::RichText::new(title).size(24.0).strong());
    ui.label(egui::RichText::new(sub).size(13.0).color(TXT3));
    ui.add_space(14.0);
}

/// A reading: caps label above a mono value.
pub fn stat(ui: &mut egui::Ui, label: &str, value: &str, colour: Color32) {
    egui::Frame::new()
        .fill(INK0)
        .stroke(Stroke::new(1.0, RULE1))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(130.0);
            label_caps(ui, label);
            ui.label(egui::RichText::new(value).monospace().size(17.0).color(colour));
        });
}

/// Label + hint on the left, control on the right.
pub fn row(ui: &mut egui::Ui, label: &str, hint_text: Option<&str>, control: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 300.0).max(200.0);
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.label(egui::RichText::new(label).size(14.0));
            if let Some(h) = hint_text {
                ui.add(egui::Label::new(egui::RichText::new(h).size(12.0).color(TXT3)).wrap());
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    ui.add_space(2.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, RULE1));
    ui.add_space(2.0);
}

/// Slider row: label left, slider with value right.
pub fn slider_row<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    hint_text: Option<&str>,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
) -> bool {
    let mut changed = false;
    row(ui, label, hint_text, |ui| {
        changed = ui.add(egui::Slider::new(value, range)).changed();
    });
    changed
}

/// The one primary (lime) button on a view.
pub fn primary(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    let b = egui::Button::new(egui::RichText::new(text).color(if enabled { ON_LIME } else { TXT3 }).strong())
        .fill(if enabled { LIME } else { INK3 })
        .stroke(Stroke::NONE);
    ui.add_enabled(enabled, b).clicked()
}

pub fn button(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(text)).clicked()
}

/// A switch, because a checkbox reads like a form.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), if *on { LIME_DIM } else { INK3 });
    p.rect_stroke(rect, CornerRadius::same(11), Stroke::new(1.0, if *on { LIME } else { RULE2 }), egui::StrokeKind::Inside);
    let x = if *on { rect.right() - 11.0 } else { rect.left() + 11.0 };
    p.circle_filled(egui::pos2(x, rect.center().y), 7.5, if *on { ON_LIME } else { TXT3 });
    resp.clicked()
}

/// A reason banner shown above a control that cannot work right now.
pub fn gate(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(INK0)
        .stroke(Stroke::new(1.0, AMBER))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).size(13.0).color(AMBER));
        });
    ui.add_space(8.0);
}

/// Horizontal level meter 0..255.
pub fn meter(ui: &mut egui::Ui, label: &str, value: u8) {
    ui.horizontal(|ui| {
        ui.add_sized([150.0, 18.0], egui::Label::new(egui::RichText::new(label).size(12.5).color(TXT2)));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 60.0, 12.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(2), INK0);
        p.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, RULE1), egui::StrokeKind::Inside);
        let mut fill = rect;
        fill.set_width(rect.width() * value as f32 / 255.0);
        p.rect_filled(fill, CornerRadius::same(2), if value > 0 { LIME } else { INK0 });
        // ticks at quarters
        for i in 1..4 {
            let x = rect.left() + rect.width() * i as f32 / 4.0;
            p.vline(x, rect.y_range(), Stroke::new(1.0, RULE2));
        }
        ui.label(egui::RichText::new(format!("{value:>3}")).monospace().size(12.5));
    });
}

/// Battery as five cells, the way the pad itself counts.
pub fn battery(ui: &mut egui::Ui, level: u8, charging: bool) {
    let cells = if charging { 5 } else { level.min(5) };
    let colour = if charging { LIME } else if cells <= 1 { CLAY } else if cells == 2 { AMBER } else { TXT1 };
    for i in 0..5 {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 13.0), egui::Sense::hover());
        let p = ui.painter();
        if i < cells {
            p.rect_filled(rect, CornerRadius::same(1), colour);
        } else {
            p.rect_stroke(rect, CornerRadius::same(1), Stroke::new(1.0, RULE2), egui::StrokeKind::Inside);
        }
    }
}
