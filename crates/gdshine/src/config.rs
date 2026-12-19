use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const CONFIG_FILE_NAME: &str = "gdshine.toml";

/// The project settings from `gdshine.toml`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
	/// File extensions of the shaders to check, without the dot.
	#[serde(default = "default_extensions")]
	pub extensions: Vec<String>,
}

impl Default for Config {
	fn default() -> Self {
		Self {
			extensions: default_extensions(),
		}
	}
}

fn default_extensions() -> Vec<String> {
	vec!["gdshader".to_owned(), "gdshaderinc".to_owned()]
}

#[derive(Debug)]
pub enum ConfigError {
	Read { path: PathBuf, error: std::io::Error },
	Parse { path: PathBuf, error: toml::de::Error },
}

impl fmt::Display for ConfigError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			ConfigError::Read { path, error } => write!(formatter, "could not read {}: {error}", path.display()),
			ConfigError::Parse { path, error } => write!(formatter, "invalid {}: {error}", path.display()),
		}
	}
}

/// Loads the nearest `gdshine.toml` in `directory` or its ancestors, or the defaults if there is none.
pub fn load(directory: &Path) -> Result<Config, ConfigError> {
	let Some(path) = directory
		.ancestors()
		.map(|ancestor| ancestor.join(CONFIG_FILE_NAME))
		.find(|candidate| candidate.is_file())
	else {
		return Ok(Config::default());
	};

	let text = fs::read_to_string(&path).map_err(|error| ConfigError::Read {
		path: path.clone(),
		error,
	})?;

	parse(&text).map_err(|error| ConfigError::Parse { path, error })
}

pub fn parse(text: &str) -> Result<Config, toml::de::Error> {
	toml::from_str(text)
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
