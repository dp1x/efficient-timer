//! Persisted user configuration with atomic write-and-rename saving.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Minimum accepted window axis, in logical points.
const MIN_WINDOW_AXIS: f32 = 320.0;
/// Maximum accepted window axis, in logical points.
const MAX_WINDOW_AXIS: f32 = 16384.0;

/// Distinguishes concurrent saves inside one process; the process id already
/// distinguishes them across processes.
static SAVE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Display precision for clocks and time fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Precision {
    /// `HH:MM`
    HoursMinutes,
    /// `HH:MM:SS`
    #[default]
    HoursMinutesSeconds,
    /// `HH:MM:SS.mmm`
    HoursMinutesSecondsMillis,
}

impl Precision {
    pub const ALL: [Precision; 3] = [
        Precision::HoursMinutes,
        Precision::HoursMinutesSeconds,
        Precision::HoursMinutesSecondsMillis,
    ];

    /// Short human label.
    pub fn label(self) -> &'static str {
        match self {
            Precision::HoursMinutes => "HH:MM",
            Precision::HoursMinutesSeconds => "HH:MM:SS",
            Precision::HoursMinutesSecondsMillis => "HH:MM:SS.mmm",
        }
    }

    /// Description used in settings.
    pub fn description(self) -> &'static str {
        match self {
            Precision::HoursMinutes => "Hours & minutes",
            Precision::HoursMinutesSeconds => "Hours, minutes & seconds",
            Precision::HoursMinutesSecondsMillis => "Milliseconds",
        }
    }

    /// Whether this precision includes sub-second digits.
    pub fn has_millis(self) -> bool {
        self == Precision::HoursMinutesSecondsMillis
    }
}

/// How (and whether) the NTP clock correction runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NtpMode {
    /// No network traffic; local system clock only.
    Off,
    /// Sync on the user-configured interval.
    SemiAutomatic,
    /// Adaptive background polling: startup sync, periodic refresh, sleep-wake resync.
    #[default]
    Automatic,
}

impl NtpMode {
    pub const ALL: [NtpMode; 3] = [NtpMode::Off, NtpMode::SemiAutomatic, NtpMode::Automatic];

    pub fn label(self) -> &'static str {
        match self {
            NtpMode::Off => "Off",
            NtpMode::SemiAutomatic => "Semi-Automatic",
            NtpMode::Automatic => "Automatic",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            NtpMode::Off => "Local system clock only, no network traffic",
            NtpMode::SemiAutomatic => "Sync every custom interval you choose",
            NtpMode::Automatic => "Adaptive polling, resync after sleep/wake",
        }
    }
}

/// Which NTP server endpoint to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NtpServerChoice {
    /// `time.cloudflare.com` - anycast, lowest latency.
    #[default]
    Cloudflare,
    /// `ntp.netnod.se` - European Stratum 1, privacy-respecting.
    Netnod,
    /// User-provided `hostname`, `hostname:port` or IP.
    Custom,
}

impl NtpServerChoice {
    pub const ALL: [NtpServerChoice; 3] = [
        NtpServerChoice::Cloudflare,
        NtpServerChoice::Netnod,
        NtpServerChoice::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NtpServerChoice::Cloudflare => "Cloudflare Time",
            NtpServerChoice::Netnod => "Netnod",
            NtpServerChoice::Custom => "Custom server",
        }
    }

    /// Hardcoded host for the presets.
    pub fn preset_host(self) -> Option<&'static str> {
        match self {
            NtpServerChoice::Cloudflare => Some("time.cloudflare.com"),
            NtpServerChoice::Netnod => Some("ntp.netnod.se"),
            NtpServerChoice::Custom => None,
        }
    }
}

/// NTP synchronization settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NtpConfig {
    pub mode: NtpMode,
    /// Interval for semi-automatic mode, in minutes.
    pub semi_interval_minutes: u64,
    /// Base interval for automatic mode, in minutes (backs off on failure).
    pub auto_interval_minutes: u64,
    pub server: NtpServerChoice,
    /// Custom endpoint: `hostname`, `hostname:port` or IP.
    pub custom_server: String,
}

