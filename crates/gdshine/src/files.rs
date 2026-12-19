use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::{self, Config};

/// How many explicitly named files are worked on directly, without starting worker threads.
const MAX_INLINE_FILE_COUNT: usize = 2;

/// The configuration and where to find the shader files to work on.
pub struct Workspace {
	pub config: Config,
	cache_key: PathBuf,
	roots: Vec<Root>,
}

enum Root {
	File(PathBuf),
	Directory(PathBuf),
}

/// A shader file found in a workspace.
pub struct ShaderFile {
	/// The path as given or found, for reading and reporting.
	pub path: PathBuf,
	/// The path that identifies the file whichever way it was reached.
	pub canonical_path: PathBuf,
}

/// What working on every file of a workspace produced.
pub struct Outcomes<T> {
	/// Each file's result, sorted by path.
	pub results: Vec<(PathBuf, T)>,
	/// Directories and files that could not be searched.
	pub errors: Vec<String>,
}

/// Loads the configuration for working on `paths`, or on the current directory if there are none. The configuration is
/// the nearest `gdshine.toml` to the first path, or to the current directory if there are none.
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
	let cache_key = canonical_or_given(&config_directory);

	let root_paths = if paths.is_empty() {
		vec![PathBuf::from(".")]
	} else {
		paths.to_vec()
	};
	let roots = root_paths
		.into_iter()
		.map(|path| {
			if path.is_file() {
				Ok(Root::File(path))
			} else if path.is_dir() {
				Ok(Root::Directory(path))
			} else {
				Err(format!("{} does not exist", path.display()))
			}
		})
		.collect::<Result<Vec<Root>, String>>()?;

	Ok(Workspace {
		config,
		cache_key,
		roots,
	})
}

fn canonical_or_given(path: &Path) -> PathBuf {
	path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl Workspace {
	/// A stable canonical directory identifying this workspace for the result cache.
	pub fn cache_key(&self) -> &Path {
		&self.cache_key
	}

	/// Runs `work` on every shader file, in parallel and as the files are found. Explicitly named files are used
	/// whatever their extension; directories are searched for files with the configured extensions, skipping hidden
	/// and ignored files. A file reached through several paths is worked on once.
	pub fn map_files<T: Send>(&self, work: impl Fn(&ShaderFile) -> T + Sync) -> Outcomes<T> {
		let results = Mutex::new(Vec::new());
		let run = |file: ShaderFile| {
			let result = work(&file);
			results
				.lock()
				.unwrap_or_else(std::sync::PoisonError::into_inner)
				.push((file.path, result));
		};

		let is_inline =
			self.roots.len() <= MAX_INLINE_FILE_COUNT && self.roots.iter().all(|root| matches!(root, Root::File(_)));
		let errors = if is_inline {
			self.find_files(run)
		} else {
			let run = &run;
			rayon::scope(|scope| self.find_files(|file| scope.spawn(move |_| run(file))))
		};

		let mut results = results.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
		results.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));

		Outcomes { results, errors }
	}

	/// Like [`Self::map_files`], but tries `try_cached` inline during discovery before dispatching misses to worker
	/// threads. Avoids starting the thread pool at all when few or no files miss the cache.
	pub fn map_files_cached<T: Send>(
		&self,
		try_cached: impl Fn(&ShaderFile) -> Option<T>,
		work: impl Fn(&ShaderFile) -> T + Sync,
	) -> Outcomes<T> {
		let mut results = Vec::new();
		let mut misses = Vec::new();
		let errors = self.find_files(|file| {
			if let Some(hit) = try_cached(&file) {
				results.push((file.path, hit));
			} else {
				misses.push(file);
			}
		});

		if misses.len() <= MAX_INLINE_FILE_COUNT {
			for file in misses {
				let result = work(&file);
				results.push((file.path, result));
			}
		} else {
			let miss_results = Mutex::new(Vec::with_capacity(misses.len()));
			let run = &|file: ShaderFile| {
				let result = work(&file);
				miss_results
					.lock()
					.unwrap_or_else(std::sync::PoisonError::into_inner)
					.push((file.path, result));
			};
			rayon::scope(|scope| {
				for file in misses {
					scope.spawn(move |_| run(file));
				}
			});
			results.extend(
				miss_results
					.into_inner()
					.unwrap_or_else(std::sync::PoisonError::into_inner),
			);
		}

		results.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));

		Outcomes { results, errors }
	}

	/// Calls `visit` with every shader file, and returns what could not be searched.
	fn find_files(&self, mut visit: impl FnMut(ShaderFile)) -> Vec<String> {
		// A file can only be reached twice when there is more than one place to start from.
		let mut maybe_visited = (self.roots.len() > 1).then(HashSet::new);
		let mut visit_once = |file: ShaderFile| {
			let is_new = maybe_visited
				.as_mut()
				.is_none_or(|visited| visited.insert(file.canonical_path.clone()));
			if is_new {
				visit(file);
			}
		};

		let mut errors = Vec::new();
		for root in &self.roots {
			match root {
				Root::File(path) => visit_once(ShaderFile {
					canonical_path: canonical_or_given(path),
					path: path.clone(),
				}),
				Root::Directory(directory) => {
					// Symbolic links are not followed, so every file's canonical path is under the directory's.
					let canonical_directory = canonical_or_given(directory);
					for entry in ignore::WalkBuilder::new(directory).require_git(false).build() {
						let entry = match entry {
							Ok(entry) => entry,
							Err(error) => {
								errors.push(error.to_string());
								continue;
							}
						};
						let is_shader = entry.file_type().is_some_and(|file_type| file_type.is_file())
							&& self.has_shader_extension(entry.path());
						if !is_shader {
							continue;
						}

						let path = entry.into_path();
						let canonical_path = path.strip_prefix(directory).map_or_else(
							|_| canonical_or_given(&path),
							|relative| canonical_directory.join(relative),
						);
						visit_once(ShaderFile { path, canonical_path });
					}
				}
			}
		}

		errors
	}

	fn has_shader_extension(&self, path: &Path) -> bool {
		path.extension()
			.and_then(|extension| extension.to_str())
			.is_some_and(|extension| {
				self.config
					.extensions
					.iter()
					.any(|candidate| candidate.eq_ignore_ascii_case(extension))
			})
	}
}

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
