use std::fmt::Write;
use std::fs;

use gdshine_syntax::parse;

use super::{Options, analyze};

fn analysis_report(text: &str, options: Options) -> String {
	let parsed = parse(text);
	assert_eq!(parsed.errors(), [], "test shaders have no syntax errors");

	analyze(&parsed.syntax(), options)
		.iter()
		.fold(String::new(), |mut report, diagnostic| {
			let start = usize::from(diagnostic.range.start());
			let line = text[..start].matches('\n').count() + 1;
			let _ = writeln!(report, "{line}: {:?}: {}", diagnostic.check, diagnostic.message);
			report
		})
}

#[test]
fn analyzes_test_shaders() {
	insta::with_settings!({
		snapshot_path => "__test__/snapshots",
		prepend_module_to_snapshot => false,
	}, {
		insta::glob!("__test__/shaders/*.gdshader", |path| {
			let text = fs::read_to_string(path).expect("test shader is readable");
			insta::assert_snapshot!(analysis_report(&text, Options::default()));
		});
	});
}

#[test]
fn accepts_valid_shader() {
	let text = fs::read_to_string("src/analysis/__test__/shaders/valid.gdshader").expect("test shader is readable");

	assert_eq!(analysis_report(&text, Options::default()), "");
}

#[test]
fn include_files_have_no_shader_type_and_see_every_built_in() {
	let text = "float brightness(vec3 color) { return dot(color, vec3(0.3)) * TIME; }\nvoid fragment() { ALBEDO = vec3(undefined_name); }\n";
	let options = Options {
		is_include: true,
		has_hidden_names: false,
	};

	assert_eq!(analysis_report(text, options), "");
}

#[test]
fn hidden_names_are_not_reported() {
	let text = "shader_type spatial;\nvoid fragment() { ALBEDO = vec3(from_include); }\n";
	let options = Options {
		is_include: false,
		has_hidden_names: true,
	};

	assert_eq!(analysis_report(text, options), "");
}

#[test]
fn empty_shaders_need_no_shader_type() {
	assert_eq!(analysis_report("// nothing yet\n", Options::default()), "");
}

#[test]
fn warns_when_uniforms_exceed_buffer() {
	let text = "shader_type spatial;\nuniform mat4 transforms[1100];\nuniform mat4 more[100];\n";

	assert_eq!(
		analysis_report(text, Options::default()),
		"2: DeviceLimitExceeded: The total size of the uniform buffer for this shader on this device has been exceeded (76800/65536). The shader may not work correctly.\n"
	);
}
