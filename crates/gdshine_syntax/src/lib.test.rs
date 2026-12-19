use std::fs;

use super::*;

#[test]
fn parses_test_shaders() {
	insta::with_settings!({ snapshot_path => "__test__/snapshots", prepend_module_to_snapshot => false }, {
		insta::glob!("__test__/parser/*.gdshader", |path| {
			let text = fs::read_to_string(path).expect("test shader is readable");
			insta::assert_snapshot!(parse(&text).debug_dump());
		});
	});
}

#[test]
fn keeps_every_character() {
	insta::glob!("__test__/parser/*.gdshader", |path| {
		let text = fs::read_to_string(path).expect("test shader is readable");

		assert_eq!(parse(&text).syntax().to_string(), text);
	});
}

#[test]
fn parses_valid_shaders_without_errors() {
	for name in ["declarations", "statements", "expressions", "preprocessor"] {
		let path = format!("{}/src/__test__/parser/{name}.gdshader", env!("CARGO_MANIFEST_DIR"));
		let text = fs::read_to_string(&path).expect("test shader is readable");

		assert_eq!(parse(&text).errors(), [], "{name}.gdshader");
	}
}

#[test]
fn survives_arbitrary_prefixes_of_a_shader() {
	let path = format!("{}/src/__test__/parser/statements.gdshader", env!("CARGO_MANIFEST_DIR"));
	let text = fs::read_to_string(&path).expect("test shader is readable");

	for (end, _) in text.char_indices() {
		let prefix = &text[..end];
		assert_eq!(parse(prefix).syntax().to_string(), prefix);
	}
}

#[test]
fn survives_arbitrary_suffixes_of_a_shader() {
	let path = format!("{}/src/__test__/parser/statements.gdshader", env!("CARGO_MANIFEST_DIR"));
	let text = fs::read_to_string(&path).expect("test shader is readable");

	for (start, _) in text.char_indices() {
		let suffix = &text[start..];
		assert_eq!(parse(suffix).syntax().to_string(), suffix);
	}
}
