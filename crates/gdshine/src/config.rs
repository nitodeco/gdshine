use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use gdshine_linter::Rule;
use serde::Deserialize;

pub const CONFIG_FILE_NAME: &str = "gdshine.toml";

/// The project settings from `gdshine.toml`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
	/// File extensions of the shaders to check, without the dot.
	#[serde(default = "default_extensions")]
	pub extensions: Vec<String>,
	#[serde(default)]
	pub lint: LintConfig,
}

/// The `[lint]` table.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LintConfig {
	/// Names of the rules to skip.
	#[serde(default)]
	pub ignore: Vec<String>,
}

impl Config {
	/// The rules to run: all of them except the ignored ones.
	pub fn enabled_rules(&self) -> Vec<Rule> {
		Rule::all()
			.filter(|rule| !self.lint.ignore.iter().any(|name| name == rule.name()))
			.collect()
	}

	fn unknown_rule(&self) -> Option<&str> {
		self.lint
			.ignore
			.iter()
			.map(String::as_str)
			.find(|name| Rule::from_name(name).is_none())
	}
}

impl Default for Config {
	fn default() -> Self {
		Self {
			extensions: default_extensions(),
			lint: LintConfig::default(),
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
	UnknownRule { path: PathBuf, name: String },
}

impl fmt::Display for ConfigError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			ConfigError::Read { path, error } => write!(formatter, "could not read {}: {error}", path.display()),
			ConfigError::Parse { path, error } => write!(formatter, "invalid {}: {error}", path.display()),
			ConfigError::UnknownRule { path, name } => {
				write!(formatter, "invalid {}: unknown rule `{name}`", path.display())
			}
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

	let config = parse(&text).map_err(|error| ConfigError::Parse {
		path: path.clone(),
		error,
	})?;
	if let Some(name) = config.unknown_rule() {
		return Err(ConfigError::UnknownRule {
			path,
			name: name.to_owned(),
		});
	}

	Ok(config)
}

/// Parses a `gdshine.toml`. Extensions can be written with or without their dot.
pub fn parse(text: &str) -> Result<Config, toml::de::Error> {
	let mut config: Config = toml::from_str(text)?;
	for extension in &mut config.extensions {
		if let Some(without_dot) = extension.strip_prefix('.') {
			*extension = without_dot.to_owned();
		}
	}

	Ok(config)
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
