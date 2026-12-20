//! Headless geometry and layout invariant tests.
//!
//! These render every tab through the real UI functions using a headless
//! `egui::Context` (no GPU, no display) at three window sizes and assert on the
//! rectangles reported by the layout probe: no overlaps, no clipped inputs or
//! cell text, the status bar pinned inside the screen, and every table header
//! spanning its ListView well.

use std::time::{Duration, Instant};

use chrono::Local;
use egui::{Pos2, Rect, Vec2};

use crate::clock::NtpState;
use crate::config::{Config, NtpMode, NtpServerChoice, Precision};
use crate::daemon::snapshot::{
    AlarmView, AlertKind, AlertView, ClockView, Snapshot, StopwatchView, TimerView,
};
use crate::daemon::NoopSink;
use crate::mem::MemoryReport;
use crate::timing::stopwatch::Lap;
use crate::ui::tabs::{self, Tab};

use super::widgets::probe::{self, Entry};
use super::{header, quick_bar::QuickBarState, status_bar, theme, widgets};
use widgets::Kind;

/// The default window size (560x540), a larger standard size and the real
/// minimum (480x440).
const SIZES: [Vec2; 3] = [
    Vec2::new(560.0, 540.0),
    Vec2::new(680.0, 560.0),
    Vec2::new(480.0, 440.0),
];

/// Sub-pixel tolerance: real defects are several points large.
const EPS: f32 = 0.5;

/// Rects of the shell regions captured during a case run.
struct CaseResult {
    entries: Vec<Entry>,
    top_panel: Rect,
    central: Rect,
    status_panel: Rect,
}

fn raw_input(size: Vec2, frame: u32) -> egui::RawInput {
    let rect = Rect::from_min_size(Pos2::ZERO, size);
    egui::RawInput {
        screen_rect: Some(rect),
        viewports: std::iter::once((
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                inner_rect: Some(rect),
                outer_rect: Some(rect),
                native_pixels_per_point: Some(1.0),
                focused: Some(true),
                maximized: Some(false),
                minimized: Some(false),
                ..Default::default()
            },
        ))
        .collect(),
        focused: true,
        time: Some(f64::from(frame) / 60.0),
        max_texture_side: Some(8192),
        ..Default::default()
    }
}

fn test_context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(theme::test_fonts());
    theme::apply_style(&ctx);
    ctx
}

/// A populated snapshot so tables and banners actually render rows.
fn fixture() -> Snapshot {
    let now = Instant::now();
    let local = Local::now();
    Snapshot {
        clock: ClockView {
            state: NtpState::Synced,
            offset_ms: 12,
            rtt_ms: 21,
            server: Some("time.cloudflare.com".to_string()),
            last_sync_wall: Some(std::time::SystemTime::now()),
            last_error: None,
        },
        timers: vec![
            TimerView {
                id: 1,
                name: "Focus".to_string(),
                total_ms: 1_500_000,
                remaining_ms: 900_000,
                anchor: Some(now),
                running: true,
                looping: false,
                finished: false,
                sound: None,
            },
            TimerView {
                id: 2,
                name: "Break".to_string(),
                total_ms: 300_000,
                remaining_ms: 0,
                anchor: None,
                running: false,
                looping: true,
                finished: true,
                sound: None,
            },
        ],
        alarms: vec![AlarmView {
            id: 3,
            enabled: true,
            hour: 7,
            minute: 30,
            label: "Wake".to_string(),
            days: [true, true, true, true, true, false, false],
            sound: None,
            snooze_minutes: 5,
            next_fire: Some(local + chrono::Duration::hours(2)),
            snoozed_until: None,
        }],
        stopwatch: StopwatchView {
            accumulated: Duration::from_millis(65_432),
            anchor: None,
            laps: vec![
                Lap {
                    index: 1,
                    split: Duration::from_millis(2_100),
                    total: Duration::from_millis(2_100),
                },
                Lap {
                    index: 2,
                    split: Duration::from_millis(1_900),
                    total: Duration::from_millis(4_000),
                },
            ],
        },
        alerts: vec![AlertView {
            id: 4,
            kind: AlertKind::Timer,
            source_id: 1,
            label: "Focus".to_string(),
            fired_at: local,
        }],
        daemon_uptime: Duration::from_secs(120),
        ticks: 42,
        generated_at: Some(now),
    }
}

fn menu_bar_replica(ui: &mut egui::Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        for label in ["File", "View", "Help"] {
            ui.menu_button(label, |_ui| {});
        }
    });
}

