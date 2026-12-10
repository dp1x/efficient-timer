//! World clock tab: pinned cities, searchable alias picker and a time scrubber.

use chrono::{DateTime, Local, Offset};
use chrono_tz::Tz;
use egui::{RichText, TextEdit, Ui};

use crate::cities::{lookup_city, CityEntry, CITIES};
use crate::config::{Config, Precision};
use crate::format;

use crate::ui::widgets::IconKind;
use crate::ui::{theme, widgets};

/// World clock tab UI state.
#[derive(Debug, Default)]
pub struct WorldState {
    pub search: String,
    /// Preview offset from now, in hours (`-12.0..=24.0`).
    pub scrub_hours: f64,
}

/// Draw the world clock tab.
pub fn show(
    ui: &mut Ui,
    state: &mut WorldState,
    config: &mut Config,
    now: &DateTime<Local>,
    precision: Precision,
) {
    ui.horizontal(|ui| {
        ui.label("Add city");
        let response = ui.add(
            TextEdit::singleline(&mut state.search)
                .hint_text("dubai, nyc, tokyo...")
                .desired_width(180.0),
        );
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if widgets::button(ui, "Add").clicked() || enter {
            add_first_match(state, config);
        }
        ui.label(
            RichText::new("100+ cities by name, alias or airport code")
                .small()
                .color(theme::SHADOW),
        );
    });

    if !state.search.trim().is_empty() {
        let matches = suggestions(&state.search, 8);
        if !matches.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for city in matches {
                    if widgets::button(ui, city.name).clicked() {
                        push_city(config, city.tz);
                        state.search.clear();
                    }
                }
            });
        }
    }

    ui.horizontal(|ui| {
        ui.label("Preview");
        ui.add(
            egui::Slider::new(&mut state.scrub_hours, -12.0..=24.0)
                .step_by(0.5)
                .suffix(" h"),
        );
        if widgets::button(ui, "Reset to Now").clicked() {
            state.scrub_hours = 0.0;
        }
        let preview = preview_time(now, state.scrub_hours);
        ui.label(
            RichText::new(format!(
                "Showing {}",
                format::format_clock(&preview, Precision::HoursMinutesSeconds)
            ))
            .monospace()
            .small(),
        );
    });
    ui.add_space(4.0);

    let preview = preview_time(now, state.scrub_hours);
    let local_offset = preview.offset().fix().local_minus_utc();
    let mut deletions: Vec<usize> = Vec::new();

    widgets::table_frame(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::header_cell(ui, "City", 140.0);
            widgets::header_cell(ui, "Local Time", 100.0);
            widgets::header_cell(ui, "Date", 105.0);
            widgets::header_cell(ui, "UTC Offset", 80.0);
            widgets::header_cell(ui, "Diff vs Local", 90.0);
            widgets::header_cell(ui, "Controls", 30.0);
        });
        if config.world_clocks.is_empty() {
            ui.add_space(3.0);
            ui.label(
                RichText::new("No pinned cities - search above to add one.")
                    .italics()
                    .color(theme::SHADOW),
            );
        }
        for (index, tz_name) in config.world_clocks.iter().enumerate() {
            ui.horizontal(|ui| {
                let display = city_display_name(tz_name);
                widgets::cell(ui, &display, 140.0, false, false);
                match tz_name.parse::<Tz>() {
                    Ok(tz) => {
                        let local = preview.with_timezone(&tz);
                        widgets::cell(
                            ui,
                            &format::format_clock(&local, precision),
                            100.0,
                            true,
                            false,
                        );
                        widgets::cell(ui, &format::format_date(&local), 105.0, true, false);
                        widgets::cell(ui, &format::format_utc_offset(&local), 80.0, true, false);
                        let tz_offset = local.offset().fix().local_minus_utc();
                        widgets::cell_colored(
                            ui,
                            &diff_label(tz_offset - local_offset),
                            90.0,
                            true,
                            false,
                            if tz_offset == local_offset {
                                theme::SHADOW
                            } else {
                                theme::TEXT
                            },
                        );
                    }
                    Err(_) => {
                        widgets::cell_colored(
                            ui,
                            &format!("invalid zone: {tz_name}"),
                            100.0 + 105.0 + 80.0 + 90.0 + 16.0,
                            false,
                            false,
                            theme::ALERT_BG,
                        );
                    }
                }
                if widgets::icon_button(ui, IconKind::Delete, true, "Unpin city").clicked() {
                    deletions.push(index);
                }
            });
        }
    });
    for index in deletions.into_iter().rev() {
        if index < config.world_clocks.len() {
            config.world_clocks.remove(index);
        }
    }
}

