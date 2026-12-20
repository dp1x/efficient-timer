//! Hand-painted Windows 98/2000 widgets.
//!
//! Every control is drawn with egui painter primitives so the 1px two-layer
//! bevels invert on press exactly like the originals. Corners are always square.
//!
//! Widgets also report their rectangles to [`probe`], which powers the headless
//! geometry test suite. In production builds the probe calls are empty no-ops.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontId, Galley, Layout, Painter, Pos2, Rangef, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};

use super::theme;

/// Standard ListView row height.
pub const ROW_HEIGHT: f32 = 18.0;
/// Standard ListView header height.
pub const HEADER_HEIGHT: f32 = 18.0;

/// Widget categories recorded by the layout probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Tab,
    TabStrip,
    GroupBox,
    GroupBoxTitle,
    RaisedBody,
    Titlebar,
    Button,
    ToggleButton,
    Checkbox,
    Radio,
    IconButton,
    Input,
    Cell,
    TableWell,
    TableRow,
    HeaderRow,
    HeaderCell,
    HeaderFiller,
    ProgressBar,
    Led,
    StatusPane,
    StatusBar,
    AlertBanner,
}

/// Headless layout probe.
///
/// In test builds it records every widget rectangle in a thread-local map
/// (one entry per widget per pass, multi-pass safe). In production builds every
/// function is an empty inline no-op, so call sites stay unconditional.
pub mod probe {
    use egui::Rect;

    use super::Kind;

    /// One recorded widget rectangle.
    #[cfg(test)]
    #[derive(Debug, Clone, Copy)]
    pub struct Entry {
        pub kind: Kind,
        pub slot: u32,
        pub rect: Rect,
        /// Width of the text the widget must display (inputs, cells, headers).
        pub content_width: Option<f32>,
        /// Logical UI scope (shell region or scrollable pane) the widget was drawn in.
        pub scope: &'static str,
    }

    #[cfg(test)]
    type Key = (Kind, u32);
    #[cfg(test)]
    type Map = std::collections::BTreeMap<Key, Entry>;

    #[cfg(test)]
    thread_local! {
        static ENTRIES: std::cell::RefCell<Map> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
        static NEXT_SLOT: std::cell::RefCell<std::collections::BTreeMap<Kind, u32>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
        static CURRENT_SCOPE: std::cell::RefCell<&'static str> = const { std::cell::RefCell::new("root") };
    }

    /// Run `add` with every recorded widget tagged as belonging to `scope`.
    /// In production this simply calls `add`.
    pub fn with_scope<R>(scope: &'static str, add: impl FnOnce() -> R) -> R {
        #[cfg(test)]
        {
            let previous = CURRENT_SCOPE.with(|current| current.replace(scope));
            let result = add();
            CURRENT_SCOPE.with(|current| {
                current.replace(previous);
            });
            result
        }
        #[cfg(not(test))]
        {
            let _ = scope;
            add()
        }
    }

    /// Must be called at the top of every headless pass.
    #[cfg(test)]
    pub fn reset() {
        ENTRIES.with(|entries| entries.borrow_mut().clear());
        NEXT_SLOT.with(|next| next.borrow_mut().clear());
    }

    #[cfg(test)]
    fn next_slot(kind: Kind) -> u32 {
        NEXT_SLOT.with(|next| {
            let mut next = next.borrow_mut();
            let slot = next.entry(kind).or_insert(0);
            let current = *slot;
            *slot += 1;
            current
        })
    }

    #[cfg(test)]
    fn insert(entry: Entry) {
        let _previous =
            ENTRIES.with(|entries| entries.borrow_mut().insert((entry.kind, entry.slot), entry));
    }

    /// Record a widget rectangle.
    pub fn record(kind: Kind, rect: Rect) {
        #[cfg(test)]
        {
            let scope = CURRENT_SCOPE.with(|current| *current.borrow());
            insert(Entry {
                kind,
                slot: next_slot(kind),
                rect,
                content_width: None,
                scope,
            });
        }
        #[cfg(not(test))]
        {
            let _ = (kind, rect);
        }
    }

    /// Record a widget rectangle together with the width of its text content.
    pub fn record_with_content(kind: Kind, rect: Rect, content_width: f32) {
        #[cfg(test)]
        {
            let scope = CURRENT_SCOPE.with(|current| *current.borrow());
            insert(Entry {
                kind,
                slot: next_slot(kind),
                rect,
                content_width: Some(content_width),
                scope,
            });
        }
        #[cfg(not(test))]
        {
            let _ = (kind, rect, content_width);
        }
    }

