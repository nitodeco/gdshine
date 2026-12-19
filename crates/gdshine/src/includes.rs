//! Finds the files shaders include, as Godot does: `res://` paths from the project root, other paths from the
//! including file's directory.

use std::fs;
use std::path::{Path, PathBuf};

use gdshine_linter::IncludeResolver;

/// The file that marks a Godot project's root directory.
const PROJECT_FILE: &str = "project.godot";
const RESOURCE_PREFIX: &str = "res://";

/// Resolves includes against the file system. Files are identified by their canonical paths.
pub struct FileIncludes;

fn project_root(file: &Path) -> Option<&Path> {
	file.ancestors()
		.skip(1)
		.find(|directory| directory.join(PROJECT_FILE).is_file())
}

impl IncludeResolver for FileIncludes {
	fn resolve(&self, from_file: &str, include: &str) -> Option<(String, String)> {
		let from_file = Path::new(from_file);
		let path: PathBuf = match include.strip_prefix(RESOURCE_PREFIX) {
			Some(resource_path) => project_root(from_file)?.join(resource_path),
			None => from_file.parent()?.join(include),
		};
		let canonical_path = path.canonicalize().ok()?;
		let text = fs::read_to_string(&canonical_path).ok()?;
		Some((canonical_path.to_string_lossy().into_owned(), text))
	}
}

/// The name a shader is known by to [`FileIncludes`]: its canonical path, or the path as given if that fails.
pub fn shader_name(path: &Path) -> String {
	path.canonicalize()
		.unwrap_or_else(|_| path.to_path_buf())
		.to_string_lossy()
		.into_owned()
}

/// Whether a shader is an include file, such as a `.gdshaderinc` or `.clslinc`.
pub fn is_include(path: &Path) -> bool {
	path.extension()
		.and_then(|extension| extension.to_str())
		.is_some_and(|extension| extension.ends_with("inc"))
}

#[cfg(test)]
#[path = "includes.test.rs"]
mod tests;
