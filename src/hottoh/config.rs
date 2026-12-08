use config::{Config, ConfigError, File, FileFormat};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use utoipa::ToSchema;

/// Default port of the HTTP API and of the web interface
pub const DEFAULT_HTTP_PORT: u16 = 3000;
/// Default TCP port of the HottoH Wi-Fi module
pub const DEFAULT_STOVE_PORT: u16 = 5001;

/// Configuration for logging
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct LogConfig {
    /// Log level (trace, debug, info, warn, error), optionally followed by per-module levels:
    /// `debug, actix_server = info`
    pub level: String,
    /// Directory where log files (and the alarm history) are stored
    pub directory: String,
    /// Rotated log files kept (compressed ones when `compress` is set)
    pub max_log_files: usize,
    /// Gzip the rotated log files
    pub compress: bool,
    /// The log file is also rotated when it grows beyond this size
    pub max_file_size_mb: u64,
    /// Interval of the statistics line in the log, in seconds (0 = disabled)
    pub stats_interval_s: u64,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: "info".into(),
            directory: default_log_directory(),
            max_log_files: 7,
            compress: false,
            max_file_size_mb: 100,
            stats_interval_s: 3600,
        }
    }
}

/// Log directory when none is configured: the usual place for application data of the system
/// (`%LOCALAPPDATA%\hottoh_api\logs`, `~/Library/Logs/hottoh_api`,
/// `~/.local/state/hottoh_api/logs`), `logs` in the working directory otherwise
pub fn default_log_directory() -> String {
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let directory = if cfg!(windows) {
        env("LOCALAPPDATA").map(|d| d.join("hottoh_api").join("logs"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library").join("Logs").join("hottoh_api"))
    } else {
        env("XDG_STATE_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".local").join("state")))
            .map(|d| d.join("hottoh_api").join("logs"))
    };
    directory
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|| "logs".into())
}

/// Configuration for the stove connection
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct StoveConfig {
    /// IP address or host name of the Wi-Fi module; empty or `auto` to search the local network
    pub ip: String,
    /// TCP port of the stove
    pub port: u16,
    /// Pause between two polling cycles (INF + DAT 0/1/2), in milliseconds
    pub poll_interval_ms: u64,
}

impl Default for StoveConfig {
    fn default() -> Self {
        Self {
            ip: String::new(),
            port: DEFAULT_STOVE_PORT,
            poll_interval_ms: 1000,
        }
    }
}

impl StoveConfig {
    /// `host:port` of the configured stove, `None` when it must be searched on the network
    pub fn fixed_address(&self) -> Option<String> {
        let ip = self.ip.trim();
        (!ip.is_empty() && !ip.eq_ignore_ascii_case("auto"))
            .then(|| format!("{}:{}", ip, self.port))
    }
}

/// Configuration for the HTTP API
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct HttpApiConfig {
    /// IP address to bind the HTTP server (this computer only by default)
    pub ip: String,
    /// Port to bind the HTTP server
    pub port: u16,
    /// Allows `POST /api/features` (and the switches of the web interface) to change the
    /// `[features]` and save them to the configuration file (default: only without
    /// configuration file)
    pub edit_features: Option<bool>,
}

impl Default for HttpApiConfig {
    fn default() -> Self {
        Self {
            ip: "127.0.0.1".into(),
            port: DEFAULT_HTTP_PORT,
            edit_features: None,
        }
    }
}

/// Configuration of the web interface
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WebUiConfig {
    /// Serves the web interface
    pub enabled: bool,
    /// Address of the web interface, the `[http_api]` one when left out
    pub ip: Option<String>,
    /// Port of the web interface, the `[http_api]` one when left out. On another port, the API is
    /// served there too, so that the interface stays on the same origin as the API.
    pub port: Option<u16>,
    /// Opens the interface in the default browser at startup (default: only without
    /// configuration file)
    pub open_browser: Option<bool>,
}

impl Default for WebUiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ip: None,
            port: None,
            open_browser: None,
        }
    }
}