/// Now shifted by the scrubber.
fn preview_time(now: &DateTime<Local>, scrub_hours: f64) -> DateTime<Local> {
    let seconds = (scrub_hours * 3600.0).round() as i64;
    *now + chrono::Duration::seconds(seconds)
}

/// `+05:30` style label from a difference in seconds.
fn diff_label(diff_seconds: i32) -> String {
    if diff_seconds == 0 {
        return "same".to_string();
    }
    let sign = if diff_seconds < 0 { '-' } else { '+' };
    let abs = diff_seconds.unsigned_abs();
    format!("{sign}{}:{:02}", abs / 3600, (abs % 3600) / 60)
}

fn city_display_name(tz_name: &str) -> String {
    CITIES
        .iter()
        .find(|city| city.tz == tz_name)
        .map(|city| city.name.to_string())
        .unwrap_or_else(|| tz_name.to_string())
}

fn push_city(config: &mut Config, tz: &str) {
    if !config.world_clocks.iter().any(|existing| existing == tz) {
        config.world_clocks.push(tz.to_string());
    }
}

fn add_first_match(state: &mut WorldState, config: &mut Config) {
    if let Some(city) = suggestions(&state.search, 1).first() {
        push_city(config, city.tz);
        state.search.clear();
    }
}

/// Up to `limit` cities matching the query, best matches first.
fn suggestions(query: &str, limit: usize) -> Vec<&'static CityEntry> {
    let normalized = crate::cities::normalize(query);
    if normalized.is_empty() {
        return Vec::new();
    }
    let mut exact: Vec<&'static CityEntry> = Vec::new();
    let mut prefix: Vec<&'static CityEntry> = Vec::new();
    let mut contains: Vec<&'static CityEntry> = Vec::new();
    for city in CITIES {
        let name = city.name.to_lowercase();
        let alias_hit = city.aliases.iter().any(|alias| alias.contains(&normalized));
        if name == normalized || city.aliases.contains(&normalized.as_str()) {
            exact.push(city);
        } else if name.starts_with(&normalized) {
            prefix.push(city);
        } else if name.contains(&normalized) || alias_hit {
            contains.push(city);
        }
    }
    exact
        .into_iter()
        .chain(prefix)
        .chain(contains)
        .take(limit)
        .collect()
}

/// Resolve a query for tests and the picker.
pub fn resolve(query: &str) -> Option<&'static CityEntry> {
    lookup_city(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_labels() {
        assert_eq!(diff_label(0), "same");
        assert_eq!(diff_label(5 * 3600 + 30 * 60), "+5:30");
        assert_eq!(diff_label(-4 * 3600), "-4:00");
        assert_eq!(diff_label(-(3 * 3600 + 30 * 60)), "-3:30");
    }

    #[test]
    fn preview_time_scrubs_both_directions() {
        let now = Local::now();
        let plus = preview_time(&now, 2.0);
        let minus = preview_time(&now, -2.0);
        assert_eq!((plus - now).num_hours(), 2);
        assert_eq!((minus - now).num_hours(), -2);
        assert_eq!(preview_time(&now, 0.0), now);
        assert_eq!(preview_time(&now, 1.5), now + chrono::Duration::minutes(90));
    }

    #[test]
    fn suggestions_rank_exact_matches_first() {
        let matches = suggestions("tokyo", 5);
        assert_eq!(matches.first().map(|city| city.name), Some("Tokyo"));
        let matches = suggestions("nyc", 5);
        assert_eq!(matches.first().map(|city| city.name), Some("New York"));
        assert!(suggestions("", 5).is_empty());
    }

    #[test]
    fn pushing_cities_deduplicates() {
        let mut config = Config::default();
        config.world_clocks.clear();
        push_city(&mut config, "Asia/Tokyo");
        push_city(&mut config, "Asia/Tokyo");
        assert_eq!(config.world_clocks, vec!["Asia/Tokyo".to_string()]);
    }

    #[test]
    fn resolve_uses_the_alias_table() {
        assert_eq!(resolve("dubai").map(|city| city.name), Some("Dubai"));
        assert_eq!(resolve("atlantis"), None);
    }
}