/// Stress case: millisecond precision everywhere, and a custom NTP endpoint in
/// Settings (which also shows the millisecond drift banner).
fn run_case(tab: Tab, size: Vec2) -> CaseResult {
    let mut config = Config {
        display_precision: Precision::HoursMinutesSecondsMillis,
        ..Config::default()
    };
    if tab == Tab::Settings {
        config.ntp.mode = NtpMode::Off;
        config.ntp.server = NtpServerChoice::Custom;
        config.ntp.custom_server = "time.example.com:123".to_string();
    }
    run_case_config(tab, size, config)
}

/// Render one tab twice (second frame is settled) and return the probe dump.
fn run_case_config(tab: Tab, size: Vec2, mut config: Config) -> CaseResult {
    let ctx = test_context();
    let snapshot = fixture();
    let sink = NoopSink::default();
    let mut quick = QuickBarState::default();
    let mut active = tab;
    let mut timers = tabs::timers::TimersState::default();
    let mut alarms = tabs::alarms::AlarmsState::default();
    let mut stopwatch = tabs::stopwatch::StopwatchState::default();
    let mut world = tabs::world::WorldState::default();
    let mut settings = tabs::settings::SettingsState::default();
    let now = Instant::now();
    let now_local = Local::now();
    let memory = MemoryReport {
        private_bytes: 25_400_000,
        working_set_bytes: 99_600_000,
    };

    let mut top_panel = Rect::NOTHING;
    let mut central = Rect::NOTHING;
    let mut status_panel = Rect::NOTHING;
    for frame in 0..2 {
        let output = ctx.run_ui(raw_input(size, frame), |ui| {
            probe::reset();
            top_panel = egui::Panel::top("top_chrome")
                .frame(
                    egui::Frame::new()
                        .fill(theme::FACE)
                        .inner_margin(egui::Margin::same(2)),
                )
                .show(ui, |ui| {
                    probe::with_scope("top", || {
                        let title = format!("Efficient Timer v{}", env!("CARGO_PKG_VERSION"));
                        let _bar = widgets::titlebar(ui, &title, true);
                        menu_bar_replica(ui);
                        widgets::etched_divider(ui);
                        ui.add_space(2.0);
                        header::show(
                            ui,
                            &snapshot,
                            &now_local,
                            config.display_precision,
                            &sink,
                            &mut quick,
                            &mut active,
                        );
                    });
                })
                .response
                .rect;
            status_panel = egui::Panel::bottom("status_bar")
                .frame(egui::Frame::new().fill(theme::FACE))
                .show(ui, |ui| {
                    probe::with_scope("status", || {
                        status_bar::show(ui, &snapshot, Some(memory), &now_local);
                    });
                })
                .response
                .rect;
            let precision = config.display_precision;
            central = egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(theme::FACE)
                        .inner_margin(egui::Margin::same(3)),
                )
                .show(ui, |ui| {
                    probe::with_scope("central", || {
                        let labels: Vec<&str> = Tab::ALL.iter().map(|item| item.label()).collect();
                        let active_index =
                            Tab::ALL.iter().position(|item| *item == tab).unwrap_or(0);
                        let strip = widgets::tab_strip(ui, &labels, active_index);
                        ui.add_space(10.0);
                        widgets::raised_body(ui, |ui| match tab {
                            Tab::Timers => tabs::timers::show(
                                ui,
                                &mut timers,
                                &snapshot,
                                &sink,
                                now,
                                &now_local,
                                precision,
                            ),
                            Tab::Alarms => tabs::alarms::show(ui, &mut alarms, &snapshot, &sink),
                            Tab::Stopwatch => {
                                tabs::stopwatch::show(ui, &mut stopwatch, &snapshot, &sink, now)
                            }
                            Tab::World => tabs::world::show(
                                ui,
                                &mut world,
                                &mut config,
                                &now_local,
                                precision,
                            ),
                            Tab::Settings => tabs::settings::show(
                                ui,
                                &mut settings,
                                &snapshot,
                                &now_local,
                                &mut config,
                                &sink,
                            ),
                        });
                        strip.paint_selected(ui.painter());
                    });
                })
                .response
                .rect;
        });
        output.drop_without_applying_deltas();
    }
    CaseResult {
        entries: probe::entries(),
        top_panel,
        central,
        status_panel,
    }
}