impl WebUiConfig {
    /// Address of a separate web interface server, or `None` when it is disabled or shares the
    /// address of the API
    pub fn separate_address(&self, api: &HttpApiConfig) -> Option<String> {
        let ip = self.ip.as_deref().unwrap_or(&api.ip);
        let port = self.port.unwrap_or(api.port);
        (self.enabled && (ip != api.ip || port != api.port)).then(|| format!("{}:{}", ip, port))
    }
}

/// Optional features of the Wi-Fi module. Reads without side effect are enabled by default;
/// anything that exposes a secret, changes the module setup, deletes data or restarts the module
/// must be enabled explicitly. A disabled feature answers HTTP 403.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(default)]
pub struct FeaturesConfig {
    /// `GET /api/chrono/schedule`: weekly chrono schedule
    pub chrono_schedule_read: bool,
    /// `POST /api/chrono/schedule`: replaces days of the weekly schedule
    pub chrono_schedule_write: bool,
    /// `GET /api/clock`: module and stove clocks
    pub clock_read: bool,
    /// `POST /api/clock`: sets the module and stove clocks
    pub clock_write: bool,
    /// `GET /api/timezone`: time zone of the module
    pub timezone_read: bool,
    /// `POST /api/timezone`: changes the time zone (and sets the stove clock)
    pub timezone_write: bool,
    /// `GET /api/datalog/info` and `GET /api/datalog`: history recorded by the module
    pub datalog_read: bool,
    /// `POST /api/datalog/clear`: deletes the whole history
    pub datalog_clear: bool,
    /// `GET /api/pin`: security PIN of the cloud relay, as set by the owner in AppFire
    pub pin_read: bool,
    /// `POST /api/pin`: changes that PIN (AppFire in cloud mode must be paired again)
    pub pin_write: bool,
    /// `POST /api/module/restart`: restarts the Wi-Fi module
    pub module_restart: bool,
    /// `GET /api/wifi/scan`: networks seen by the module. The stove link is suspended for a few
    /// seconds, and the firmware may misreport (or crash on) WPA3 networks
    pub wifi_scan: bool,
    /// `GET /api/cloud`: HottoH relay and 4-noks cloud servers configured in the module
    pub cloud_read: bool,
    /// `GET /api/firmware`: asks update.hottoh.it whether a newer module firmware exists
    pub firmware_update_check: bool,
    /// Fan speeds: `index_fan_N_set_max + 1` is the AUTO mode of the stove and can be set
    /// (experimental, seen on an Edilkamin board: speeds 0 to 4, AUTO = 5)
    pub fan_auto: bool,
    /// Fan speeds shown from 1 (0 to 4 shown as 1 to 5) in the web interface and Home Assistant;
    /// the values sent to the stove do not change
    pub fan_speed_from_one: bool,
}

impl Default for FeaturesConfig {
    fn default() -> Self {
        Self {
            chrono_schedule_read: true,
            chrono_schedule_write: true,
            clock_read: true,
            clock_write: false,
            timezone_read: true,
            timezone_write: false,
            datalog_read: true,
            datalog_clear: false,
            pin_read: true,
            pin_write: false,
            module_restart: false,
            wifi_scan: false,
            cloud_read: true,
            firmware_update_check: true,
            fan_auto: false,
            fan_speed_from_one: false,
        }
    }
}

impl FeaturesConfig {
    /// Every feature with its current value, in the order of the configuration file
    pub fn entries(&self) -> [(&'static str, bool); 16] {
        [
            ("chrono_schedule_read", self.chrono_schedule_read),
            ("chrono_schedule_write", self.chrono_schedule_write),
            ("clock_read", self.clock_read),
            ("clock_write", self.clock_write),
            ("timezone_read", self.timezone_read),
            ("timezone_write", self.timezone_write),
            ("datalog_read", self.datalog_read),
            ("datalog_clear", self.datalog_clear),
            ("pin_read", self.pin_read),
            ("pin_write", self.pin_write),
            ("module_restart", self.module_restart),
            ("wifi_scan", self.wifi_scan),
            ("cloud_read", self.cloud_read),
            ("firmware_update_check", self.firmware_update_check),
            ("fan_auto", self.fan_auto),
            ("fan_speed_from_one", self.fan_speed_from_one),
        ]
    }

    /// Names of the enabled features, for the startup log
    pub fn enabled(&self) -> Vec<&'static str> {
        self.entries()
            .into_iter()
            .filter_map(|(name, enabled)| enabled.then_some(name))
            .collect()
    }

