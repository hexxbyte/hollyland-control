//! Settings, kept in hollyland-control.toml: next to a portable copy, or in %APPDATA%\HollylandControl once installed.

use std::{
	path::{Path, PathBuf},
	sync::OnceLock,
};

use homeport::Homeport;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	/// Speaks the battery from anywhere, written like "Alt+Shift+H".
	pub hotkey: String,
	/// Looks for a newer build when the program starts.
	pub check_updates_on_start: bool,
}

impl Default for Config {
	fn default() -> Self {
		Config { hotkey: "Alt+Shift+H".into(), check_updates_on_start: true }
	}
}

/// How the program was installed, which decides where its files are. `HOLLYLAND_CONTROL_CONFIG_DIR` overrides the folder.
pub fn home() -> &'static Homeport {
	static HOME: OnceLock<Homeport> = OnceLock::new();
	HOME.get_or_init(|| Homeport::new("HollylandControl").with_config_override("HOLLYLAND_CONTROL_CONFIG_DIR"))
}

pub fn path() -> PathBuf {
	home().config_dir().join("hollyland-control.toml")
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
		if let Some(folder) = file.parent() {
			std::fs::create_dir_all(folder)?;
		}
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
			"hotkey = \"Alt+Shift+H\"\ncheck_updates_on_start = true\n"
		);

		std::fs::write(&file, "hotkey = \"Ctrl+F5\"\n").unwrap();
		assert_eq!(Config::load(&file).unwrap().hotkey, "Ctrl+F5");

		std::fs::write(&file, "hotkey = ").unwrap();
		assert!(Config::load(&file).is_err());
		assert_eq!(std::fs::read_to_string(&file).unwrap(), "hotkey = ");

		std::fs::remove_file(&file).unwrap();
	}
}
