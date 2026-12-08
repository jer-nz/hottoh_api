//! Optional module features (`[features]`) and set point limits (`[thermostat]`), changed while
//! running from the web interface, `POST /api/features` or `POST /api/thermostat` when
//! `[http_api] edit_features` allows it, and saved to the configuration file. Only the lines of
//! the changed section are rewritten: comments, other sections and the layout of the file are
//! kept.

use crate::hottoh::config::{AlarmLabel, FeaturesConfig, ThermostatConfig};
use log::info;
use std::collections::BTreeMap as Labels;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard};

/// Section of the configuration file holding the features
const SECTION: &str = "features";
/// Section of the configuration file holding the set point limits
const THERMOSTAT_SECTION: &str = "thermostat";

/// Why a change of features was refused
#[derive(Debug, PartialEq, Eq)]
pub enum FeatureChangeError {
    /// `[http_api] edit_features` is off
    Locked,
    /// Unknown feature name
    Unknown(String),
    /// Invalid value
    Invalid(String),
    /// The configuration file could not be read or written
    Save(String),
}

/// Current features and set point limits, shared by every HTTP worker
#[derive(Debug)]
pub struct FeatureSettings {
    current: RwLock<FeaturesConfig>,
    thermostat: RwLock<ThermostatConfig>,
    /// Names of stove state codes from `[alarm_labels]`, read at startup
    alarm_labels: Labels<u16, AlarmLabel>,
    /// Configuration file the changes are saved to, `None` without file (kept in memory only)
    file: Option<PathBuf>,
    editable: bool,
}

impl FeatureSettings {
    pub fn new(
        features: FeaturesConfig,
        thermostat: ThermostatConfig,
        file: Option<PathBuf>,
        editable: bool,
    ) -> Self {
        Self {
            current: RwLock::new(features),
            thermostat: RwLock::new(thermostat),
            alarm_labels: Labels::new(),
            file,
            editable,
        }
    }

    /// Features as configured, not editable (tests)
    #[cfg(test)]
    pub fn fixed(features: FeaturesConfig) -> Self {
        Self::new(features, ThermostatConfig::default(), None, false)
    }

    /// Set point limits as configured, not editable (tests)
    #[cfg(test)]
    pub fn with_thermostat(features: FeaturesConfig, thermostat: ThermostatConfig) -> Self {
        Self::new(features, thermostat, None, false)
    }

    /// Adds the names of stove state codes (`[alarm_labels]`)
    pub fn with_alarm_labels(mut self, labels: Labels<u16, AlarmLabel>) -> Self {
        self.alarm_labels = labels;
        self
    }

    /// Names of stove state codes from `[alarm_labels]`
    pub fn alarm_labels(&self) -> &Labels<u16, AlarmLabel> {
        &self.alarm_labels
    }

    /// Current set point limits
    pub fn thermostat(&self) -> ThermostatConfig {
        *self.thermostat.read().unwrap_or_else(|p| p.into_inner())
    }

    /// Replaces the set point limits, saved to the configuration file first: when the file
    /// cannot be written, nothing changes
    pub fn update_thermostat(
        &self,
        next: ThermostatConfig,
    ) -> Result<ThermostatConfig, FeatureChangeError> {
        if !self.editable {
            return Err(FeatureChangeError::Locked);
        }
        next.validate().map_err(FeatureChangeError::Invalid)?;
        let mut current = self.thermostat.write().unwrap_or_else(|p| p.into_inner());
        if *current == next {
            return Ok(next);
        }
        if let Some(file) = &self.file {
            let error =
                |e: std::io::Error| FeatureChangeError::Save(format!("{}: {}", file.display(), e));
            let text = std::fs::read_to_string(file).map_err(error)?;
            let values = [
                ("set_point_min", next.set_point_min.map(|v| v.to_string())),
                ("set_point_max", next.set_point_max.map(|v| v.to_string())),
            ];
            write_file(file, &update_ini(&text, THERMOSTAT_SECTION, &values)).map_err(error)?;
        }
        let shown = |v: Option<f32>| v.map_or("stove".to_string(), |v| format!("{} °C", v));
        info!(
            "Set point limits changed through the API: min {}, max {}{}",
            shown(next.set_point_min),
            shown(next.set_point_max),
            self.file
                .as_ref()
                .map_or(" (not saved: no configuration file)".into(), |f| format!(
                    ", saved to {}",
                    f.display()
                ))
        );
        *current = next;
        Ok(next)
    }

