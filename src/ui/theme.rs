//! Classic Windows 98/2000 theme: palette, custom bevel painters, typography.
//!
//! egui's built-in visuals cannot express authentic Win98 3D chrome, so all
//! bevels are painted by hand with [`egui::Painter`] primitives using the exact
//! system palette. Corners are strictly square (`0.0px` radius everywhere).

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rangef, Rect, Stroke, TextStyle, Vec2,
};

/// Base surface: classic silver-gray `#C0C0C0`.
pub const FACE: Color32 = Color32::from_rgb(0xC0, 0xC0, 0xC0);
/// Outer bevel highlight `#FFFFFF`.
pub const HIGHLIGHT: Color32 = Color32::WHITE;
/// Inner bevel highlight `#DFDFDF`.
pub const FACE_LIGHT: Color32 = Color32::from_rgb(0xDF, 0xDF, 0xDF);
/// Inner bevel shadow `#808080`.
pub const SHADOW: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
/// Outer bevel shadow `#404040`.
pub const DARK_SHADOW: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
/// Pure black text / deepest border.
pub const BLACK: Color32 = Color32::BLACK;
/// Data wells and inputs.
pub const FIELD_BG: Color32 = Color32::WHITE;
/// Subtle alternating table rows.
pub const ROW_ALT: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF5);
/// Classic selection navy `#000080`.
pub const NAVY: Color32 = Color32::from_rgb(0x00, 0x00, 0x80);
/// Titlebar gradient end `#1084D0`.
pub const NAVY_LIGHT: Color32 = Color32::from_rgb(0x10, 0x84, 0xD0);
/// Muted secondary text `#555555`.
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
/// Bright green LED.
pub const LED_GREEN: Color32 = Color32::from_rgb(0x00, 0xD0, 0x00);
/// Amber LED (syncing / warning).
pub const LED_AMBER: Color32 = Color32::from_rgb(0xFF, 0xAA, 0x00);
/// Red LED (error / firing).
pub const LED_RED: Color32 = Color32::from_rgb(0xDD, 0x00, 0x00);
/// Gray LED (off).
pub const LED_OFF: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
/// Dark green used for positive text on the silver face.
pub const OK_GREEN: Color32 = Color32::from_rgb(0x00, 0x60, 0x00);
/// Alert strip background `#FFFFCC`.
pub const ALERT_BG: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xCC);
/// Hot alert strip background `#FFDDDD`.
pub const ALERT_BG_HOT: Color32 = Color32::from_rgb(0xFF, 0xDD, 0xDD);
/// Etched groove dark line.
pub const ETCH_DARK: Color32 = SHADOW;
/// Etched groove light line.
pub const ETCH_LIGHT: Color32 = HIGHLIGHT;

/// Name of the optional bold font family (Tahoma Bold on Windows).
pub const BOLD_FAMILY: &str = "bold";

/// Proportional UI font.
pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Bold UI font (real Tahoma Bold when the system font is available).
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD_FAMILY.into()))
}

/// Tabular / monospace font for ticking digits.
pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Load Tahoma / Tahoma Bold / Consolas from the Windows font directory when
/// present. Falls back silently to the embedded fonts on Linux or missing files.
pub fn install_fonts(ctx: &egui::Context) {
    const CANDIDATES: [(&str, &str); 3] = [
        ("C:/Windows/Fonts/tahoma.ttf", "tahoma"),
        ("C:/Windows/Fonts/tahomabd.ttf", "tahoma-bold"),
        ("C:/Windows/Fonts/consola.ttf", "consola"),
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded = 0_usize;
    for (path, name) in CANDIDATES {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            loaded += 1;
        }
    }
    if fonts.font_data.contains_key("tahoma") {
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "tahoma".to_owned());
    }
    if fonts.font_data.contains_key("consola") {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consola".to_owned());
    }
    let bold_family = FontFamily::Name(BOLD_FAMILY.into());
    let bold_chain = if fonts.font_data.contains_key("tahoma-bold") {
        vec!["tahoma-bold".to_owned()]
    } else {
        Vec::new()
    };
    let proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut chain = bold_chain;
    chain.extend(proportional);
    fonts.families.insert(bold_family, chain);
    ctx.set_fonts(fonts);
    if loaded == 0 {
        tracing::debug!("Windows system fonts not found; using embedded egui fonts");
    }
}

/// Install fonts, classic visuals, dense spacing and zero animations.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    apply_style(ctx);
}

