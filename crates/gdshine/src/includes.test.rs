use std::fs;
use std::path::PathBuf;

use gdshine_linter::IncludeResolver;

use super::{FileIncludes, is_include, shader_name};

fn project(name: &str) -> PathBuf {
	let root = std::env::temp_dir().join(format!("gdshine-includes-{name}-{}", std::process::id()));
	let _ = fs::remove_dir_all(&root);
	fs::create_dir_all(root.join("shaders/common")).expect("project directories can be created");
	fs::write(root.join("project.godot"), "").expect("project file can be written");
	fs::write(
		root.join("shaders/common/noise.gdshaderinc"),
		"float noise() { return 0.0; }\n",
	)
	.expect("include can be written");
	root
}

#[test]
fn resolves_resource_paths_from_project_root() {
	let root = project("resource");
	let shader = shader_name(&root.join("shaders/water.gdshader"));

	let (name, text) = FileIncludes
		.resolve(&shader, "res://shaders/common/noise.gdshaderinc")
		.expect("include resolves");

	assert!(name.ends_with("noise.gdshaderinc"));
	assert_eq!(text, "float noise() { return 0.0; }\n");
	let _ = fs::remove_dir_all(root);
}

#[test]
fn resolves_relative_paths_from_including_file() {
	let root = project("relative");
	let shader = shader_name(&root.join("shaders/water.gdshader"));

	assert!(FileIncludes.resolve(&shader, "common/noise.gdshaderinc").is_some());
	assert!(FileIncludes.resolve(&shader, "missing.gdshaderinc").is_none());
	let _ = fs::remove_dir_all(root);
}

#[test]
fn recognizes_include_extensions() {
	assert!(is_include(&PathBuf::from("noise.gdshaderinc")));
	assert!(is_include(&PathBuf::from("noise.clslinc")));
	assert!(!is_include(&PathBuf::from("water.gdshader")));
}