    /// All entries recorded in the current pass.
    #[cfg(test)]
    pub fn entries() -> Vec<Entry> {
        ENTRIES.with(|entries| entries.borrow().values().copied().collect())
    }

    /// Entries of one kind.
    #[cfg(test)]
    pub fn entries_of(kind: Kind) -> Vec<Entry> {
        entries()
            .into_iter()
            .filter(|entry| entry.kind == kind)
            .collect()
    }
}

/// Vector glyphs drawn on a 16px grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Play,
    Pause,
    Reset,
    Delete,
    Plus,
    Sound,
    Sync,
    Bell,
}

/// Column sizing rule for [`resolve_columns`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnWidth {
    Fixed(f32),
    Stretch,
}

/// Distribute fixed widths and share the remainder between stretch columns.
pub fn resolve_columns<'a>(
    available: f32,
    columns: &[(&'a str, ColumnWidth)],
) -> Vec<(&'a str, f32)> {
    let fixed: f32 = columns
        .iter()
        .filter_map(|(_, width)| match width {
            ColumnWidth::Fixed(value) => Some(*value),
            ColumnWidth::Stretch => None,
        })
        .sum();
    let stretches = columns
        .iter()
        .filter(|(_, width)| matches!(width, ColumnWidth::Stretch))
        .count()
        .max(1);
    let remaining = (available - fixed).max(40.0 * stretches as f32);
    columns
        .iter()
        .map(|(name, width)| {
            let resolved = match width {
                ColumnWidth::Fixed(value) => *value,
                ColumnWidth::Stretch => remaining / stretches as f32,
            };
            (*name, resolved)
        })
        .collect()
}

fn text_galley(ui: &Ui, text: &str, font: FontId, color: Color32) -> Arc<Galley> {
    ui.painter().layout_no_wrap(text.to_string(), font, color)
}

/// Text input whose width always fits its displayed text.
///
/// The width is recomputed every frame from the actual galley, so a formatted
/// value like `00:15:00` can never be truncated again.
pub fn input(ui: &mut Ui, text: &mut String, hint: &str, mono: bool, min_width: f32) -> Response {
    let font = if mono {
        theme::mono_font(12.0)
    } else {
        theme::ui_font(12.0)
    };
    let displayed = if text.is_empty() { hint } else { text.as_str() };
    let galley_width = ui
        .painter()
        .layout_no_wrap(displayed.to_string(), font, theme::BLACK)
        .size()
        .x;
    // Frame margins (16) + caret + safety margin.
    let width = min_width.max(galley_width + 26.0);
    let mut edit = TextEdit::singleline(text)
        .hint_text(hint)
        .desired_width(width);
    if mono {
        edit = edit.font(egui::TextStyle::Monospace);
    }
    let response = ui.add(edit);
    probe::record_with_content(Kind::Input, response.rect, galley_width);
    response
}

/// Classic push button; the bevel inverts while held and the label shifts by
/// `(+1px, +1px)`.
pub fn button(ui: &mut Ui, label: &str) -> Response {
    button_enabled(ui, label, true)
}

/// Classic push button with an enabled state.
pub fn button_enabled(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let color = if enabled { theme::BLACK } else { theme::SHADOW };
    let galley = text_galley(ui, label, theme::ui_font(12.0), color);
    let size = (galley.size() + Vec2::new(16.0, 7.0)).max(Vec2::new(28.0, 21.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    probe::record(Kind::Button, rect);
    if ui.is_rect_visible(rect) {
        let pressed = enabled && response.is_pointer_button_down_on();
        let painter = ui.painter();
        theme::paint_raised_bevel(painter, rect, pressed);
        let offset = if pressed {
            Vec2::new(1.0, 1.0)
        } else {
            Vec2::ZERO
        };
        painter.galley(rect.center() - galley.size() / 2.0 + offset, galley, color);
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(3.0),
                CornerRadius::ZERO,
                Stroke::new(1.0, theme::BLACK),
                StrokeKind::Inside,
            );
        }
    }
    response
}

/// Classic radio button with a round sunken indicator.
pub fn radio(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let galley = text_galley(ui, label, theme::ui_font(12.0), theme::BLACK);
    let size = Vec2::new(17.0 + galley.size().x, 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    probe::record(Kind::Radio, rect);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = Pos2::new(rect.left() + 6.5, rect.center().y);
        painter.circle_filled(center, 6.0, theme::FIELD_BG);
        painter.circle_stroke(center, 6.0, Stroke::new(1.0, theme::DARK_SHADOW));
        painter.circle_stroke(center, 5.0, Stroke::new(1.0, theme::FACE_LIGHT));
        if selected {
            painter.circle_filled(center, 2.5, theme::NAVY);
        }
        let pos = Pos2::new(rect.left() + 17.0, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley, theme::BLACK);
    }
    response
}

/// Classic checkbox with a sunken white square and a navy checkmark.
pub fn checkbox(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let galley = text_galley(ui, label, theme::ui_font(12.0), theme::BLACK);
    let size = Vec2::new(17.0 + galley.size().x, 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    probe::record(Kind::Checkbox, rect);
    if response.clicked() {
        *value = !*value;
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let box_rect = Rect::from_min_size(
            Pos2::new(rect.left(), rect.center().y - 6.0),
            Vec2::splat(12.0),
        );
        theme::paint_sunken_well(painter, box_rect, theme::FIELD_BG);
        if *value {
            let stroke = Stroke::new(1.5, theme::NAVY);
            let p = box_rect.center();
            painter.line_segment([p + Vec2::new(-3.5, 0.0), p + Vec2::new(-1.0, 3.0)], stroke);
            painter.line_segment([p + Vec2::new(-1.0, 3.0), p + Vec2::new(3.5, -3.0)], stroke);
        }
        let pos = Pos2::new(rect.left() + 17.0, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley, theme::BLACK);
    }
    response
}

/// Latching button: looks pressed while `selected`.
pub fn toggle_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let galley = text_galley(ui, label, theme::ui_font(12.0), theme::BLACK);
    let size = (galley.size() + Vec2::new(12.0, 5.0)).max(Vec2::new(20.0, 19.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    probe::record(Kind::ToggleButton, rect);
    if ui.is_rect_visible(rect) {
        let pressed = selected || response.is_pointer_button_down_on();
        let painter = ui.painter();
        theme::paint_raised_bevel(painter, rect, pressed);
        let offset = if pressed {
            Vec2::new(1.0, 1.0)
        } else {
            Vec2::ZERO
        };
        painter.galley(
            rect.center() - galley.size() / 2.0 + offset,
            galley,
            theme::BLACK,
        );
    }
    response
}

/// Square vector-icon button.
pub fn icon_button(ui: &mut Ui, icon: IconKind, enabled: bool, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(20.0, 18.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    probe::record(Kind::IconButton, rect);
    let response = response.on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        let pressed = enabled && response.is_pointer_button_down_on();
        let painter = ui.painter();
        theme::paint_raised_bevel(painter, rect, pressed);
        let color = if enabled { theme::BLACK } else { theme::SHADOW };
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
            painter.add(Shape::convex_polygon(
                vec![
                    center + Vec2::new(-3.0, -5.0),
                    center + Vec2::new(5.0, 0.0),
                    center + Vec2::new(-3.0, 5.0),
                ],
                color,
                Stroke::NONE,
            ));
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

/// Result of laying out the tab strip.
pub struct TabStripResult {
    /// Index of the tab the user clicked this frame.
    pub clicked: Option<usize>,
    selected_rect: Rect,
    selected_galley: Arc<Galley>,
}

impl TabStripResult {
    /// Paint the selected tab on top of the body panel so it connects
    /// seamlessly (open bottom edge). Call after the body is drawn.
    pub fn paint_selected(&self, painter: &Painter) {
        theme::paint_raised_bevel_open_bottom(painter, self.selected_rect);
        let text_pos = Pos2::new(
            self.selected_rect.center().x - self.selected_galley.size().x / 2.0,
            self.selected_rect.top() + 4.0,
        );
        painter.galley(text_pos, self.selected_galley.clone(), theme::BLACK);
    }
}

/// Lay out a connected Win98 tab strip. Inactive tabs are painted immediately;
/// the selected tab must be painted after the body via [`TabStripResult`].
pub fn tab_strip(ui: &mut Ui, labels: &[&str], selected: usize) -> TabStripResult {
    const TAB_HEIGHT: f32 = 20.0;
    const LOWER: f32 = 2.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, TAB_HEIGHT), Sense::hover());
    probe::record(Kind::TabStrip, rect);
    let painter = ui.painter();

    let mut entries: Vec<(usize, Rect, Arc<Galley>)> = Vec::new();
    let mut x = rect.left() + 3.0;
    for (index, label) in labels.iter().enumerate() {
        let is_selected = index == selected;
        let font = if is_selected {
            theme::bold_font(12.0)
        } else {
            theme::ui_font(12.0)
        };
        let galley = painter.layout_no_wrap((*label).to_string(), font, theme::BLACK);
        let w = (galley.size().x + 16.0).ceil();
        let tab_rect = if is_selected {
            Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, TAB_HEIGHT + LOWER))
        } else {
            Rect::from_min_size(Pos2::new(x, rect.top() + LOWER), Vec2::new(w, TAB_HEIGHT))
        };
        entries.push((index, tab_rect, galley));
        x += w;
    }

    let mut clicked = None;
    for (index, tab_rect, galley) in &entries {
        probe::record(Kind::Tab, *tab_rect);
        let response = ui.interact(
            *tab_rect,
            ui.scope_id().with(("tab", index)),
            Sense::click(),
        );
        if response.clicked() {
            clicked = Some(*index);
        }
        if *index == selected {
            continue;
        }
        theme::paint_raised_bevel(painter, *tab_rect, false);
        let text_pos = Pos2::new(
            tab_rect.center().x - galley.size().x / 2.0,
            tab_rect.top() + 5.0,
        );
        painter.galley(text_pos, galley.clone(), theme::BLACK);
    }

    let mut selected_rect = Rect::NOTHING;
    let mut selected_galley =
        painter.layout_no_wrap(String::new(), theme::ui_font(12.0), theme::BLACK);
    for (index, tab_rect, galley) in &entries {
        if *index != selected {
            continue;
        }
        selected_rect = *tab_rect;
        selected_galley = galley.clone();
    }
    TabStripResult {
        clicked,
        selected_rect,
        selected_galley,
    }
}

/// Raised body panel filling all remaining space. Children are laid out in a
/// `3px` inset area.
pub fn raised_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = ui.available_size();
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    theme::paint_raised_bevel(ui.painter(), rect, false);
    probe::record(Kind::RaisedBody, rect);
    // Extra top inset keeps group-box titles clear of the pane's top bevel.
    let inner = Rect::from_min_max(
        rect.min + Vec2::new(3.0, 9.0),
        rect.max - Vec2::new(3.0, 3.0),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(egui::Align::Min)),
    );
    add(&mut child)
}

