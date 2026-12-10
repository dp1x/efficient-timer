//! Hand-painted classic widgets: beveled buttons, tabs, table cells, progress bars.
//!
//! Everything is drawn with the egui painter so the 1px 3D chrome inverts on
//! press exactly like the 2000s originals, with no animation frames.

use egui::{
    Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    Ui, Vec2,
};

use super::theme;

/// Simple vector icon set drawn on a 16px grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Play,
    Pause,
    Stop,
    Reset,
    Delete,
    Plus,
    Sound,
    Sync,
    Bell,
}

/// Paint a two-layer 3D bevel border (no fill).
pub fn bevel_border(painter: &Painter, rect: Rect, raised: bool) {
    let (tl_outer, br_outer, tl_inner, br_inner) = if raised {
        (
            theme::HIGHLIGHT,
            theme::DARK_SHADOW,
            theme::LIGHT,
            theme::SHADOW,
        )
    } else {
        (
            theme::DARK_SHADOW,
            theme::HIGHLIGHT,
            theme::SHADOW,
            theme::LIGHT,
        )
    };
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, tl_outer),
    );
    painter.line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0, tl_outer),
    );
    painter.line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0, br_outer),
    );
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, br_outer),
    );
    let inner = rect.shrink(1.0);
    painter.line_segment(
        [inner.left_top(), inner.right_top()],
        Stroke::new(1.0, tl_inner),
    );
    painter.line_segment(
        [inner.left_top(), inner.left_bottom()],
        Stroke::new(1.0, tl_inner),
    );
    painter.line_segment(
        [inner.right_top(), inner.right_bottom()],
        Stroke::new(1.0, br_inner),
    );
    painter.line_segment(
        [inner.left_bottom(), inner.right_bottom()],
        Stroke::new(1.0, br_inner),
    );
}

/// Fill a rect and paint a raised (or sunken) bevel around it.
pub fn bevel_filled(painter: &Painter, rect: Rect, raised: bool, fill: Color32) {
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    bevel_border(painter, rect, raised);
}

fn text_galley(ui: &Ui, text: &str, size: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(size), color)
}

/// Classic push button. The bevel inverts while the pointer is held down.
pub fn button(ui: &mut Ui, label: &str) -> Response {
    button_enabled(ui, label, true)
}

/// Classic push button with an enabled state.
pub fn button_enabled(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let color = if enabled {
        theme::TEXT
    } else {
        theme::DISABLED_TEXT
    };
    let galley = text_galley(ui, label, 13.0, color);
    let size = (galley.size() + Vec2::new(16.0, 6.0)).max(Vec2::new(24.0, 20.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let pressed = enabled && response.is_pointer_button_down_on();
        let painter = ui.painter();
        bevel_filled(painter, rect, !pressed, theme::WINDOW_BG);
        let offset = if pressed {
            Vec2::new(1.0, 1.0)
        } else {
            Vec2::ZERO
        };
        let pos = rect.center() - galley.size() / 2.0 + offset;
        painter.galley(pos, galley, color);
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(3.0),
                CornerRadius::ZERO,
                Stroke::new(1.0, theme::TEXT),
                egui::StrokeKind::Inside,
            );
        }
    }
    response
}

/// Square icon button drawn with vector shapes.
pub fn icon_button(ui: &mut Ui, icon: IconKind, enabled: bool, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(24.0, 20.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = response.on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        let pressed = enabled && response.is_pointer_button_down_on();
        let painter = ui.painter();
        bevel_filled(painter, rect, !pressed, theme::WINDOW_BG);
        let color = if enabled {
            theme::TEXT
        } else {
            theme::DISABLED_TEXT
        };
        let offset = if pressed {
            Vec2::new(1.0, 1.0)
        } else {
            Vec2::ZERO
        };
        paint_icon(painter, rect.center() + offset, icon, color);
    }
    response
}