    fn read(&self) -> RwLockReadGuard<'_, FeaturesConfig> {
        self.current.read().unwrap_or_else(|p| p.into_inner())
    }

    /// Copy of the current features
    pub fn get(&self) -> FeaturesConfig {
        self.read().clone()
    }

    pub fn editable(&self) -> bool {
        self.editable
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Applies the changes and saves them to the configuration file first: when the file cannot
    /// be written, nothing changes. Returns the new features.
    pub fn update(
        &self,
        changes: &BTreeMap<String, bool>,
    ) -> Result<FeaturesConfig, FeatureChangeError> {
        if !self.editable {
            return Err(FeatureChangeError::Locked);
        }
        // Held while the file is written, so that two changes cannot overwrite each other
        let mut current = self.current.write().unwrap_or_else(|p| p.into_inner());
        let mut next = current.clone();
        let mut changed = Vec::new();
        for (name, &value) in changes {
            let field = next
                .field_mut(name)
                .ok_or_else(|| FeatureChangeError::Unknown(name.clone()))?;
            if *field != value {
                *field = value;
                changed.push((name.as_str(), value));
            }
        }
        if changed.is_empty() {
            return Ok(next);
        }
        if let Some(file) = &self.file {
            let error =
                |e: std::io::Error| FeatureChangeError::Save(format!("{}: {}", file.display(), e));
            let text = std::fs::read_to_string(file).map_err(error)?;
            let values: Vec<(&str, Option<String>)> = changed
                .iter()
                .map(|(name, value)| (*name, Some(value.to_string())))
                .collect();
            write_file(file, &update_ini(&text, SECTION, &values)).map_err(error)?;
        }
        for (name, value) in &changed {
            info!(
                "Feature {} {} through the API{}",
                name,
                if *value { "enabled" } else { "disabled" },
                self.file.as_ref().map_or(
                    " (not saved: no configuration file)".into(),
                    |f| format!(", saved to {}", f.display())
                )
            );
        }
        *current = next.clone();
        Ok(next)
    }
}

/// Replaces the file with a temporary copy renamed over it, or writes it in place when the
/// directory is not writable (a configuration file owned by the service in `/etc`)
fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let renamed = std::fs::write(&temporary, text).and_then(|()| {
        // Keeps the permissions of the original file
        if let Ok(metadata) = std::fs::metadata(path) {
            std::fs::set_permissions(&temporary, metadata.permissions())?;
        }
        std::fs::rename(&temporary, path)
    });
    if renamed.is_err() {
        let _ = std::fs::remove_file(&temporary);
        std::fs::write(path, text)?;
    }
    Ok(())
}

