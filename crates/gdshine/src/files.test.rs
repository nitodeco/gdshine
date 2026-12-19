use std::fs;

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
