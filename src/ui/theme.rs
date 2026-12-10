//! "Tactical 2000s Classic" theme: neutral system grays, crisp bevels, zero animation.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Vec2};

/// Window and panel base.
pub const WINDOW_BG: Color32 = Color32::from_rgb(0xD4, 0xD0, 0xC8);
/// Data table / input background.
pub const FIELD_BG: Color32 = Color32::WHITE;
/// Top-left highlight of a raised bevel.
pub const HIGHLIGHT: Color32 = Color32::WHITE;
/// Inner light face.
pub const LIGHT: Color32 = Color32::from_rgb(0xF0, 0xF0, 0xF0);
/// Bottom-right shadow of a raised bevel.
pub const SHADOW: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
/// Outer dark shadow.
pub const DARK_SHADOW: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
/// Classic selection navy.
pub const NAVY: Color32 = Color32::from_rgb(0x0A, 0x24, 0x6A);
/// Primary text.
pub const TEXT: Color32 = Color32::BLACK;
/// Disabled text.
pub const DISABLED_TEXT: Color32 = SHADOW;
/// Alert strip background.
pub const ALERT_BG: Color32 = Color32::from_rgb(0x8B, 0x00, 0x00);
/// Alert strip text.
pub const ALERT_TEXT: Color32 = Color32::WHITE;
/// Positive status.
pub const OK_GREEN: Color32 = Color32::from_rgb(0x00, 0x60, 0x00);
/// Warning status.
pub const WARN_AMBER: Color32 = Color32::from_rgb(0x8A, 0x5A, 0x00);
/// Alternating table row tint.
pub const ROW_TINT: Color32 = Color32::from_rgb(0xF4, 0xF1, 0xEA);

/// Install the theme on a context. Zero animations, dense spacing, classic chrome.
pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.animation_time = 0.0;
    style.spacing.item_spacing = Vec2::new(4.0, 3.0);
    style.spacing.button_padding = Vec2::new(6.0, 2.0);
    style.spacing.interact_size = Vec2::new(24.0, 18.0);
    style.spacing.slider_width = 120.0;
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(16.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        ),
    ]
    .into();

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = WINDOW_BG;
    visuals.window_fill = WINDOW_BG;
    visuals.extreme_bg_color = FIELD_BG;
    visuals.faint_bg_color = ROW_TINT;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = NAVY;
    visuals.selection.stroke = Stroke::new(1.0, HIGHLIGHT);
    visuals.window_stroke = Stroke::new(1.0, DARK_SHADOW);
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;

    let radius = CornerRadius::same(2);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = radius;
        widget.fg_stroke = Stroke::new(1.0, TEXT);
    }

    visuals.widgets.noninteractive.bg_fill = WINDOW_BG;
    visuals.widgets.noninteractive.weak_bg_fill = WINDOW_BG;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, SHADOW);

    visuals.widgets.inactive.bg_fill = WINDOW_BG;
    visuals.widgets.inactive.weak_bg_fill = WINDOW_BG;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, SHADOW);

    visuals.widgets.hovered.bg_fill = LIGHT;
    visuals.widgets.hovered.weak_bg_fill = LIGHT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, DARK_SHADOW);

    visuals.widgets.active.bg_fill = SHADOW;
    visuals.widgets.active.weak_bg_fill = SHADOW;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, DARK_SHADOW);

    visuals.widgets.open.bg_fill = WINDOW_BG;
    visuals.widgets.open.weak_bg_fill = WINDOW_BG;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, SHADOW);

    style.visuals = visuals;
    ctx.set_global_style(style);
}