/// Install the classic style without touching fonts (headless tests use this
/// together with [`test_fonts`] so results are platform independent).
pub fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.animation_time = 0.0;
    style.spacing.item_spacing = Vec2::new(4.0, 3.0);
    style.spacing.button_padding = Vec2::new(8.0, 3.0);
    style.spacing.interact_size = Vec2::new(22.0, 18.0);
    style.spacing.slider_width = 120.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.bar_width = 14.0;
    style.spacing.scroll.bar_inner_margin = 0.0;
    style.spacing.scroll.floating_width = 14.0;
    // Without this the scrollbar handle is painted with the (black) fg_stroke,
    // producing a solid black bar down the right side of every table.
    style.spacing.scroll.foreground_color = false;
    style.text_styles = [
        (TextStyle::Heading, bold_font(12.0)),
        (TextStyle::Body, ui_font(12.0)),
        (TextStyle::Monospace, mono_font(12.0)),
        (TextStyle::Button, ui_font(12.0)),
        (TextStyle::Small, ui_font(11.0)),
    ]
    .into();

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = FACE;
    visuals.window_fill = FACE;
    visuals.extreme_bg_color = FIELD_BG;
    visuals.faint_bg_color = ROW_ALT;
    visuals.override_text_color = Some(BLACK);
    visuals.selection.bg_fill = NAVY;
    visuals.selection.stroke = Stroke::new(1.0, HIGHLIGHT);
    visuals.window_stroke = Stroke::new(1.0, DARK_SHADOW);
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::ZERO;
        widget.fg_stroke = Stroke::new(1.0, BLACK);
    }
    visuals.widgets.noninteractive.bg_fill = FACE;
    visuals.widgets.noninteractive.weak_bg_fill = FACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, SHADOW);
    visuals.widgets.inactive.bg_fill = FACE;
    visuals.widgets.inactive.weak_bg_fill = FACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, SHADOW);
    visuals.widgets.hovered.bg_fill = FACE;
    visuals.widgets.hovered.weak_bg_fill = FACE;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, DARK_SHADOW);
    visuals.widgets.active.bg_fill = FACE_LIGHT;
    visuals.widgets.active.weak_bg_fill = FACE_LIGHT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, DARK_SHADOW);
    visuals.widgets.open.bg_fill = FACE;
    visuals.widgets.open.weak_bg_fill = FACE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, SHADOW);

    style.visuals = visuals;
    ctx.set_global_style(style);
}

/// Paint a raised 3D bevel, filling the face color first.
///
/// Unpressed: outer top/left `#FFFFFF`, inner top/left `#DFDFDF`, inner
/// bottom/right `#808080`, outer bottom/right `#000000`. Pressed inverts it.
pub fn paint_raised_bevel(painter: &Painter, rect: Rect, pressed: bool) {
    painter.rect_filled(rect, CornerRadius::ZERO, FACE);
    let (tl_outer, br_outer, tl_inner, br_inner) = if pressed {
        (BLACK, HIGHLIGHT, SHADOW, FACE_LIGHT)
    } else {
        (HIGHLIGHT, BLACK, FACE_LIGHT, SHADOW)
    };
    let x = rect.x_range();
    let y = rect.y_range();
    painter.hline(x, rect.top(), Stroke::new(1.0, tl_outer));
    painter.vline(rect.left(), y, Stroke::new(1.0, tl_outer));
    painter.hline(x, rect.bottom() - 1.0, Stroke::new(1.0, br_outer));
    painter.vline(rect.right() - 1.0, y, Stroke::new(1.0, br_outer));
    let inner = rect.shrink(1.0);
    painter.hline(inner.x_range(), inner.top(), Stroke::new(1.0, tl_inner));
    painter.vline(inner.left(), inner.y_range(), Stroke::new(1.0, tl_inner));
    painter.hline(
        inner.x_range(),
        inner.bottom() - 1.0,
        Stroke::new(1.0, br_inner),
    );
    painter.vline(
        inner.right() - 1.0,
        inner.y_range(),
        Stroke::new(1.0, br_inner),
    );
}

/// Raised bevel with an open bottom edge, for the selected tab that merges
/// into the body panel below it. The side borders stop at `bottom - 2px`.
pub fn paint_raised_bevel_open_bottom(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::ZERO, FACE);
    let x = rect.x_range();
    let sides = Rangef::new(rect.top(), rect.bottom() - 2.0);
    painter.hline(x, rect.top(), Stroke::new(1.0, HIGHLIGHT));
    painter.vline(rect.left(), sides, Stroke::new(1.0, HIGHLIGHT));
    painter.vline(rect.right() - 1.0, sides, Stroke::new(1.0, BLACK));
    let inner = rect.shrink(1.0);
    painter.hline(inner.x_range(), inner.top(), Stroke::new(1.0, FACE_LIGHT));
    painter.vline(
        inner.left(),
        Rangef::new(inner.top(), sides.max),
        Stroke::new(1.0, FACE_LIGHT),
    );
    painter.vline(
        inner.right() - 1.0,
        Rangef::new(inner.top(), sides.max),
        Stroke::new(1.0, SHADOW),
    );
}

/// Paint a sunken well (inputs, tables, progress bars, status panes).
///
/// Outer top/left `#808080`, inner top/left `#404040`, inner bottom/right
/// `#DFDFDF`, outer bottom/right `#FFFFFF`.
pub fn paint_sunken_well(painter: &Painter, rect: Rect, fill: Color32) {
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    paint_sunken_border(painter, rect);
}

