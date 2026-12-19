use std::fmt::Write;
use std::fs;

use gdshine_syntax::parse;

use super::{Rule, apply_fixes, lint};

fn lint_report(text: &str) -> String {
	let parsed = parse(text);
	assert_eq!(parsed.errors(), [], "test shaders have no syntax errors");

	lint(&parsed.syntax())
		.iter()
		.fold(String::new(), |mut report, diagnostic| {
			let start = usize::from(diagnostic.range.start());
			let line = text[..start].matches('\n').count() + 1;
			let snippet = &text[diagnostic.range];
			let _ = writeln!(
				report,
				"{line}: {} {}: `{snippet}`",
				diagnostic.rule.name(),
				diagnostic.message
			);
			report
		})
}

#[test]
fn lints_test_shaders() {
	insta::with_settings!({
		snapshot_path => "__test__/snapshots",
		prepend_module_to_snapshot => false,
	}, {
		insta::glob!("__test__/linter/*.gdshader", |path| {
			let text = fs::read_to_string(path).expect("test shader is readable");
			insta::assert_snapshot!(lint_report(&text));
		});
	});
}

#[test]
fn finds_nothing_in_clean_shaders() {
	let path = format!("{}/src/__test__/linter/clean.gdshader", env!("CARGO_MANIFEST_DIR"));
	let text = fs::read_to_string(&path).expect("test shader is readable");

	assert_eq!(lint_report(&text), "");
}

#[test]
fn rule_names_round_trip() {
	for rule in Rule::all() {
		assert_eq!(Rule::from_name(rule.name()), Some(rule));
	}
}

/// Applies fixes until none are left, as `gdshine check --fix` does.
fn fixed(text: &str) -> String {
	let mut current = text.to_owned();
	loop {
		let diagnostics = lint(&parse(&current).syntax());
		match apply_fixes(&current, &diagnostics) {
			Some(next) => current = next,
			None => return current,
		}
	}
}

#[test]
fn fixes_test_shaders() {
	insta::with_settings!({
		snapshot_path => "__test__/snapshots",
		prepend_module_to_snapshot => false,
	}, {
		insta::glob!("__test__/fix/*.gdshader", |path| {
			let text = fs::read_to_string(path).expect("test shader is readable");
			let fixed_text = fixed(&text);
			assert_eq!(parse(&fixed_text).errors(), [], "fixes keep shaders valid");
			insta::assert_snapshot!(fixed_text);
		});
	});
}

/// Resolves every include to one fixed file.
struct OneInclude(&'static str);

impl super::IncludeResolver for OneInclude {
	fn resolve(&self, _from_file: &str, include: &str) -> Option<(String, String)> {
		(include == "common.gdshaderinc").then(|| (include.to_owned(), self.0.to_owned()))
	}
}

fn checked_rules(text: &str, resolver: &dyn super::IncludeResolver) -> Vec<Rule> {
	let source = super::Source {
		name: "shader.gdshader",
		text,
		resolver,
		is_include: false,
	};
	super::check(&source)
		.diagnostics
		.into_iter()
		.map(|diagnostic| diagnostic.rule)
		.collect()
}

#[test]
fn checks_unused_globals_through_includes() {
	let text = "shader_type spatial;\n\nuniform float used_by_include;\nuniform float unused;\n\n#include \"common.gdshaderinc\"\n\nvoid fragment() {\n\tALBEDO = vec3(brightness());\n}\n";
	let include = "float brightness() {\n\treturn used_by_include;\n}\n";

	assert_eq!(checked_rules(text, &OneInclude(include)), [Rule::UnusedUniform]);
	assert_eq!(checked_rules(text, &super::NoIncludes), [Rule::PreprocessorError]);
}

fn syntax_error_messages(text: &str, resolver: &dyn super::IncludeResolver) -> Vec<String> {
	let source = super::Source {
		name: "shader.gdshader",
		text,
		resolver,
		is_include: false,
	};
	super::check(&source)
		.syntax_errors
		.into_iter()
		.map(|error| error.message)
		.collect()
}

#[test]
fn allows_anything_in_code_that_is_not_compiled() {
	let text = "shader_type spatial;\n\n#ifdef NEVER\nthis is not shader code {\n#endif\n\nvoid fragment() {\n#if 0\n\t}\n#else\n\tALBEDO = vec3(1.0);\n#endif\n}\n";

	assert_eq!(syntax_error_messages(text, &super::NoIncludes), [""; 0]);
	assert_eq!(checked_rules(text, &super::NoIncludes), []);
}

#[test]
fn allows_macros_that_stand_for_parts_of_statements() {
	let text = "shader_type spatial;\n\n#define REPEAT(count) for (int index = 0; index < count; index++)\n#define BODY { ALBEDO = vec3(1.0); }\n\nvoid fragment() {\n\tREPEAT(3) BODY\n}\n";

	assert_eq!(syntax_error_messages(text, &super::NoIncludes), [""; 0]);
	assert_eq!(checked_rules(text, &super::NoIncludes), []);
}

#[test]
fn reports_compile_errors_in_shaders_that_only_parse_after_preprocessing() {
	let text = "shader_type spatial;\n\n#define OPEN {\n\nvoid fragment() OPEN\n\tALBEDO = missing;\n}\n";

	assert_eq!(syntax_error_messages(text, &super::NoIncludes), [""; 0]);
	assert_eq!(checked_rules(text, &super::NoIncludes), [Rule::UndefinedName]);
}

#[test]
fn reports_syntax_errors_of_includes_at_the_include() {
	let text = "shader_type spatial;\n\n#include \"common.gdshaderinc\"\n\nvoid fragment() {\n}\n";
	let include = "float brightness() {\n\treturn 1.0\n}\n";

	assert_eq!(
		syntax_error_messages(text, &OneInclude(include)),
		["in common.gdshaderinc:2: expected `;`"]
	);
}

#[test]
fn reports_syntax_errors_that_preprocessing_leaves() {
	let text = "shader_type spatial;\n\n#define SCALE 2.0\n\nvoid fragment() {\n\tALBEDO = vec3(SCALE)\n}\n";

	assert_eq!(syntax_error_messages(text, &super::NoIncludes), ["expected `;`"]);
}