    /// Setting of a feature by its name
    pub fn field_mut(&mut self, name: &str) -> Option<&mut bool> {
        Some(match name {
            "chrono_schedule_read" => &mut self.chrono_schedule_read,
            "chrono_schedule_write" => &mut self.chrono_schedule_write,
            "clock_read" => &mut self.clock_read,
            "clock_write" => &mut self.clock_write,
            "timezone_read" => &mut self.timezone_read,
            "timezone_write" => &mut self.timezone_write,
            "datalog_read" => &mut self.datalog_read,
            "datalog_clear" => &mut self.datalog_clear,
            "pin_read" => &mut self.pin_read,
            "pin_write" => &mut self.pin_write,
            "module_restart" => &mut self.module_restart,
            "wifi_scan" => &mut self.wifi_scan,
            "cloud_read" => &mut self.cloud_read,
            "firmware_update_check" => &mut self.firmware_update_check,
            "fan_auto" => &mut self.fan_auto,
            "fan_speed_from_one" => &mut self.fan_speed_from_one,
            _ => return None,
        })
    }
}

/// Highest set point limit accepted in `[thermostat]`, °C
pub const SET_POINT_LIMIT_MAX: f32 = 99.0;

/// Limits of the room and chrono program set points (`[thermostat]`), narrower than the range
/// reported by the stove (often 5 to 55 °C). Left out: the stove range.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, ToSchema)]
#[serde(default)]
pub struct ThermostatConfig {
    /// Lowest set point, °C
    pub set_point_min: Option<f32>,
    /// Highest set point, °C
    pub set_point_max: Option<f32>,
}

impl ThermostatConfig {
    /// Checks the limits: each one from 0 to `SET_POINT_LIMIT_MAX` °C, the minimum below the
    /// maximum
    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("set_point_min", self.set_point_min),
            ("set_point_max", self.set_point_max),
        ] {
            if let Some(value) = value
                && !(value.is_finite() && (0.0..=SET_POINT_LIMIT_MAX).contains(&value))
            {
                return Err(format!(
                    "{} must be between 0 and {} °C (got {})",
                    name, SET_POINT_LIMIT_MAX, value
                ));
            }
        }
        if let (Some(min), Some(max)) = (self.set_point_min, self.set_point_max)
            && min >= max
        {
            return Err(format!(
                "set_point_min ({}) must be below set_point_max ({})",
                min, max
            ));
        }
        Ok(())
    }

    /// Range of a set point, °C: the stove range narrowed by the configured limits. When they do
    /// not overlap, the stove range wins.
    pub fn limit(&self, (stove_min, stove_max): (f32, f32)) -> (f32, f32) {
        let min = self.set_point_min.map_or(stove_min, |m| m.max(stove_min));
        let max = self.set_point_max.map_or(stove_max, |m| m.min(stove_max));
        if min <= max {
            (min, max)
        } else {
            (stove_min, stove_max)
        }
    }
}

/// Name given to a stove state code in `[alarm_labels]`, with an optional advice
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct AlarmLabel {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advice: Option<String>,
}

/// Parses `[alarm_labels]`: `<code> = <label>` or `<code> = <label> | <advice>`, the code being
/// the raw stove state (`state_raw`)
pub fn parse_alarm_labels(
    section: &HashMap<String, String>,
) -> Result<BTreeMap<u16, AlarmLabel>, String> {
    let mut labels = BTreeMap::new();
    for (key, value) in section {
        let code: u16 = key
            .trim()
            .parse()
            .map_err(|_| format!("'{}' is not a state code (0 to 65535)", key))?;
        let (label, advice) = match value.split_once('|') {
            Some((label, advice)) => (label.trim(), Some(advice.trim())),
            None => (value.trim(), None),
        };
        if label.is_empty() {
            return Err(format!("empty label for code {}", code));
        }
        labels.insert(
            code,
            AlarmLabel {
                label: label.to_string(),
                advice: advice.filter(|a| !a.is_empty()).map(str::to_string),
            },
        );
    }
    Ok(labels)
}

