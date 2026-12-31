//! Cores e letra iguais às da versão web e da app móvel.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke,
    TextStyle, Theme,
};
use std::sync::Arc;

pub struct Palette {
    pub ground: Color32,
    pub surface: Color32,
    pub ink: Color32,
    pub soft: Color32,
    pub line: Color32,
    pub blue: Color32,
    pub on_blue: Color32,
    pub mango: Color32,
    pub danger: Color32,
}

const LIGHT: Palette = Palette {
    ground: Color32::from_rgb(0xdf, 0xe8, 0xfb),
    surface: Color32::WHITE,
    ink: Color32::from_rgb(0x13, 0x1f, 0x4a),
    soft: Color32::from_rgb(0x48, 0x55, 0x7f),
    line: Color32::from_rgb(0xb9, 0xc8, 0xec),
    blue: Color32::from_rgb(0x1d, 0x3f, 0xc4),
    on_blue: Color32::WHITE,
    mango: Color32::from_rgb(0xff, 0xc2, 0x2e),
    danger: Color32::from_rgb(0xa8, 0x20, 0x3a),
};

const DARK: Palette = Palette {
    ground: Color32::from_rgb(0x0f, 0x18, 0x38),
    surface: Color32::from_rgb(0x1a, 0x26, 0x50),
    ink: Color32::from_rgb(0xe8, 0xee, 0xff),
    soft: Color32::from_rgb(0xa9, 0xb6, 0xde),
    line: Color32::from_rgb(0x34, 0x43, 0x7a),
    blue: Color32::from_rgb(0x8f, 0xa9, 0xff),
    on_blue: Color32::from_rgb(0x0f, 0x18, 0x38),
    mango: Color32::from_rgb(0xb9, 0x7f, 0x00),
    danger: Color32::from_rgb(0xff, 0x9d, 0xad),
};

pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn strong(ui: &egui::Ui, text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .size(size)
        .color(palette(ui).ink)
        .variation("wght", 600.0)
}

pub fn soft(ui: &egui::Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(palette(ui).soft)
}

/// O botão da acção principal.
pub fn primary(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let c = palette(ui);
    let label = RichText::new(text)
        .color(c.on_blue)
        .variation("wght", 600.0);
    egui::Button::new(label).fill(c.blue)
}

pub fn panel(ui: &egui::Ui, horizontal: i8, vertical: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(palette(ui).ground)
        .inner_margin(egui::Margin::symmetric(horizontal, vertical))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let gabarito = FontData::from_static(include_bytes!(
        "../../flutter_app/assets/fonts/Gabarito.ttf"
    ));
    fonts
        .font_data
        .insert("Gabarito".into(), Arc::new(gabarito));
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Gabarito".into());
    ctx.set_fonts(fonts);
    ctx.options_mut(|options| options.fallback_theme = Theme::Light);

    for (theme, c) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |style| {
            for (kind, size) in [
                (TextStyle::Heading, 24.0),
                (TextStyle::Body, 16.0),
                (TextStyle::Button, 16.0),
                (TextStyle::Small, 13.5),
            ] {
                style.text_styles.insert(kind, FontId::proportional(size));
            }
            style.spacing.button_padding = egui::vec2(14.0, 8.0);
            style.spacing.interact_size.y = 36.0;
            style.spacing.item_spacing = egui::vec2(10.0, 8.0);
            let v = &mut style.visuals;
            v.panel_fill = c.ground;
            v.window_fill = c.surface;
            v.extreme_bg_color = c.surface;
            v.override_text_color = Some(c.ink);
            v.hyperlink_color = c.blue;
            v.selection.bg_fill = c.blue.gamma_multiply(0.25);
            v.selection.stroke = Stroke::new(1.5, c.blue);
            v.window_corner_radius = CornerRadius::same(16);
            let w = &mut v.widgets;
            for widget in [
                &mut w.noninteractive,
                &mut w.inactive,
                &mut w.hovered,
                &mut w.active,
                &mut w.open,
            ] {
                widget.corner_radius = CornerRadius::same(8);
                widget.bg_stroke = Stroke::new(1.5, c.line);
            }
            w.inactive.weak_bg_fill = c.surface;
            w.inactive.bg_fill = c.line;
            for widget in [&mut w.hovered, &mut w.active] {
                widget.weak_bg_fill = c.surface;
                widget.bg_stroke = Stroke::new(2.0, c.blue);
            }
        });
    }
}