/// Draw one icon centered at `center`.
pub fn paint_icon(painter: &Painter, center: Pos2, icon: IconKind, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    match icon {
        IconKind::Play => {
            let points = vec![
                center + Vec2::new(-3.0, -5.0),
                center + Vec2::new(5.0, 0.0),
                center + Vec2::new(-3.0, 5.0),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        IconKind::Pause => {
            for dx in [-3.0, 1.0] {
                painter.rect_filled(
                    Rect::from_min_size(center + Vec2::new(dx, -5.0), Vec2::new(2.5, 10.0)),
                    CornerRadius::ZERO,
                    color,
                );
            }
        }
        IconKind::Stop => {
            painter.rect_filled(
                Rect::from_center_size(center, Vec2::splat(9.0)),
                CornerRadius::ZERO,
                color,
            );
        }
        IconKind::Reset => {
            let points: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let angle = std::f32::consts::TAU * (i as f32 / 12.0);
                    center + Vec2::new(angle.cos(), angle.sin()) * 5.0
                })
                .collect();
            for pair in points.windows(2) {
                painter.line_segment([pair[0], pair[1]], stroke);
            }
            painter.add(Shape::convex_polygon(
                vec![
                    center + Vec2::new(3.0, -6.5),
                    center + Vec2::new(7.0, -2.5),
                    center + Vec2::new(2.0, -0.5),
                ],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Delete => {
            painter.line_segment(
                [center + Vec2::new(-4.0, -4.0), center + Vec2::new(4.0, 4.0)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(4.0, -4.0), center + Vec2::new(-4.0, 4.0)],
                stroke,
            );
        }
        IconKind::Plus => {
            painter.line_segment(
                [center + Vec2::new(-4.0, 0.0), center + Vec2::new(4.0, 0.0)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(0.0, -4.0), center + Vec2::new(0.0, 4.0)],
                stroke,
            );
        }
        IconKind::Sound => {
            painter.add(Shape::convex_polygon(
                vec![
                    center + Vec2::new(-5.0, -2.0),
                    center + Vec2::new(-5.0, 2.0),
                    center + Vec2::new(-1.0, 5.0),
                    center + Vec2::new(-1.0, -5.0),
                ],
                color,
                Stroke::NONE,
            ));
            for radius in [2.5, 4.5] {
                painter.add(Shape::line(
                    vec![
                        center + Vec2::new(1.0, -radius * 0.6),
                        center + Vec2::new(2.5, 0.0),
                        center + Vec2::new(1.0, radius * 0.6),
                    ],
                    stroke,
                ));
            }
        }
        IconKind::Sync => {
            painter.add(Shape::line(
                vec![
                    center + Vec2::new(-4.0, 1.5),
                    center + Vec2::new(-1.0, -2.0),
                    center + Vec2::new(4.0, -2.0),
                ],
                stroke,
            ));
            painter.add(Shape::line(
                vec![
                    center + Vec2::new(4.0, -1.5),
                    center + Vec2::new(1.0, 2.0),
                    center + Vec2::new(-4.0, 2.0),
                ],
                stroke,
            ));
        }
        IconKind::Bell => {
            painter.add(Shape::convex_polygon(
                vec![
                    center + Vec2::new(-4.0, 3.0),
                    center + Vec2::new(-4.0, 0.0),
                    center + Vec2::new(-2.0, -2.0),
                    center + Vec2::new(-2.0, -5.0),
                    center + Vec2::new(2.0, -5.0),
                    center + Vec2::new(2.0, -2.0),
                    center + Vec2::new(4.0, 0.0),
                    center + Vec2::new(4.0, 3.0),
                ],
                color,
                Stroke::NONE,
            ));
            painter.circle_filled(center + Vec2::new(0.0, 4.2), 1.3, color);
        }
    }
}

/// Classic tab. The selected tab is raised with an open bottom edge.
pub fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let galley = text_galley(ui, label, 13.0, theme::TEXT);
    let size = galley.size() + Vec2::new(16.0, 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, theme::WINDOW_BG);
        if selected {
            painter.line_segment(
                [rect.left_top(), rect.right_top()],
                Stroke::new(1.0, theme::HIGHLIGHT),
            );
            painter.line_segment(
                [rect.left_top(), rect.left_bottom()],
                Stroke::new(1.0, theme::HIGHLIGHT),
            );
            painter.line_segment(
                [rect.right_top(), rect.right_bottom()],
                Stroke::new(1.0, theme::DARK_SHADOW),
            );
        } else {
            bevel_border(painter, rect, true);
        }
        let pos = rect.center() - galley.size() / 2.0;
        painter.galley(pos, galley, theme::TEXT);
    }
    response
}

/// Sunken white container used for data tables and inputs.
pub fn table_frame<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inner = egui::Frame::new()
        .fill(theme::FIELD_BG)
        .inner_margin(egui::Margin::same(3))
        .show(ui, add);
    bevel_border(ui.painter(), inner.response.rect, false);
    inner.inner
}

