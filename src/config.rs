//! Persisted user configuration with atomic write-and-rename saving.

use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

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
        }
    }
}

impl Config {
    /// Load from disk. Missing files yield defaults; corrupt files yield defaults
    /// plus a human-readable warning (never a crash).
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(config) => (config, None),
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
        let tmp = path.with_extension("toml.tmp");
        {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp, path)
    }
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
        assert!(!path.with_extension("toml.tmp").exists());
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