/// Etched group box with a title sitting on the top border. Expands to the
/// available width.
pub fn group_box<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new()
        .fill(theme::FACE)
        .inner_margin(egui::Margin {
            left: 6,
            right: 6,
            top: 13,
            bottom: 6,
        });
    let inner = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui)
    });
    let rect = inner.response.rect;
    probe::record(Kind::GroupBox, rect);
    let title_rect = paint_group_box(ui.painter(), rect, title);
    probe::record(Kind::GroupBoxTitle, title_rect);
    inner.inner
}

fn paint_group_box(painter: &Painter, rect: Rect, title: &str) -> Rect {
    theme::paint_etched_groove(painter, rect);
    let galley = painter.layout_no_wrap(title.to_string(), theme::bold_font(12.0), theme::BLACK);
    let text_pos = Pos2::new(rect.left() + 8.0, rect.top() - galley.size().y / 2.0);
    let mask = Rect::from_min_size(text_pos, galley.size()).expand2(Vec2::new(2.0, 0.0));
    painter.rect_filled(mask, CornerRadius::ZERO, theme::FACE);
    painter.galley(text_pos, galley, theme::BLACK);
    mask
}

/// Full-size sunken white ListView well.
pub fn table_well<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = ui.available_size();
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    theme::paint_sunken_well(ui.painter(), rect, theme::FIELD_BG);
    probe::record(Kind::TableWell, rect);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink(2.0))
            .layout(Layout::top_down(egui::Align::Min)),
    );
    add(&mut child)
}