/// Positive-area overlap; edge-touching rects pass.
fn overlaps(a: Rect, b: Rect) -> bool {
    let hit = a.intersect(b);
    hit.width() > EPS && hit.height() > EPS
}

fn same_row(a: Rect, b: Rect) -> bool {
    (a.max.y.min(b.max.y) - a.min.y.max(b.min.y)) > EPS
}

const LEAF_KINDS: [Kind; 10] = [
    Kind::Button,
    Kind::ToggleButton,
    Kind::Checkbox,
    Kind::Radio,
    Kind::IconButton,
    Kind::Input,
    Kind::Cell,
    Kind::HeaderCell,
    Kind::ProgressBar,
    Kind::Led,
];

fn of(entries: &[Entry], kind: Kind) -> Vec<Entry> {
    entries
        .iter()
        .filter(|entry| entry.kind == kind)
        .copied()
        .collect()
}

fn assert_layout(tab: Tab, size: Vec2) {
    let case = run_case(tab, size);
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let entries = &case.entries;
    let context = format!("{tab:?} at {size:?}");

    // (d) The status bar is inside the screen and pinned to the bottom.
    let status = of(entries, Kind::StatusBar);
    assert_eq!(status.len(), 1, "{context}: status bar must render once");
    let status_rect = status[0].rect;
    assert!(
        screen.contains_rect(status_rect),
        "{context}: status bar {status_rect:?} escapes {screen:?}"
    );
    assert!(
        status_rect.max.y >= screen.max.y - 40.0,
        "{context}: status bar is not pinned to the bottom"
    );

    // (a) Tabs never intersect group boxes or their titles.
    let tabs = of(entries, Kind::Tab);
    assert_eq!(tabs.len(), Tab::ALL.len(), "{context}: every tab renders");
    let mut group_rects: Vec<Entry> = of(entries, Kind::GroupBox);
    group_rects.extend(of(entries, Kind::GroupBoxTitle));
    for tab_entry in &tabs {
        for group in &group_rects {
            assert!(
                !overlaps(tab_entry.rect, group.rect),
                "{context}: tab {:?} overlaps group box {:?}",
                tab_entry.rect,
                group.rect
            );
        }
    }

    // (a2) Every group-box title is inside the tab pane: never clipped at the
    // top edge of its scroll viewport.
    let bodies = of(entries, Kind::RaisedBody);
    assert_eq!(bodies.len(), 1, "{context}: one raised body");
    let body_rect = bodies[0].rect;
    for title in of(entries, Kind::GroupBoxTitle) {
        // Only the tab pane's titles: the header's group box lives in the top panel.
        if title.scope != "central" {
            continue;
        }
        assert!(
            title.rect.min.y >= body_rect.min.y - EPS,
            "{context}: group title {:?} clipped above the pane {:?}",
            title.rect,
            body_rect
        );
        assert!(
            title.rect.min.x >= body_rect.min.x - EPS,
            "{context}: group title {:?} clipped left of the pane",
            title.rect
        );
    }

    // (b) Leaf widgets never overlap on the same row. Only leaves in the same
    // logical UI scope are compared: scrolled-off content in the Settings
    // ScrollArea is laid out below its viewport (and clipped at runtime), so it
    // may share screen coordinates with the status bar.
    let leaves: Vec<Entry> = entries
        .iter()
        .filter(|entry| LEAF_KINDS.contains(&entry.kind))
        .copied()
        .collect();
    for (index, a) in leaves.iter().enumerate() {
        for b in &leaves[index + 1..] {
            if a.scope != b.scope {
                continue;
            }
            if same_row(a.rect, b.rect) {
                assert!(
                    !overlaps(a.rect, b.rect),
                    "{context}: {:?} {:?} overlaps {:?} {:?}",
                    a.kind,
                    a.rect,
                    b.kind,
                    b.rect
                );
            }
        }
    }

    // (c) Inputs always leave room for their text.
    let inputs = of(entries, Kind::Input);
    assert!(!inputs.is_empty(), "{context}: at least one input renders");
    for input in inputs {
        let content = input.content_width.expect("inputs record their text width");
        assert!(
            input.rect.width() >= content + 18.0 - EPS,
            "{context}: input {} wide but its text needs {content}",
            input.rect.width()
        );
    }

    // (e) Headers span their whole well and columns are sane.
    let wells = of(entries, Kind::TableWell);
    let headers = of(entries, Kind::HeaderRow);
    assert_eq!(
        wells.len(),
        headers.len(),
        "{context}: one header per table well"
    );
    for (well, header) in wells.iter().zip(headers.iter()) {
        let inner = well.rect.shrink(2.0);
        assert!(
            (header.rect.min.x - inner.min.x).abs() <= EPS
                && (header.rect.max.x - inner.max.x).abs() <= EPS,
            "{context}: header {:?} does not span well {:?}",
            header.rect,
            inner
        );
    }
    let expected_columns = match tab {
        Tab::Timers | Tab::Alarms | Tab::World => 6,
        Tab::Stopwatch => 4,
        Tab::Settings => 0,
    };
    let header_cells = of(entries, Kind::HeaderCell);
    assert_eq!(
        header_cells.len(),
        expected_columns,
        "{context}: column count"
    );
    for cell in header_cells {
        assert!(cell.rect.width() > 0.5, "{context}: zero-width header");
        assert!(!cell.rect.is_negative(), "{context}: negative header rect");
        let content = cell.content_width.expect("headers record text width");
        assert!(
            cell.rect.width() >= content + 4.0 - EPS,
            "{context}: header text {content} clipped in {}",
            cell.rect.width()
        );
    }
    let filler_width: f32 = of(entries, Kind::HeaderFiller)
        .iter()
        .map(|filler| filler.rect.width())
        .sum();
    assert!(
        filler_width <= 2.0,
        "{context}: orphan trailing header box ({filler_width}px)"
    );

    // (g) Cell text fits its column.
    for cell in of(entries, Kind::Cell) {
        let content = cell.content_width.expect("cells record text width");
        assert!(
            cell.rect.width() >= content + 2.0 - EPS,
            "{context}: cell text {content} clipped in {}",
            cell.rect.width()
        );
    }

    // (f) Every widget lives inside a shell region. Scrollable Settings content
    // may extend below the viewport (that is what the ScrollArea is for), but
    // nothing may ever escape horizontally.
    let containers = [case.top_panel, case.central, case.status_panel];
    for entry in entries {
        let fully_inside = containers
            .iter()
            .any(|container| container.expand(1.0).contains_rect(entry.rect));
        let horizontally_inside = containers.iter().any(|container| {
            entry.rect.min.x >= container.min.x - 1.0 && entry.rect.max.x <= container.max.x + 1.0
        });
        let scroll_overflow = tab == Tab::Settings
            && horizontally_inside
            && entry.rect.min.y >= case.central.top() - 1.0;
        assert!(
            fully_inside || scroll_overflow,
            "{context}: {:?} {:?} escapes the shell",
            entry.kind,
            entry.rect
        );
    }

    // Probe sanity: the assertions above are not vacuous.
    // Five panes in the status bar, plus any tab-specific wells (Settings adds two).
    assert!(
        of(entries, Kind::StatusPane).len() >= 5,
        "{context}: status panes"
    );
    assert_eq!(of(entries, Kind::TabStrip).len(), 1);
    if tab == Tab::Settings {
        assert!(wells.is_empty(), "{context}: settings has no ListView");
    } else {
        assert_eq!(wells.len(), 1, "{context}: one ListView");
    }
}

