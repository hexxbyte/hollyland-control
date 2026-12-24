//! Settings, kept in hollyland-control.toml next to the program.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Speaks the battery from anywhere, written like "Alt+Shift+H".
    pub hotkey: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: "Alt+Shift+H".into(),
        }
    }
}

pub fn path() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("hollyland-control.toml"))
}

impl Config {
    /// Reads the file, creating it with the defaults if it does not exist.
    /// A file that cannot be read or understood is left untouched.
    pub fn load(file: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(file) {
            Ok(text) => toml::from_str(&text).map_err(|e| e.message().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let config = Config::default();
                config.save(file).map_err(|e| e.to_string())?;
                Ok(config)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(file, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_reads_and_preserves_the_file() {
        let file = std::env::temp_dir().join(format!("hollyland-test-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&file);

        assert_eq!(Config::load(&file), Ok(Config::default()));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "hotkey = \"Alt+Shift+H\"\n"
        );

        std::fs::write(&file, "hotkey = \"Ctrl+F5\"\n").unwrap();
        assert_eq!(Config::load(&file).unwrap().hotkey, "Ctrl+F5");

        std::fs::write(&file, "hotkey = ").unwrap();
        assert!(Config::load(&file).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hotkey = ");

        std::fs::remove_file(&file).unwrap();
    }
}