/// Seamless raised ListView column headers spanning the full width.
pub fn list_header(ui: &mut Ui, columns: &[(&str, f32)]) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEADER_HEIGHT), Sense::hover());
    probe::record(Kind::HeaderRow, rect);
    let painter = ui.painter();
    let mut x = rect.left();
    for (title, cell_width) in columns {
        let cell_rect = Rect::from_min_size(
            Pos2::new(x, rect.top()),
            Vec2::new(*cell_width, rect.height()),
        );
        theme::paint_raised_bevel(painter, cell_rect, false);
        let galley = painter.layout_no_wrap(title.to_string(), theme::ui_font(11.0), theme::BLACK);
        let content_width = galley.size().x;
        let text_pos = Pos2::new(
            cell_rect.left() + 4.0,
            cell_rect.center().y - galley.size().y / 2.0,
        );
        painter
            .with_clip_rect(cell_rect.shrink(3.0))
            .galley(text_pos, galley, theme::BLACK);
        probe::record_with_content(Kind::HeaderCell, cell_rect, content_width);
        x += cell_width;
    }
    if x < rect.right() {
        let filler = Rect::from_min_max(Pos2::new(x, rect.top()), rect.right_bottom());
        theme::paint_raised_bevel(painter, filler, false);
        probe::record(Kind::HeaderFiller, filler);
    }
}

