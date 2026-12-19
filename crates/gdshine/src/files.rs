use std::path::{Path, PathBuf};

use crate::config::{self, Config};

/// The configuration and the shader files to work on.
pub struct Workspace {
	pub config: Config,
	pub files: Vec<PathBuf>,
}

/// Loads the configuration and finds the shader files under `paths`, or under the current directory if there are none.
/// The configuration is the nearest `gdshine.toml` to the first path, or to the current directory if there are none.
/// Explicitly named files are used whatever their extension; directories are searched for files with the configured
/// extensions, skipping hidden and ignored files.
pub fn discover(paths: &[PathBuf]) -> Result<Workspace, String> {
	let current_directory = std::env::current_dir().map_err(|error| error.to_string())?;
	let config_directory = paths.first().map_or(current_directory.clone(), |path| {
		let absolute_path = current_directory.join(path);
		if absolute_path.is_dir() {
			absolute_path
		} else {
			absolute_path
				.parent()
				.map_or(current_directory.clone(), Path::to_path_buf)
		}
	});
	let config = config::load(&config_directory).map_err(|error| error.to_string())?;

	let roots = if paths.is_empty() {
		vec![PathBuf::from(".")]
	} else {
		paths.to_vec()
	};

	let mut files = Vec::new();
	for root in roots {
		if root.is_file() {
			files.push(root);
			continue;
		}

		if !root.is_dir() {
			return Err(format!("{} does not exist", root.display()));
		}

		for entry in ignore::WalkBuilder::new(&root).build() {
			let entry = entry.map_err(|error| error.to_string())?;
			let is_shader = entry.file_type().is_some_and(|file_type| file_type.is_file())
				&& has_shader_extension(entry.path(), &config);
			if is_shader {
				files.push(entry.into_path());
			}
		}
	}

	files.sort();
	files.dedup();

	Ok(Workspace { config, files })
}

fn has_shader_extension(path: &Path, config: &Config) -> bool {
	path.extension()
		.and_then(|extension| extension.to_str())
		.is_some_and(|extension| config.extensions.iter().any(|candidate| candidate == extension))
}

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