/// Small caps section heading with a rule underneath.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    let galley = ui.painter().layout_no_wrap(
        title.to_uppercase(),
        FontId::proportional(11.0),
        theme::NAVY,
    );
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 15.0), Sense::hover());
    let painter = ui.painter();
    let pos = Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0);
    painter.galley(pos, galley, theme::NAVY);
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, theme::SHADOW),
    );
}

/// Fixed-width table cell. Text is clipped, never wrapped, so rows stay dense.
pub fn cell(ui: &mut Ui, text: &str, width: f32, mono: bool, align_right: bool) {
    cell_colored(ui, text, width, mono, align_right, theme::TEXT);
}

/// Fixed-width table cell with a text color.
pub fn cell_colored(
    ui: &mut Ui,
    text: &str,
    width: f32,
    mono: bool,
    align_right: bool,
    color: Color32,
) {
    let font = if mono {
        FontId::monospace(13.0)
    } else {
        FontId::proportional(13.0)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 17.0), Sense::hover());
    let x = if align_right {
        rect.right() - galley.size().x
    } else {
        rect.left()
    };
    let pos = Pos2::new(x, rect.center().y - galley.size().y / 2.0);
    ui.painter().with_clip_rect(rect).galley(pos, galley, color);
}

/// Beveled table header cell.
pub fn header_cell(ui: &mut Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 17.0), Sense::hover());
    let painter = ui.painter();
    bevel_filled(painter, rect, true, theme::WINDOW_BG);
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), theme::TEXT);
    let pos = Pos2::new(rect.left() + 4.0, rect.center().y - galley.size().y / 2.0);
    painter
        .with_clip_rect(rect)
        .galley(pos, galley, theme::TEXT);
}

/// Horizontal 1px rule across the available width.
pub fn rule(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, theme::SHADOW),
    );
}

/// Classic segmented progress bar.
pub fn progress_bar(ui: &mut Ui, fraction: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, theme::FIELD_BG);
    bevel_border(painter, rect, false);
    let inner = rect.shrink(2.0);
    let filled = inner.width() * fraction.clamp(0.0, 1.0);
    let segment: f32 = 5.0;
    let mut x = inner.left();
    while x < inner.left() + filled {
        let w = segment.min(inner.left() + filled - x);
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(w, inner.height())),
            CornerRadius::ZERO,
            theme::NAVY,
        );
        x += segment + 1.0;
    }
}

/// Sunken status pill with colored text (used for NTP badges).
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::monospace(12.0), color);
    let size = galley.size() + Vec2::new(12.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, theme::FIELD_BG);
    bevel_border(painter, rect, false);
    let pos = rect.center() - galley.size() / 2.0;
    painter.galley(pos, galley, color);
}

/// Thin vertical separator between status-bar fields.
pub fn status_separator(ui: &mut Ui) {
    ui.label(RichText::new("|").color(theme::SHADOW).small());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_kinds_are_distinct() {
        let all = [
            IconKind::Play,
            IconKind::Pause,
            IconKind::Stop,
            IconKind::Reset,
            IconKind::Delete,
            IconKind::Plus,
            IconKind::Sound,
            IconKind::Sync,
            IconKind::Bell,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