/// Border-only variant of [`paint_sunken_well`] for panes whose content was
/// already drawn (so a background fill would cover it).
pub fn paint_sunken_border(painter: &Painter, rect: Rect) {
    painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, SHADOW));
    painter.vline(rect.left(), rect.y_range(), Stroke::new(1.0, SHADOW));
    painter.hline(
        rect.x_range(),
        rect.bottom() - 1.0,
        Stroke::new(1.0, HIGHLIGHT),
    );
    painter.vline(
        rect.right() - 1.0,
        rect.y_range(),
        Stroke::new(1.0, HIGHLIGHT),
    );
    let inner = rect.shrink(1.0);
    painter.hline(inner.x_range(), inner.top(), Stroke::new(1.0, DARK_SHADOW));
    painter.vline(inner.left(), inner.y_range(), Stroke::new(1.0, DARK_SHADOW));
    painter.hline(
        inner.x_range(),
        inner.bottom() - 1.0,
        Stroke::new(1.0, FACE_LIGHT),
    );
    painter.vline(
        inner.right() - 1.0,
        inner.y_range(),
        Stroke::new(1.0, FACE_LIGHT),
    );
}

/// Paint the classic 2px etched groove: `#808080` line with a `#FFFFFF` line
/// offset by `+1px, +1px`.
pub fn paint_etched_groove(painter: &Painter, rect: Rect) {
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, ETCH_DARK),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect.shrink(1.0),
        CornerRadius::ZERO,
        Stroke::new(1.0, ETCH_LIGHT),
        egui::StrokeKind::Inside,
    );
}

/// Linear RGB interpolation used by the titlebar gradient.
pub fn lerp_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| -> u8 {
        (a as f32 + (b as f32 - a as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
        mix(from.a(), to.a()),
    )
}

/// Paint the 2-stop horizontal titlebar gradient (`#000080 -> #1084D0`).
pub fn paint_titlebar_gradient(painter: &Painter, rect: Rect, focused: bool) {
    let (start, end) = if focused {
        (NAVY, NAVY_LIGHT)
    } else {
        (
            Color32::from_rgb(0x80, 0x80, 0x80),
            Color32::from_rgb(0xB5, 0xB5, 0xB5),
        )
    };
    let width = rect.width().max(1.0);
    let steps = width.clamp(1.0, 96.0) as u32;
    let step_width = width / steps as f32;
    for step in 0..steps {
        let t = step as f32 / (steps.saturating_sub(1)).max(1) as f32;
        let color = lerp_color(start, end, t);
        let x0 = rect.left() + step as f32 * step_width;
        let x1 = if step + 1 == steps {
            rect.right()
        } else {
            x0 + step_width + 0.5
        };
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom())),
            CornerRadius::ZERO,
            color,
        );
    }
}

/// Tiny 14x14 clock glyph used in the titlebar and tray menus.
pub fn paint_clock_glyph(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.0, color);
    painter.circle_stroke(center, 5.5, stroke);
    painter.line_segment([center, center + Vec2::new(0.0, -3.5)], stroke);
    painter.line_segment([center, center + Vec2::new(2.5, 1.5)], stroke);
    painter.circle_filled(center, 1.0, color);
}

/// Embedded-font-only definitions for deterministic headless tests.
#[cfg(test)]
pub(crate) fn test_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .insert(FontFamily::Name(BOLD_FAMILY.into()), proportional);
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fonts_define_the_bold_family() {
        let fonts = test_fonts();
        assert!(fonts
            .families
            .contains_key(&FontFamily::Name(BOLD_FAMILY.into())));
        assert!(fonts.families.contains_key(&FontFamily::Proportional));
    }

    #[test]
    fn lerp_color_endpoints_and_midpoint() {
        let black = Color32::BLACK;
        let white = Color32::WHITE;
        assert_eq!(lerp_color(black, white, 0.0), black);
        assert_eq!(lerp_color(black, white, 1.0), white);
        let mid = lerp_color(black, white, 0.5);
        assert_eq!((mid.r(), mid.g(), mid.b()), (128, 128, 128));
        // Out-of-range t clamps.
        assert_eq!(lerp_color(black, white, -1.0), black);
        assert_eq!(lerp_color(black, white, 2.0), white);
    }

    #[test]
    fn apply_and_font_fallback_do_not_panic() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        apply(&ctx);
        // Applying twice must be idempotent.
        apply(&ctx);
    }

    #[test]
    fn font_helpers_are_consistent() {
        assert_eq!(ui_font(12.0).size, 12.0);
        assert_eq!(bold_font(11.0).size, 11.0);
        assert_eq!(mono_font(26.0).family, FontFamily::Monospace);
        assert_eq!(bold_font(11.0).family, FontFamily::Name(BOLD_FAMILY.into()));
    }
}
