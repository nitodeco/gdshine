//! Finds the files shaders include, as Godot does: `res://` paths from the project root, other paths from the
//! including file's directory.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use gdshine_linter::IncludeResolver;
use rustc_hash::FxHashMap as HashMap;

/// The file that marks a Godot project's root directory.
const PROJECT_FILE: &str = "project.godot";
const RESOURCE_PREFIX: &str = "res://";

/// Resolves includes against the file system. Files are identified by their canonical paths.
pub struct FileIncludes;

fn project_root(directory: &Path) -> Option<&Path> {
	directory
		.ancestors()
		.find(|ancestor| ancestor.join(PROJECT_FILE).is_file())
}

fn read_include(path: &Path) -> Option<(String, String)> {
	let canonical_path = path.canonicalize().ok()?;
	let text = fs::read_to_string(&canonical_path).ok()?;
	Some((canonical_path.to_string_lossy().into_owned(), text))
}

impl IncludeResolver for FileIncludes {
	fn resolve(&self, from_file: &str, include: &str) -> Option<(String, String)> {
		let directory = Path::new(from_file).parent()?;
		let path: PathBuf = match include.strip_prefix(RESOURCE_PREFIX) {
			Some(resource_path) => project_root(directory)?.join(resource_path),
			None => directory.join(include),
		};
		read_include(&path)
	}
}

/// Resolves includes like [`FileIncludes`], but reads each file once. For checking many shaders in one go, where they
/// share includes and nothing changes in between.
#[derive(Default)]
pub struct CachedIncludes {
	include_by_path: RwLock<HashMap<PathBuf, Option<(String, String)>>>,
	project_root_by_directory: RwLock<HashMap<PathBuf, Option<PathBuf>>>,
}

impl CachedIncludes {
	/// Records a file that was already read from disk so shaders including it by its canonical path avoid a second
	/// `canonicalize` and read.
	pub fn seed(&self, canonical_path: &Path, text: &str) {
		let mut cache = self.include_by_path.write().unwrap_or_else(PoisonError::into_inner);
		cache
			.entry(canonical_path.to_path_buf())
			.or_insert_with(|| Some((canonical_path.to_string_lossy().into_owned(), text.to_owned())));
	}

	fn project_root(&self, directory: &Path) -> Option<PathBuf> {
		let maybe_known = self
			.project_root_by_directory
			.read()
			.unwrap_or_else(PoisonError::into_inner)
			.get(directory)
			.cloned();
		if let Some(known) = maybe_known {
			return known;
		}

		let maybe_root = project_root(directory).map(Path::to_path_buf);
		self.project_root_by_directory
			.write()
			.unwrap_or_else(PoisonError::into_inner)
			.insert(directory.to_path_buf(), maybe_root.clone());

		maybe_root
	}
}

impl IncludeResolver for CachedIncludes {
	fn resolve(&self, from_file: &str, include: &str) -> Option<(String, String)> {
		let directory = Path::new(from_file).parent()?;
		let path: PathBuf = match include.strip_prefix(RESOURCE_PREFIX) {
			Some(resource_path) => self.project_root(directory)?.join(resource_path),
			None => directory.join(include),
		};

		let maybe_known = self
			.include_by_path
			.read()
			.unwrap_or_else(PoisonError::into_inner)
			.get(&path)
			.cloned();
		if let Some(known) = maybe_known {
			return known;
		}

		let maybe_include = read_include(&path);
		self.include_by_path
			.write()
			.unwrap_or_else(PoisonError::into_inner)
			.insert(path, maybe_include.clone());

		maybe_include
	}
}

/// Wraps an [`IncludeResolver`] to record every canonical include path resolved for one shader, and whether any
/// include could not be found.
pub struct RecordingIncludes<'a, R: IncludeResolver + ?Sized> {
	inner: &'a R,
	resolved: RefCell<Vec<PathBuf>>,
	has_missing: Cell<bool>,
}

impl<'a, R: IncludeResolver + ?Sized> RecordingIncludes<'a, R> {
	pub fn new(inner: &'a R) -> Self {
		Self {
			inner,
			resolved: RefCell::new(Vec::new()),
			has_missing: Cell::new(false),
		}
	}

	/// Returns the deduplicated canonical paths of every resolved include, or `None` if any include failed to resolve.
	pub fn into_dependencies(self) -> Option<Vec<PathBuf>> {
		if self.has_missing.get() {
			return None;
		}
		Some(self.resolved.into_inner())
	}
}

impl<R: IncludeResolver + ?Sized> IncludeResolver for RecordingIncludes<'_, R> {
	fn resolve(&self, from_file: &str, include: &str) -> Option<(String, String)> {
		let maybe_resolved = self.inner.resolve(from_file, include);
		match &maybe_resolved {
			Some((canonical_name, _)) => {
				let path = PathBuf::from(canonical_name);
				let mut resolved = self.resolved.borrow_mut();
				if !resolved.contains(&path) {
					resolved.push(path);
				}
			}
			None => self.has_missing.set(true),
		}
		maybe_resolved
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
