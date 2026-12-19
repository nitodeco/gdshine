use std::fs;
use std::path::{Path, PathBuf};

use super::*;

struct TempDir(PathBuf);

impl TempDir {
	fn new(name: &str) -> Self {
		let path = std::env::temp_dir().join(format!("gdshine-cache-{name}-{}", std::process::id()));
		let _ = fs::remove_dir_all(&path);
		fs::create_dir_all(&path).expect("temp directory can be created");
		Self(path)
	}

	fn path(&self) -> &Path {
		&self.0
	}
}

impl Drop for TempDir {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

#[test]
fn round_trips_and_invalidates_on_file_or_include_change() {
	let root = TempDir::new("round-trip");
	let cache_dir = root.path().join("cache");
	let shader = root.path().join("water.gdshader");
	let include = root.path().join("noise.gdshaderinc");
	fs::write(&include, "float noise() { return 0.0; }\n").unwrap();
	fs::write(&shader, "shader_type spatial;\n#include \"noise.gdshaderinc\"\n").unwrap();

	let canonical_shader = shader.canonicalize().unwrap();
	let canonical_include = include.canonicalize().unwrap();
	let stamp = FileStamp::from_path(&shader).unwrap();

	let mut cache = Cache::<CheckEntry>::load_in(&cache_dir, root.path(), CacheKind::Check);
	assert!(cache.is_empty());
	cache.save(vec![CacheUpdate::Put {
		canonical_path: canonical_shader.to_string_lossy().into_owned(),
		stamp,
		dependencies: vec![canonical_include.clone()],
		value: CheckEntry {
			enabled_rules_mask: 42,
			output_format: 0,
			display_path: String::new(),
			problem_count: 0,
			output: String::new(),
		},
	}]);

	// Fresh load hits when neither shader nor include changed.
	let loaded = Cache::<CheckEntry>::load_in(&cache_dir, root.path(), CacheKind::Check);
	let hit = loaded.get(&shader, &canonical_shader).expect("cache hits");
	assert_eq!(hit.enabled_rules_mask, 42);
	assert_eq!(hit.problem_count, 0);

	// Editing the include invalidates the shader even though the shader itself wasn't touched.
	fs::write(&include, "float noise() { return 1.0 + 2.0; }\n").unwrap();
	let after_include_edit = Cache::<CheckEntry>::load_in(&cache_dir, root.path(), CacheKind::Check);
	assert!(after_include_edit.get(&shader, &canonical_shader).is_none());

	// Re-saving after include edit records the fresh include stamp, not the stale one.
	let mut refreshed = after_include_edit;
	refreshed.save(vec![CacheUpdate::Put {
		canonical_path: canonical_shader.to_string_lossy().into_owned(),
		stamp,
		dependencies: vec![canonical_include],
		value: CheckEntry {
			enabled_rules_mask: 42,
			output_format: 0,
			display_path: String::new(),
			problem_count: 0,
			output: String::new(),
		},
	}]);
	let reloaded = Cache::<CheckEntry>::load_in(&cache_dir, root.path(), CacheKind::Check);
	assert!(reloaded.get(&shader, &canonical_shader).is_some());

	// Deleting the include invalidates the shader.
	fs::remove_file(&include).unwrap();
	let after_delete = Cache::<CheckEntry>::load_in(&cache_dir, root.path(), CacheKind::Check);
	assert!(after_delete.get(&shader, &canonical_shader).is_none());
}

#[test]
fn ignores_corrupt_cache_files() {
	let root = TempDir::new("corrupt");
	let cache_dir = root.path().join("cache");
	fs::create_dir_all(&cache_dir).unwrap();
	let cache_file = cache_file_path_in(&cache_dir, root.path(), CacheKind::Check);
	fs::write(&cache_file, b"GDSHINE\0not-valid-data").unwrap();

	let cache = Cache::<CheckEntry>::load_in(&cache_dir, root.path(), CacheKind::Check);
	assert!(cache.is_empty());
}