impl Default for NtpConfig {
    fn default() -> Self {
        Self {
            mode: NtpMode::Automatic,
            semi_interval_minutes: 30,
            auto_interval_minutes: 15,
            server: NtpServerChoice::Cloudflare,
            custom_server: String::new(),
        }
    }
}

impl NtpConfig {
    /// Effective server specification string, validating the custom endpoint.
    pub fn server_spec(&self) -> Result<(String, u16), String> {
        if let Some(host) = self.server.preset_host() {
            return Ok((host.to_string(), crate::ntp::client::DEFAULT_NTP_PORT));
        }
        crate::ntp::client::parse_server_spec(&self.custom_server)
            .map(|spec| (spec.host, spec.port))
            .map_err(|err| err.to_string())
    }
}

/// A persisted alarm definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmConfig {
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    /// Monday-first repeat days; all false means "next occurrence, once".
    #[serde(default)]
    pub days: [bool; 7],
    #[serde(default)]
    pub sound: Option<String>,
    #[serde(default = "default_snooze")]
    pub snooze_minutes: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_snooze() -> u32 {
    5
}

fn default_true() -> bool {
    true
}

impl AlarmConfig {
    /// Convert to the daemon's alarm specification.
    pub fn to_spec(&self) -> crate::daemon::AlarmSpec {
        crate::daemon::AlarmSpec {
            hour: self.hour.min(23),
            minute: self.minute.min(59),
            label: self.label.clone(),
            days: self.days,
            sound: self.sound.as_ref().map(std::path::PathBuf::from),
            snooze_minutes: self.snooze_minutes.clamp(1, 60),
            enabled: self.enabled,
        }
    }
}

/// Everything persisted between sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub display_precision: Precision,
    pub ntp: NtpConfig,
    pub alarms: Vec<AlarmConfig>,
    /// Pinned world-clock timezones (IANA names).
    pub world_clocks: Vec<String>,
    /// Last size of the main window, in logical points.
    pub window_size: Option<[f32; 2]>,
    /// Use the native OS window frame instead of the classic custom chrome.
    pub native_frame: bool,
    /// Start hidden in the tray instead of showing the main window.
    #[serde(default)]
    pub start_minimized: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            display_precision: Precision::HoursMinutesSeconds,
            ntp: NtpConfig::default(),
            alarms: Vec::new(),
            world_clocks: vec![
                "America/New_York".to_string(),
                "Europe/London".to_string(),
                "Asia/Tokyo".to_string(),
            ],
            window_size: None,
            native_frame: false,
            start_minimized: false,
        }
    }
}

/// Reject unusable window sizes and clamp plausible ones to a sane range.
fn sanitize_window_size([width, height]: [f32; 2]) -> Option<[f32; 2]> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some([
        width.clamp(MIN_WINDOW_AXIS, MAX_WINDOW_AXIS),
        height.clamp(MIN_WINDOW_AXIS, MAX_WINDOW_AXIS),
    ])
}

impl Config {
    /// Load from disk. Missing files yield defaults; corrupt files yield defaults
    /// plus a human-readable warning (never a crash).
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(mut config) => {
                    config.window_size = config.window_size.and_then(sanitize_window_size);
                    (config, None)
                }
                Err(err) => (
                    Config::default(),
                    Some(format!("Config parse error ({err}); defaults loaded")),
                ),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
            Err(err) => (
                Config::default(),
                Some(format!("Config read error ({err}); defaults loaded")),
            ),
        }
    }

    /// Serialize the config as pretty TOML.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Atomically persist the config: write a sibling temp file, fsync, rename.
    pub fn save_atomic(&self, path: &Path) -> std::io::Result<()> {
        let parent = path.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "config path has no parent",
            )
        })?;
        std::fs::create_dir_all(parent)?;
        let text = self
            .to_toml()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        // The pid keeps concurrent processes apart and the sequence keeps
        // concurrent saves inside this process apart, so a reader can never
        // observe a partially written temp file.
        let sequence = SAVE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(
            "{}.{}.{}.tmp",
            path.file_name()
                .map(|name| name.to_string_lossy())
                .unwrap_or_default(),
            std::process::id(),
            sequence
        ));
        let result = write_and_rename(&tmp, path, text.as_bytes());
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }
}

