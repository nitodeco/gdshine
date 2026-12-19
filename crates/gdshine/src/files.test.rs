use std::fs;
use std::path::Path;

use super::*;

#[test]
fn reads_the_configuration_next_to_the_first_path() {
	let project = std::env::temp_dir().join(format!("gdshine-files-test-{}", std::process::id()));
	fs::create_dir_all(project.join("shaders")).unwrap();
	fs::write(project.join("gdshine.toml"), "extensions = [\"clsl\"]\n").unwrap();
	fs::write(project.join("shaders/water.clsl"), "shader_type spatial;\n").unwrap();
	fs::write(project.join("shaders/sky.gdshader"), "shader_type sky;\n").unwrap();

	let found: Vec<PathBuf> = discover(std::slice::from_ref(&project))
		.unwrap()
		.map_files(|_| ())
		.results
		.into_iter()
		.map(|(path, ())| path)
		.collect();
	let shader_file = discover(&[project.join("shaders/sky.gdshader")]).unwrap();
	fs::remove_dir_all(&project).unwrap();

	assert_eq!(found, [project.join("shaders/water.clsl")]);
	assert_eq!(shader_file.config.extensions, ["clsl"]);
}

fn found_files(paths: &[PathBuf]) -> Vec<PathBuf> {
	discover(paths)
		.unwrap()
		.map_files(|_| ())
		.results
		.into_iter()
		.map(|(path, ())| path)
		.collect()
}

fn project(name: &str) -> PathBuf {
	let project = std::env::temp_dir().join(format!("gdshine-files-{name}-{}", std::process::id()));
	let _ = fs::remove_dir_all(&project);
	fs::create_dir_all(project.join("shaders")).unwrap();
	project
}

#[test]
fn skips_ignored_files_outside_git_repositories() {
	let project = project("ignored");
	fs::create_dir_all(project.join("generated")).unwrap();
	fs::write(project.join(".gitignore"), "generated/\n").unwrap();
	fs::write(project.join("generated/baked.gdshader"), "").unwrap();
	fs::write(project.join("shaders/water.gdshader"), "").unwrap();

	let found = found_files(std::slice::from_ref(&project));
	fs::remove_dir_all(&project).unwrap();

	assert_eq!(found, [project.join("shaders/water.gdshader")]);
}

#[test]
fn finds_extensions_in_any_case() {
	let project = project("case");
	fs::write(project.join("shaders/WATER.GDSHADER"), "").unwrap();

	let found = found_files(std::slice::from_ref(&project));
	fs::remove_dir_all(&project).unwrap();

	assert_eq!(found, [project.join("shaders/WATER.GDSHADER")]);
}

#[test]
fn works_on_file_reached_through_several_paths_once() {
	let project = project("twice");
	let shader = project.join("shaders/water.gdshader");
	fs::write(&shader, "").unwrap();

	let found = found_files(&[
		project.clone(),
		project.join("shaders"),
		shader.clone(),
		project.join("shaders").join(Path::new("../shaders/water.gdshader")),
	]);
	fs::remove_dir_all(&project).unwrap();

	assert_eq!(found, [shader]);
}

#[test]
fn rejects_paths_that_do_not_exist() {
	assert!(discover(&[PathBuf::from("no/such/directory")]).is_err());
}
