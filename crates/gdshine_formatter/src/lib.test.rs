use std::fs;

use super::*;

#[test]
fn formats_test_shaders() {
	insta::with_settings!({ snapshot_path => "__test__/snapshots", prepend_module_to_snapshot => false }, {
		insta::glob!("__test__/formatter/*.gdshader", |path| {
			let text = fs::read_to_string(path).expect("test shader is readable");
			insta::assert_snapshot!(format(&text).expect("test shader formats"));
		});
	});
}

#[test]
fn formatting_twice_changes_nothing() {
	insta::glob!("__test__/formatter/*.gdshader", |path| {
		let text = fs::read_to_string(path).expect("test shader is readable");
		let formatted = format(&text).expect("test shader formats");

		assert_eq!(format(&formatted).expect("formatted shader formats"), formatted);
	});
}

#[test]
fn refuses_shaders_with_syntax_errors() {
	assert!(matches!(
		format("void fragment() { float a = ; }"),
		Err(FormatError::Syntax(_))
	));
}

#[test]
fn keeps_empty_files_empty() {
	assert_eq!(format(""), Ok(String::new()));
	assert_eq!(format("\n\n"), Ok(String::new()));
}

#[test]
fn normalizes_floats() {
	assert_eq!(printer::token_text(SyntaxKind::FloatNumber, "5."), "5.0");
	assert_eq!(printer::token_text(SyntaxKind::FloatNumber, ".5"), "0.5");
	assert_eq!(printer::token_text(SyntaxKind::FloatNumber, "1.e3"), "1.0e3");
	assert_eq!(printer::token_text(SyntaxKind::FloatNumber, "2.f"), "2.0f");
	assert_eq!(printer::token_text(SyntaxKind::FloatNumber, "1.25"), "1.25");
	assert_eq!(printer::token_text(SyntaxKind::FloatNumber, "1e5"), "1e5");
}

#[test]
fn keeps_operators_that_would_merge_apart() {
	let text = "void f() {\n\tx = a + + -b;\n\ty = - -c;\n\tz = + ++d;\n}\n";

	assert_eq!(
		format(text),
		Ok("void f() {\n\tx = a + +-b;\n\ty = - -c;\n\tz = + ++d;\n}\n".to_owned())
	);
}

#[test]
fn keeps_space_between_integer_and_member() {
	assert_eq!(
		format("void f() {\n\tx = 2 .y;\n}\n"),
		Ok("void f() {\n\tx = 2 .y;\n}\n".to_owned())
	);
}

#[test]
fn converts_line_endings_inside_directives() {
	assert_eq!(
		format("#define SUM(a, b) \\\r\n\t((a) + (b))\r\nvoid f() {\r\n}\r\n"),
		Ok("#define SUM(a, b) \\\n\t((a) + (b))\n\nvoid f() {}\n".to_owned())
	);
}