/// Main application configuration
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub stove: StoveConfig,
    pub http_api: HttpApiConfig,
    pub web_ui: WebUiConfig,
    pub log: LogConfig,
    pub features: FeaturesConfig,
    pub thermostat: ThermostatConfig,
    /// Names of stove state codes (`[alarm_labels]`), raw: see `parse_alarm_labels`
    pub alarm_labels: HashMap<String, String>,
    /// Configuration file read, `None` when running without one (every setting by default)
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl AppConfig {
    /// Started without configuration file: someone ran the program directly
    pub fn is_desktop(&self) -> bool {
        self.file.is_none()
    }
}

/// Loads the configuration: the given INI file, otherwise `config.ini` in the working directory
/// or next to the program. Without any, every setting keeps its default value.
pub fn load_config(config_path: Option<&str>) -> Result<AppConfig, ConfigError> {
    let file = match config_path {
        Some(path) => Some(PathBuf::from(path)),
        None => default_config_file(),
    };
    let mut builder = Config::builder();
    if let Some(path) = &file {
        builder = builder.add_source(File::new(&path.to_string_lossy(), FileFormat::Ini));
    }
    let mut config: AppConfig = builder.build()?.try_deserialize()?;
    config.file = file;
    Ok(config)
}

fn default_config_file() -> Option<PathBuf> {
    let beside_program = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.ini")));
    [Some(PathBuf::from("config.ini")), beside_program]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_settings_have_defaults() {
        let ini = "[stove]\nip = 192.168.1.100\nport = 5001\n\
                   [http_api]\nip = 0.0.0.0\nport = 80\n\
                   [log]\nlevel = debug, actix_server = info\ndirectory = logs\nmax_log_files = 7\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        assert_eq!(config.stove.poll_interval_ms, 1000);
        assert_eq!(config.log.level, "debug, actix_server = info");
        assert!(!config.log.compress);
        assert_eq!(config.log.max_file_size_mb, 100);
        assert_eq!(config.log.stats_interval_s, 3600);
        assert_eq!(config.features, FeaturesConfig::default());
        assert!(config.features.pin_read && !config.features.pin_write);
        assert_eq!(config.web_ui, WebUiConfig::default());
        assert_eq!(config.web_ui.separate_address(&config.http_api), None);
    }

    #[test]
    fn thermostat_limits_narrow_the_stove_range() {
        let ini = "[thermostat]\nset_point_min = 15\nset_point_max = 24.5\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        let thermostat = config.thermostat;
        assert_eq!(thermostat.set_point_min, Some(15.0));
        assert_eq!(thermostat.set_point_max, Some(24.5));
        assert!(thermostat.validate().is_ok());
        assert_eq!(thermostat.limit((5.0, 55.0)), (15.0, 24.5));
        // Never wider than the stove
        assert_eq!(thermostat.limit((18.0, 22.0)), (18.0, 22.0));
        // No overlap: the stove range
        assert_eq!(thermostat.limit((26.0, 30.0)), (26.0, 30.0));
        // Not set: the stove range
        assert_eq!(ThermostatConfig::default().limit((5.0, 55.0)), (5.0, 55.0));

        let only_max = ThermostatConfig {
            set_point_max: Some(26.0),
            ..ThermostatConfig::default()
        };
        assert_eq!(only_max.limit((5.0, 55.0)), (5.0, 26.0));

        let reversed = ThermostatConfig {
            set_point_min: Some(25.0),
            set_point_max: Some(20.0),
        };
        assert!(reversed.validate().is_err());
        let too_high = ThermostatConfig {
            set_point_max: Some(150.0),
            ..ThermostatConfig::default()
        };
        assert!(too_high.validate().is_err());
        let nan = ThermostatConfig {
            set_point_min: Some(f32::NAN),
            ..ThermostatConfig::default()
        };
        assert!(nan.validate().is_err());
    }

    #[test]
    fn alarm_labels_are_read() {
        let ini = "[alarm_labels]\n58 = Pressostat | Vérifier le couvercle du réservoir\n\
                   61 = Plus de granulés\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        let labels = parse_alarm_labels(&config.alarm_labels).unwrap();
        assert_eq!(labels[&58].label, "Pressostat");
        assert_eq!(
            labels[&58].advice.as_deref(),
            Some("Vérifier le couvercle du réservoir")
        );
        assert_eq!(labels[&61].label, "Plus de granulés");
        assert_eq!(labels[&61].advice, None);
        assert!(
            parse_alarm_labels(&AppConfig::default().alarm_labels)
                .unwrap()
                .is_empty()
        );

        let bad = HashMap::from([("door".to_string(), "Door".to_string())]);
        assert!(parse_alarm_labels(&bad).is_err());
        let empty = HashMap::from([("58".to_string(), " | advice".to_string())]);
        assert!(parse_alarm_labels(&empty).is_err());
    }

    #[test]
    fn web_ui_can_have_its_own_port_or_be_disabled() {
        let api = HttpApiConfig {
            ip: "0.0.0.0".into(),
            port: 3000,
            ..HttpApiConfig::default()
        };
        let on = |ip: Option<&str>, port| WebUiConfig {
            ip: ip.map(str::to_string),
            port,
            ..WebUiConfig::default()
        };
        assert_eq!(on(None, Some(3000)).separate_address(&api), None);
        assert_eq!(on(Some("0.0.0.0"), None).separate_address(&api), None);
        assert_eq!(
            on(None, Some(8080)).separate_address(&api).as_deref(),
            Some("0.0.0.0:8080")
        );
        assert_eq!(
            on(Some("127.0.0.1"), None)
                .separate_address(&api)
                .as_deref(),
            Some("127.0.0.1:3000")
        );
        let off = WebUiConfig {
            enabled: false,
            ..on(None, Some(8080))
        };
        assert_eq!(off.separate_address(&api), None);

        let ini = "[stove]\nip = 192.168.1.100\nport = 5001\n\
                   [http_api]\nip = 0.0.0.0\nport = 80\n\
                   [web_ui]\nenabled = false\nport = 8080\n\
                   [log]\nlevel = info\ndirectory = logs\nmax_log_files = 7\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        assert!(!config.web_ui.enabled);
        assert_eq!(config.web_ui.port, Some(8080));
    }

    #[test]
    fn features_can_be_enabled_one_by_one() {
        let ini = "[stove]\nip = 192.168.1.100\nport = 5001\n\
                   [http_api]\nip = 0.0.0.0\nport = 80\n\
                   [log]\nlevel = info\ndirectory = logs\nmax_log_files = 7\n\
                   [features]\nclock_write = true\nchrono_schedule_write = false\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        assert!(config.features.clock_write);
        assert!(!config.features.chrono_schedule_write);
        assert!(config.features.datalog_read);
        assert!(!config.features.enabled().contains(&"pin_write"));

        let mut features = FeaturesConfig::default();
        for (name, value) in FeaturesConfig::default().entries() {
            let field = features.field_mut(name).unwrap();
            assert_eq!(*field, value, "{}", name);
            *field = !value;
        }
        assert!(features.entries().iter().all(|(name, value)| {
            FeaturesConfig::default()
                .entries()
                .contains(&(name, !value))
        }));
        assert!(features.field_mut("coffee").is_none());
    }

    #[test]
    fn everything_has_a_default_without_file() {
        let config: AppConfig = Config::builder()
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        assert_eq!(config.stove.fixed_address(), None);
        assert_eq!(config.stove.port, 5001);
        assert_eq!(
            (config.http_api.ip.as_str(), config.http_api.port),
            ("127.0.0.1", 3000)
        );
        assert!(config.web_ui.enabled && config.web_ui.open_browser.is_none());
        assert!(config.http_api.edit_features.is_none());
        assert_eq!(config.log.level, "info");
        assert!(!config.log.directory.is_empty());

        let ini = "[stove]\nip = auto\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        assert_eq!(config.stove.fixed_address(), None);
        let ini = "[stove]\nip = 192.168.1.150\n";
        let config: AppConfig = Config::builder()
            .add_source(File::from_str(ini, FileFormat::Ini))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();
        assert_eq!(
            config.stove.fixed_address().as_deref(),
            Some("192.168.1.150:5001")
        );
    }
}
