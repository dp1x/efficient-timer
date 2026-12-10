//! Tabbed content area.

pub mod alarms;
pub mod settings;
pub mod stopwatch;
pub mod timers;
pub mod world;

/// Top-level navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Timers,
    Alarms,
    Stopwatch,
    World,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Timers,
        Tab::Alarms,
        Tab::Stopwatch,
        Tab::World,
        Tab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Timers => "Timers",
            Tab::Alarms => "Alarms",
            Tab::Stopwatch => "Stopwatch",
            Tab::World => "World Clock",
            Tab::Settings => "Settings",
        }
    }
}

/// All per-tab input state.
#[derive(Debug, Default)]
pub struct TabsState {
    pub active: Tab,
    pub timers: timers::TimersState,
    pub alarms: alarms::AlarmsState,
    pub stopwatch: stopwatch::StopwatchState,
    pub world: world::WorldState,
    pub settings: settings::SettingsState,
}