#[test]
fn every_tab_lays_out_cleanly_at_every_supported_size() {
    for size in SIZES {
        for tab in Tab::ALL {
            assert_layout(tab, size);
        }
    }
}

#[test]
fn settings_fits_without_scrolling_at_the_default_size() {
    let case = run_case_config(Tab::Settings, Vec2::new(560.0, 540.0), Config::default());
    let bodies = of(&case.entries, Kind::RaisedBody);
    assert_eq!(bodies.len(), 1);
    let body = bodies[0].rect;
    let lowest = of(&case.entries, Kind::GroupBox)
        .iter()
        .map(|group| group.rect.max.y)
        .fold(f32::MIN, f32::max);
    assert!(
        lowest <= body.max.y + EPS,
        "Settings content ends at {lowest} but the pane ends at {} - it must fit without scrolling",
        body.max.y
    );
    // Every settings control family must actually render (quick command input
    // in the header + the NTP interval field in the tab).
    assert_eq!(of(&case.entries, Kind::Input).len(), 2);
    assert!(!of(&case.entries, Kind::Radio).is_empty());
    assert!(!of(&case.entries, Kind::Checkbox).is_empty());
}

#[test]
fn probe_is_platform_independent() {
    // Sanity: the harness itself must not depend on system fonts.
    let ctx = test_context();
    let families = ctx.fonts(|fonts| fonts.families().len());
    assert!(families > 0, "at least one font family must be registered");
}
