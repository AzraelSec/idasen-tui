use std::{fs, io, path::Path};

use dirs::home_dir;
use serde::{Deserialize, Serialize};

use super::state::SavedPosition;

const CONFIG_PATH: &str = ".idasen-tui.json";

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Config {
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
    }
}