/// One ListView row with optional alternating background.
pub fn table_row<R>(ui: &mut Ui, striped: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::hover());
    if striped {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme::ROW_ALT);
    }
    probe::record(Kind::TableRow, rect);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(egui::Align::Center)),
    );
    // Columns are sized to the exact available width, so the row must not add
    // inter-widget spacing on top of them.
    child.spacing_mut().item_spacing.x = 0.0;
    add(&mut child)
}

/// Fixed-width, clipped table cell.
pub fn cell(ui: &mut Ui, text: &str, width: f32, mono: bool, align_right: bool) {
    cell_colored(ui, text, width, mono, align_right, theme::BLACK);
}

/// Fixed-width, clipped table cell with a text color.
pub fn cell_colored(
    ui: &mut Ui,
    text: &str,
    width: f32,
    mono: bool,
    align_right: bool,
    color: Color32,
) {
    let font = if mono {
        theme::mono_font(11.0)
    } else {
        theme::ui_font(11.0)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let content_width = galley.size().x;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::hover());
    let x = if align_right {
        rect.right() - content_width - 2.0
    } else {
        rect.left() + 4.0
    };
    let pos = Pos2::new(x, rect.center().y - galley.size().y / 2.0);
    ui.painter().with_clip_rect(rect).galley(pos, galley, color);
    probe::record_with_content(Kind::Cell, rect, content_width);
}

/// 9x9 square LED with a dark border.
pub fn led(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
    probe::record(Kind::Led, rect);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, theme::DARK_SHADOW);
    painter.rect_filled(rect.shrink(1.0), CornerRadius::ZERO, color);
}

/// 1px etched horizontal divider (`#808080` over `#FFFFFF`).
pub fn etched_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
    let painter = ui.painter();
    painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::SHADOW));
    painter.hline(
        rect.x_range(),
        rect.top() + 1.0,
        Stroke::new(1.0, theme::HIGHLIGHT),
    );
}

/// Content-sized sunken status pane.
pub fn status_pane<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inner = egui::Frame::new()
        .fill(theme::FIELD_BG)
        .inner_margin(egui::Margin::symmetric(4, 1))
        .show(ui, add);
    theme::paint_sunken_border(ui.painter(), inner.response.rect);
    probe::record(Kind::StatusPane, inner.response.rect);
    inner.inner
}

