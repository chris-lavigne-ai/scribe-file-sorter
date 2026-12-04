#![allow(dead_code)]
//! The look: Scribe colours, Segoe UI, white cards on a light background.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, RichText, Stroke, Ui};
use std::sync::Arc;

pub const NAVY: Color32 = Color32::from_rgb(0x42, 0x6A, 0x8D);
pub const NAVY_SOFT: Color32 = Color32::from_rgb(0xE5, 0xEE, 0xF5);
pub const ORANGE_SOFT: Color32 = Color32::from_rgb(0xFB, 0xEE, 0xE3);
pub const ORANGE_TEXT: Color32 = Color32::from_rgb(0xA8, 0x5A, 0x1F);
pub const INK: Color32 = Color32::from_rgb(0x1F, 0x2A, 0x36);
pub const MUTED: Color32 = Color32::from_rgb(0x6B, 0x77, 0x85);
pub const LINE: Color32 = Color32::from_rgb(0xE2, 0xE6, 0xEB);
pub const PAGE: Color32 = Color32::from_rgb(0xF4, 0xF6, 0xF8);
pub const GREEN: Color32 = Color32::from_rgb(0x2E, 0x7D, 0x4F);
pub const GREEN_SOFT: Color32 = Color32::from_rgb(0xE3, 0xF3, 0xE8);
pub const AMBER: Color32 = Color32::from_rgb(0x9A, 0x5B, 0x00);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(0xFD, 0xF3, 0xDF);
pub const RED: Color32 = Color32::from_rgb(0xB4, 0x2A, 0x2A);
pub const RED_SOFT: Color32 = Color32::from_rgb(0xFB, 0xE7, 0xE6);
pub const GREY_SOFT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF1);

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Segoe UI if Windows has it; egui's own font otherwise.
fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    let regular = std::fs::read(dir.join("segoeui.ttf")).ok();
    let heavy = std::fs::read(dir.join("segoeuib.ttf")).ok();
    if let Some(r) = regular {
        f.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(r)));
        f.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let mut b = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(h) = heavy {
        f.font_data.insert("segoe-bold".into(), Arc::new(FontData::from_owned(h)));
        b.insert(0, "segoe-bold".into());
    }
    f.families.insert(bold(), b);
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context) {
    fonts(ctx);
    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        use egui::{FontId, TextStyle};
        s.text_styles = [
            (TextStyle::Heading, FontId::new(22.0, bold())),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        let v = &mut s.visuals;
        v.panel_fill = PAGE;
        v.window_fill = Color32::WHITE;
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(0xF8, 0xF9, 0xFA);
        v.window_corner_radius = CornerRadius::same(12);
        v.window_stroke = Stroke::new(1.0_f32, LINE);
        v.selection.bg_fill = NAVY_SOFT;
        v.selection.stroke = Stroke::new(1.0_f32, NAVY);
        v.hyperlink_color = NAVY;
        let w = &mut v.widgets;
        for st in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            // Small, so tick boxes stay square; buttons get their own below.
            st.corner_radius = CornerRadius::same(4);
            st.fg_stroke = Stroke::new(1.0_f32, INK);
        }
        w.noninteractive.fg_stroke = Stroke::new(1.0_f32, INK);
        w.inactive.weak_bg_fill = GREY_SOFT;
        w.inactive.bg_fill = Color32::WHITE;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
        w.hovered.weak_bg_fill = Color32::from_rgb(0xE1, 0xE6, 0xEC);
        w.hovered.bg_stroke = Stroke::new(1.0_f32, NAVY);
        w.active.weak_bg_fill = NAVY_SOFT;
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    });
}

/// A white card.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .shadow(egui::Shadow { offset: [0, 1], blur: 4, spread: 0, color: Color32::from_black_alpha(10) })
}

/// A small rounded label.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::new().fill(bg).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(9, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).color(fg).size(12.5).family(bold()));
    });
}

/// The one button a card or screen wants pressed.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE).family(bold())).fill(NAVY).stroke(Stroke::NONE).corner_radius(8)
}

pub fn danger(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(RED)).fill(Color32::WHITE).stroke(Stroke::new(1.0_f32, RED)).corner_radius(8)
}

/// A coloured strip with a message, for things the person should know.
pub fn banner(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::new().fill(bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(fg));
    });
}

/// The Scribe wordmark, drawn from the SVG so it stays sharp at any screen scale.
pub fn logo() -> egui::Image<'static> {
    egui::Image::new(egui::include_image!("../assets/logo.svg"))
}

/// The window and taskbar icon.
pub fn icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/scribe-logo-square.png")).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}