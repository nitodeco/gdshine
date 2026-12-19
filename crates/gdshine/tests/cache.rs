use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct TempDir(PathBuf);

impl TempDir {
	fn new(name: &str) -> Self {
		let path = std::env::temp_dir().join(format!("gdshine-cli-cache-{name}-{}", std::process::id()));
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

fn run_gdshine(cache_dir: &Path, args: &[&str]) -> Output {
	Command::new(env!("CARGO_BIN_EXE_gdshine"))
		.env("GDSHINE_CACHE_DIR", cache_dir)
		.args(args)
		.output()
		.expect("gdshine binary runs")
}

#[test]
fn check_cache_invalidates_on_include_config_and_output_format() {
	let root = TempDir::new("cli-check");
	let cache_dir = root.path().join("cache");
	let project = root.path().join("project");
	fs::create_dir_all(&project).unwrap();
	let include = project.join("helper.gdshaderinc");
	let shader = project.join("main.gdshader");
	fs::write(&include, "float helper() {\n\treturn 1.0;\n}\n").unwrap();
	fs::write(
		&shader,
		"shader_type spatial;\n#include \"helper.gdshaderinc\"\nvoid fragment() {\n\tALBEDO = vec3(helper());\n}\n",
	)
	.unwrap();

	let project_arg = project.to_string_lossy().into_owned();

	// Run 1: clean, populates cache.
	let first = run_gdshine(&cache_dir, &["check", &project_arg]);
	assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stdout));
	assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 1);

	// Run 2: cached clean hit.
	let second = run_gdshine(&cache_dir, &["check", &project_arg]);
	assert!(second.status.success());
	assert_eq!(first.stdout, second.stdout);

	// Break the included file without touching main.gdshader -> must detect the new error.
	fs::write(&include, "float helper() {\n\treturn 1;\n}\n").unwrap();
	let broken = run_gdshine(&cache_dir, &["check", &project_arg]);
	assert_eq!(broken.status.code(), Some(1));

	// Switching output format must re-render in the requested format.
	let concise = run_gdshine(&cache_dir, &["check", "--output-format", "concise", &project_arg]);
	assert_eq!(concise.status.code(), Some(1));
	let concise_out = String::from_utf8_lossy(&concise.stdout);
	assert!(concise_out.contains("error[type-mismatch]"), "{concise_out}");

	// Ignoring the rule in gdshine.toml must invalidate the cache.
	fs::write(project.join("gdshine.toml"), "[lint]\nignore = [\"type-mismatch\"]\n").unwrap();
	let ignored = run_gdshine(&cache_dir, &["check", &project_arg]);
	assert!(ignored.status.success(), "{}", String::from_utf8_lossy(&ignored.stdout));
}

#[test]
fn check_does_not_cache_missing_includes() {
	let root = TempDir::new("missing-include");
	let cache_dir = root.path().join("cache");
	let project = root.path().join("project");
	fs::create_dir_all(&project).unwrap();
	let shader = project.join("main.gdshader");
	fs::write(
		&shader,
		"shader_type spatial;\n#include \"late.gdshaderinc\"\nvoid fragment() {\n\tALBEDO = vec3(val());\n}\n",
	)
	.unwrap();

	let project_arg = project.to_string_lossy().into_owned();
	let missing = run_gdshine(&cache_dir, &["check", &project_arg]);
	assert_eq!(missing.status.code(), Some(1));

	// Creating the previously-missing include without touching main.gdshader must immediately succeed.
	fs::write(project.join("late.gdshaderinc"), "float val() {\n\treturn 0.5;\n}\n").unwrap();
	let fixed = run_gdshine(&cache_dir, &["check", &project_arg]);
	assert!(fixed.status.success(), "{}", String::from_utf8_lossy(&fixed.stdout));
}

#[test]
fn format_cache_handles_check_and_in_place_writes() {
	let root = TempDir::new("cli-format");
	let cache_dir = root.path().join("cache");
	let project = root.path().join("project");
	fs::create_dir_all(&project).unwrap();
	let shader = project.join("messy.gdshader");
	fs::write(&shader, "shader_type spatial;\nvoid fragment(){ALBEDO=vec3(1.0);}\n").unwrap();

	let project_arg = project.to_string_lossy().into_owned();

	// format --check caches Changed.
	let check1 = run_gdshine(&cache_dir, &["format", "--check", &project_arg]);
	assert_eq!(check1.status.code(), Some(1));
	let check2 = run_gdshine(&cache_dir, &["format", "--check", &project_arg]);
	assert_eq!(check2.status.code(), Some(1));
	assert_eq!(check1.stdout, check2.stdout);

	// In-place format must NOT skip a cached Changed file; it must rewrite it and cache Unchanged.
	let write_run = run_gdshine(&cache_dir, &["format", &project_arg]);
	assert!(
		write_run.status.success(),
		"{}",
		String::from_utf8_lossy(&write_run.stdout)
	);
	assert!(String::from_utf8_lossy(&write_run.stdout).contains("1 file reformatted"));

	// Subsequent format --check must succeed (cached Unchanged).
	let check3 = run_gdshine(&cache_dir, &["format", "--check", &project_arg]);
	assert!(check3.status.success(), "{}", String::from_utf8_lossy(&check3.stdout));
	assert!(String::from_utf8_lossy(&check3.stdout).contains("1 already formatted"));
}

#[test]
fn no_cache_flag_skips_writing_cache() {
	let root = TempDir::new("no-cache");
	let cache_dir = root.path().join("cache");
	let project = root.path().join("project");
	fs::create_dir_all(&project).unwrap();
	fs::write(project.join("clean.gdshader"), "shader_type spatial;\n").unwrap();

	let project_arg = project.to_string_lossy().into_owned();
	let check_run = run_gdshine(&cache_dir, &["check", "--no-cache", &project_arg]);
	assert!(check_run.status.success());
	let fmt_run = run_gdshine(&cache_dir, &["format", "--check", "--no-cache", &project_arg]);
	assert!(fmt_run.status.success());
	assert!(!cache_dir.exists());
}