/// Classic segmented progress bar in a sunken well.
pub fn progress_bar(ui: &mut Ui, fraction: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    probe::record(Kind::ProgressBar, rect);
    let painter = ui.painter();
    theme::paint_sunken_well(painter, rect, theme::FIELD_BG);
    let inner = rect.shrink(3.0);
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

/// What the user did to the custom titlebar.
#[derive(Debug, Clone, Copy, Default)]
pub struct TitlebarResponse {
    pub minimize: bool,
    pub maximize: bool,
    pub close: bool,
    pub dragged: bool,
    pub double_clicked: bool,
    pub maximized: bool,
}

/// Classic gradient titlebar with clock glyph, bold title and 3D buttons.
pub fn titlebar(ui: &mut Ui, title: &str, focused: bool) -> TitlebarResponse {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click_and_drag());
    probe::record(Kind::Titlebar, rect);
    let painter = ui.painter();
    theme::paint_titlebar_gradient(painter, rect, focused);
    theme::paint_clock_glyph(
        painter,
        Pos2::new(rect.left() + 10.0, rect.center().y),
        theme::HIGHLIGHT,
    );
    let galley =
        painter.layout_no_wrap(title.to_string(), theme::bold_font(11.0), theme::HIGHLIGHT);
    painter.galley(
        Pos2::new(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme::HIGHLIGHT,
    );

    let maximized = ui
        .ctx()
        .input(|input| input.viewport().maximized.unwrap_or(false));
    let mut result = TitlebarResponse {
        dragged: response.drag_started(),
        double_clicked: response.double_clicked(),
        maximized,
        ..TitlebarResponse::default()
    };
    let buttons_rect = Rect::from_min_max(
        Pos2::new(rect.right() - 60.0, rect.top() + 3.0),
        Pos2::new(rect.right() - 2.0, rect.bottom() - 3.0),
    );
    let mut buttons = ui.new_child(
        UiBuilder::new()
            .max_rect(buttons_rect)
            .layout(Layout::right_to_left(egui::Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = 3.0;
    if titlebar_button(&mut buttons, TitlebarButton::Close).clicked() {
        result.close = true;
    }
    if titlebar_button(&mut buttons, TitlebarButton::Maximize(maximized)).clicked() {
        result.maximize = true;
    }
    if titlebar_button(&mut buttons, TitlebarButton::Minimize).clicked() {
        result.minimize = true;
    }
    result
}

#[derive(Debug, Clone, Copy)]
enum TitlebarButton {
    Minimize,
    Maximize(bool),
    Close,
}

fn titlebar_button(ui: &mut Ui, kind: TitlebarButton) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(16.0, 14.0), Sense::click());
    probe::record(Kind::Button, rect);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let pressed = response.is_pointer_button_down_on();
    let painter = ui.painter();
    theme::paint_raised_bevel(painter, rect, pressed);
    let center = rect.center()
        + if pressed {
            Vec2::new(1.0, 1.0)
        } else {
            Vec2::ZERO
        };
    let stroke = Stroke::new(1.0, theme::BLACK);
    match kind {
        TitlebarButton::Minimize => {
            painter.hline(
                Rangef::new(center.x - 4.0, center.x + 4.0),
                center.y + 3.0,
                stroke,
            );
        }
        TitlebarButton::Maximize(maximized) => {
            if maximized {
                let back =
                    Rect::from_center_size(center + Vec2::new(1.5, -1.5), Vec2::new(7.0, 6.0));
                let front =
                    Rect::from_center_size(center + Vec2::new(-1.0, 0.5), Vec2::new(7.0, 6.0));
                painter.rect_stroke(back, CornerRadius::ZERO, stroke, StrokeKind::Inside);
                painter.rect_stroke(front, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            } else {
                let r = Rect::from_center_size(center + Vec2::new(0.0, -0.5), Vec2::new(9.0, 7.0));
                painter.rect_stroke(r, CornerRadius::ZERO, stroke, StrokeKind::Inside);
                painter.hline(r.x_range().shrink(1.0), r.top() + 2.0, stroke);
            }
        }
        TitlebarButton::Close => {
            painter.line_segment(
                [center + Vec2::new(-3.5, -3.0), center + Vec2::new(3.5, 3.0)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(3.5, -3.0), center + Vec2::new(-3.5, 3.0)],
                stroke,
            );
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_kinds_are_distinct() {
        let all = [
            IconKind::Play,
            IconKind::Pause,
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

    #[test]
    fn columns_fill_available_width_exactly() {
        let columns = resolve_columns(
            500.0,
            &[
                ("Name", ColumnWidth::Stretch),
                ("Remaining", ColumnWidth::Fixed(80.0)),
                ("Controls", ColumnWidth::Fixed(60.0)),
            ],
        );
        let total: f32 = columns.iter().map(|(_, width)| width).sum();
        assert!((total - 500.0).abs() < 0.01, "total was {total}");
        assert_eq!(columns[1].1, 80.0);
    }

    #[test]
    fn columns_share_between_stretch_columns() {
        let columns = resolve_columns(
            400.0,
            &[
                ("A", ColumnWidth::Stretch),
                ("B", ColumnWidth::Stretch),
                ("C", ColumnWidth::Fixed(100.0)),
            ],
        );
        assert!((columns[0].1 - 150.0).abs() < 0.01);
        assert!((columns[1].1 - 150.0).abs() < 0.01);
    }

    #[test]
    fn columns_clamp_to_minimum_width() {
        let columns = resolve_columns(10.0, &[("Only", ColumnWidth::Stretch)]);
        assert!(columns[0].1 >= 40.0);
    }

    #[test]
    fn titlebar_response_defaults_are_inert() {
        let response = TitlebarResponse::default();
        assert!(!response.minimize);
        assert!(!response.maximize);
        assert!(!response.close);
        assert!(!response.dragged);
        assert!(!response.double_clicked);
        assert!(!response.maximized);
    }
}