/// Sets `key = value` lines of an INI section: existing lines are rewritten in place, missing
/// keys are added at the end of the section, and the section is added at the end of the file
/// when there is none. A `None` value removes the key. Everything else is kept as is.
pub fn update_ini(text: &str, section: &str, values: &[(&str, Option<String>)]) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let mut found = vec![false; values.len()];
    let mut in_section = false;
    // Index after the last key or comment line of the section
    let mut section_end: Option<usize> = None;

    for (index, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_section = trimmed[1..trimmed.len() - 1]
                .trim()
                .eq_ignore_ascii_case(section);
            if in_section {
                section_end = Some(index + 1);
            }
            continue;
        }
        if !in_section || trimmed.is_empty() {
            continue;
        }
        section_end = Some(index + 1);
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if let Some(position) = values
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(key))
        {
            found[position] = true;
            let Some(value) = &values[position].1 else {
                // Removed: an empty string adds nothing to the file
                line.clear();
                continue;
            };
            let indent = &line[..line.len() - line.trim_start().len()];
            let ending = if line.ends_with('\n') { eol } else { "" };
            *line = format!("{}{} = {}{}", indent, key, value, ending);
        }
    }

    let missing: Vec<String> = values
        .iter()
        .zip(&found)
        .filter(|(_, found)| !**found)
        .filter_map(|((name, value), _)| {
            value
                .as_ref()
                .map(|value| format!("{} = {}{}", name, value, eol))
        })
        .collect();
    if missing.is_empty() {
        return lines.concat();
    }
    let at = match section_end {
        Some(at) => at,
        None => {
            if lines.last().is_some_and(|l| !l.ends_with('\n')) {
                lines.push(eol.into());
            }
            if !lines.is_empty() {
                lines.push(eol.into());
            }
            lines.push(format!("[{}]{}", section, eol));
            lines.len()
        }
    };
    // The line before may be the last one of a file without final newline (a removed line is
    // empty: the one before it ends with a newline)
    if at > 0 && !lines[at - 1].is_empty() && !lines[at - 1].ends_with('\n') {
        lines[at - 1].push_str(eol);
    }
    lines.splice(at..at, missing);
    lines.concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::{Config, File, FileFormat};

    fn on<'a>(values: &[(&'a str, bool)]) -> Vec<(&'a str, Option<String>)> {
        values
            .iter()
            .map(|(name, value)| (*name, Some(value.to_string())))
            .collect()
    }

    const INI: &str = "[stove]\nip = 192.168.1.150\n\n[features]\n# Schedule\n\
                       chrono_schedule_read = true\n  clock_write=false\n# end\n\n[log]\nlevel = info\n";

    #[test]
    fn existing_keys_are_rewritten_in_place() {
        let text = update_ini(INI, "features", &on(&[("clock_write", true)]));
        assert_eq!(
            text,
            INI.replace("  clock_write=false", "  clock_write = true")
        );
    }

    #[test]
    fn missing_keys_go_to_the_end_of_the_section() {
        let text = update_ini(
            INI,
            "Features",
            &on(&[("wifi_scan", true), ("clock_write", true)]),
        );
        assert!(text.contains("  clock_write = true\n# end\nwifi_scan = true\n\n[log]"));
        let config = Config::builder()
            .add_source(File::from_str(&text, FileFormat::Ini))
            .build()
            .unwrap();
        assert!(config.get_bool("features.wifi_scan").unwrap());
        assert_eq!(config.get_string("log.level").unwrap(), "info");
    }

    #[test]
    fn section_is_added_when_missing() {
        let text = update_ini(
            "[stove]\r\nip = auto",
            "features",
            &on(&[("clock_write", true)]),
        );
        assert_eq!(
            text,
            "[stove]\r\nip = auto\r\n\r\n[features]\r\nclock_write = true\r\n"
        );
        assert_eq!(
            update_ini("", "features", &on(&[("pin_write", false)])),
            "[features]\npin_write = false\n"
        );
        // Same key in another section: left alone
        let text = update_ini(
            "[other]\nclock_write = false\n",
            "features",
            &on(&[("clock_write", true)]),
        );
        assert!(
            text.starts_with("[other]\nclock_write = false\n\n[features]\nclock_write = true\n")
        );
    }

    #[test]
    fn keys_can_be_removed() {
        let ini = "[thermostat]\nset_point_min = 15\nset_point_max = 25\n\n[log]\nlevel = info\n";
        let text = update_ini(
            ini,
            "thermostat",
            &[
                ("set_point_min", None),
                ("set_point_max", Some("24".into())),
            ],
        );
        assert_eq!(
            text,
            "[thermostat]\nset_point_max = 24\n\n[log]\nlevel = info\n"
        );
        // Removing a missing key adds nothing
        assert_eq!(update_ini(ini, "log", &[("color", None)]), ini);
        // Removed then a key added after it
        let text = update_ini(
            "[thermostat]\nset_point_min = 15",
            "thermostat",
            &[
                ("set_point_min", None),
                ("set_point_max", Some("24".into())),
            ],
        );
        assert_eq!(text, "[thermostat]\nset_point_max = 24\n");
    }

    #[test]
    fn changes_are_saved_then_applied() {
        let dir = std::env::temp_dir().join(format!("hottoh-features-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.ini");
        std::fs::write(&file, INI).unwrap();
        let settings = FeatureSettings::new(
            FeaturesConfig::default(),
            ThermostatConfig::default(),
            Some(file.clone()),
            true,
        );

        let changes = BTreeMap::from([("clock_write".to_string(), true)]);
        assert!(settings.update(&changes).unwrap().clock_write);
        assert!(settings.get().clock_write);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("  clock_write = true\n")
        );

        let unknown = BTreeMap::from([("coffee".to_string(), true)]);
        assert_eq!(
            settings.update(&unknown),
            Err(FeatureChangeError::Unknown("coffee".into()))
        );

        // Unwritable file: nothing changes
        std::fs::remove_file(&file).unwrap();
        let changes = BTreeMap::from([("wifi_scan".to_string(), true)]);
        assert!(matches!(
            settings.update(&changes),
            Err(FeatureChangeError::Save(_))
        ));
        assert!(!settings.get().wifi_scan);
        std::fs::remove_dir_all(&dir).unwrap();

        let locked = FeatureSettings::fixed(FeaturesConfig::default());
        assert_eq!(locked.update(&changes), Err(FeatureChangeError::Locked));
        assert_eq!(
            locked.update_thermostat(ThermostatConfig::default()),
            Err(FeatureChangeError::Locked)
        );
    }

    #[test]
    fn thermostat_limits_are_saved_then_applied() {
        let dir = std::env::temp_dir().join(format!("hottoh-thermostat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.ini");
        std::fs::write(&file, INI).unwrap();
        let settings = FeatureSettings::new(
            FeaturesConfig::default(),
            ThermostatConfig::default(),
            Some(file.clone()),
            true,
        );
        let limits = ThermostatConfig {
            set_point_min: Some(15.0),
            set_point_max: Some(24.5),
        };
        assert_eq!(settings.update_thermostat(limits), Ok(limits));
        assert_eq!(settings.thermostat(), limits);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.ends_with("[thermostat]\nset_point_min = 15\nset_point_max = 24.5\n"));

        // Back to the stove range: the keys are removed
        let stove = ThermostatConfig::default();
        assert_eq!(settings.update_thermostat(stove), Ok(stove));
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .ends_with("[thermostat]\n")
        );

        let reversed = ThermostatConfig {
            set_point_min: Some(25.0),
            set_point_max: Some(20.0),
        };
        assert!(matches!(
            settings.update_thermostat(reversed),
            Err(FeatureChangeError::Invalid(_))
        ));
        assert_eq!(settings.thermostat(), stove);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
