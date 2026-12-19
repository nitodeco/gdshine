use std::fmt::Write;
use std::fs;

use gdshine_syntax::parse;

use super::{Rule, lint};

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