/// Write `bytes` to `tmp`, flush them to disk, then atomically rename onto `path`.
fn write_and_rename(tmp: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips_through_toml() {
        let config = Config::default();
        let text = config.to_toml().expect("default config must serialize");
        let parsed: Config = toml::from_str(&text).expect("serialized config must parse");
        assert_eq!(config, parsed);
    }

    #[test]
    fn partial_config_uses_defaults() {
        let parsed: Config = toml::from_str("display_precision = \"hours-minutes\"\n")
            .expect("partial config must parse");
        assert_eq!(parsed.display_precision, Precision::HoursMinutes);
        assert_eq!(parsed.ntp, NtpConfig::default());
        assert!(parsed.alarms.is_empty());
    }

    #[test]
    fn load_missing_file_returns_defaults_without_warning() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (config, warning) = Config::load(&dir.path().join("missing.toml"));
        assert_eq!(config, Config::default());
        assert!(warning.is_none());
    }

    #[test]
    fn load_corrupt_file_returns_defaults_with_warning() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "this is not toml [[[").expect("write corrupt config");
        let (config, warning) = Config::load(&path);
        assert_eq!(config, Config::default());
        assert!(warning.is_some());
    }

    #[test]
    fn save_atomic_creates_parents_and_replaces_existing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("nested").join("config.toml");
        let mut config = Config::default();
        config.save_atomic(&path).expect("first save");
        config.world_clocks.push("Asia/Dubai".to_string());
        config.save_atomic(&path).expect("second save");
        let (reloaded, warning) = Config::load(&path);
        assert!(warning.is_none());
        assert_eq!(reloaded, config);
        let leftovers = std::fs::read_dir(path.parent().expect("parent"))
            .expect("read config dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0, "temp files must not survive a save");
    }

    #[test]
    fn config_round_trips_with_every_field_set() {
        let config = Config {
            display_precision: Precision::HoursMinutesSecondsMillis,
            ntp: NtpConfig {
                mode: NtpMode::SemiAutomatic,
                semi_interval_minutes: 7,
                auto_interval_minutes: 11,
                server: NtpServerChoice::Custom,
                custom_server: "192.0.2.10:1123".into(),
            },
            alarms: vec![AlarmConfig {
                hour: 6,
                minute: 45,
                label: "Wake".into(),
                days: [true, false, true, false, true, false, true],
                sound: Some("C:/sounds/bell.wav".into()),
                snooze_minutes: 9,
                enabled: false,
            }],
            world_clocks: vec!["Asia/Dubai".into(), "America/New_York".into()],
            window_size: Some([1024.0, 768.0]),
            native_frame: true,
            start_minimized: true,
        };
        let text = config.to_toml().expect("full config must serialize");
        let parsed: Config = toml::from_str(&text).expect("full config must parse");
        assert_eq!(config, parsed);
    }

    #[test]
    fn concurrent_atomic_saves_never_expose_a_partial_file() {
        use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
        use std::sync::Arc;

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        let a = Config {
            display_precision: Precision::HoursMinutes,
            world_clocks: vec!["Europe/London".into()],
            ..Config::default()
        };
        let b = Config {
            display_precision: Precision::HoursMinutesSecondsMillis,
            start_minimized: true,
            world_clocks: (0..64).map(|index| format!("Zone/{index}")).collect(),
            ..Config::default()
        };
        a.save_atomic(&path).expect("seed save");

        std::thread::scope(|scope| {
            let writers: Vec<_> = [a.clone(), b.clone()]
                .into_iter()
                .map(|config| {
                    let path = path.clone();
                    scope.spawn(move || {
                        for _ in 0..200 {
                            config.save_atomic(&path).expect("concurrent save");
                        }
                    })
                })
                .collect();

            let done = Arc::new(AtomicBool::new(false));
            let reader_done = Arc::clone(&done);
            let reader_path = path.clone();
            let expected_a = a.clone();
            let expected_b = b.clone();
            let reader = scope.spawn(move || {
                let mut reads = 0_u32;
                while !reader_done.load(AtomicOrdering::Relaxed) {
                    let (config, warning) = Config::load(&reader_path);
                    assert!(warning.is_none(), "partial config exposed: {warning:?}");
                    assert!(config == expected_a || config == expected_b);
                    reads += 1;
                }
                assert!(reads > 0, "reader must observe at least one complete file");
            });

            for writer in writers {
                writer.join().expect("writer thread");
            }
            done.store(true, AtomicOrdering::Relaxed);
            reader.join().expect("reader thread");
        });
    }

    #[test]
    fn save_atomic_reports_error_when_parent_is_a_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").expect("write blocker");
        assert!(Config::default()
            .save_atomic(&blocker.join("config.toml"))
            .is_err());
    }

    #[test]
    fn unknown_toml_fields_are_ignored() {
        let parsed: Config =
            toml::from_str("future_option = true\ndisplay_precision = \"hours-minutes\"\n")
                .expect("unknown fields must not break parsing");
        assert_eq!(parsed.display_precision, Precision::HoursMinutes);
        assert_eq!(parsed.ntp, NtpConfig::default());
    }

    #[test]
    fn window_size_is_sanitized() {
        fn load_window_size(raw: &str) -> Option<[f32; 2]> {
            let dir = tempfile::tempdir().expect("temp dir");
            let path = dir.path().join("config.toml");
            std::fs::write(&path, format!("window_size = {raw}\n")).expect("write config");
            Config::load(&path).0.window_size
        }

        assert_eq!(load_window_size("[800.0, 600.0]"), Some([800.0, 600.0]));
        assert_eq!(load_window_size("[100.0, 200.0]"), Some([320.0, 320.0]));
        assert_eq!(
            load_window_size("[100000.0, 100000.0]"),
            Some([16384.0, 16384.0])
        );
        assert_eq!(load_window_size("[nan, 600.0]"), None);
        assert_eq!(load_window_size("[inf, 600.0]"), None);
        assert_eq!(load_window_size("[-5.0, 600.0]"), None);
        assert_eq!(load_window_size("[0.0, 600.0]"), None);
    }

    #[test]
    fn alarm_config_to_spec_clamps_values() {
        let alarm = AlarmConfig {
            hour: 99,
            minute: 99,
            label: "late".into(),
            days: [true; 7],
            sound: Some("C:/sounds/bell.wav".into()),
            snooze_minutes: 999,
            enabled: false,
        };
        let spec = alarm.to_spec();
        assert_eq!(spec.hour, 23);
        assert_eq!(spec.minute, 59);
        assert_eq!(spec.snooze_minutes, 60);
        assert!(!spec.enabled);
        assert!(spec.sound.is_some());
    }

    #[test]
    fn server_spec_resolves_presets_and_validates_custom() {
        let ntp = NtpConfig::default();
        assert_eq!(
            ntp.server_spec().ok(),
            Some(("time.cloudflare.com".to_string(), 123))
        );
        let mut custom = NtpConfig {
            server: NtpServerChoice::Custom,
            custom_server: "127.0.0.1:1234".into(),
            ..NtpConfig::default()
        };
        assert_eq!(
            custom.server_spec().ok(),
            Some(("127.0.0.1".to_string(), 1234))
        );
        custom.custom_server = "not a host".into();
        assert!(custom.server_spec().is_err());
    }
}
