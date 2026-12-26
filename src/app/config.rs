use std::{fs, io, path::Path};

use dirs::home_dir;
use serde::{Deserialize, Serialize};

use super::state::SavedPosition;

const CONFIG_PATH: &str = ".idasen-tui.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Nordic,
    Light,
    #[default]
    Terminal,
}

#[derive(Default, Serialize, Deserialize, Debug)]
pub struct Config {
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub predefined_mac: Option<String>,
    #[serde(default)]
    pub saved_positions: Vec<SavedPosition>,
}

impl Config {
    fn load_from(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: {error}", path.display()),
                )
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let home = home_dir().ok_or_else(|| io::Error::other("Home directory unavailable"))?;
        self.save_to(&home.join(CONFIG_PATH))
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        use std::io::Write;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.write(true).create_new(true).open(&temp)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    pub fn load() -> io::Result<Self> {
        home_dir().map_or_else(
            || Ok(Self::default()),
            |home| Self::load_from(&home.join(CONFIG_PATH)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_positions_without_a_default_device() {
        let config: Config =
            serde_json::from_str(r#"{"saved_positions":[{"name":"sit","height":6691}]}"#).unwrap();
        assert_eq!(config.saved_positions[0].height, 6691);
        assert!(config.predefined_mac.is_none());
        assert_eq!(config.theme, Theme::Terminal);
        assert_eq!(Config::default().theme, Theme::Terminal);
    }

    #[test]
    fn round_trips_supported_themes() {
        for (name, theme) in [
            ("nordic", Theme::Nordic),
            ("light", Theme::Light),
            ("terminal", Theme::Terminal),
        ] {
            let config: Config = serde_json::from_value(serde_json::json!({"theme":name})).unwrap();
            assert_eq!(config.theme, theme);
            assert_eq!(serde_json::to_value(config).unwrap()["theme"], name);
        }
    }

    #[test]
    fn unknown_theme_lists_choices() {
        let error = serde_json::from_str::<Config>(r#"{"theme":"blue"}"#)
            .unwrap_err()
            .to_string();
        for choice in ["nordic", "light", "terminal"] {
            assert!(error.contains(choice));
        }
    }

    #[test]
    fn saves_and_replaces_presets() {
        let path = std::env::temp_dir().join(format!("idasen-{}.json", std::process::id()));
        let mut config: Config =
            serde_json::from_str(r#"{"saved_positions":[{"name":"Desk","height":7300}]}"#).unwrap();
        config.theme = Theme::Light;
        config.save_to(&path).unwrap();
        assert_eq!(
            Config::load_from(&path).unwrap().saved_positions[0].height,
            7300
        );
        config.saved_positions.clear();
        config.save_to(&path).unwrap();
        let saved = Config::load_from(&path).unwrap();
        assert!(saved.saved_positions.is_empty());
        assert_eq!(saved.theme, Theme::Light);
        fs::remove_file(path).unwrap();
    }
}
