use std::path::Path;

use gdshine_syntax::{TextRange, TextSize};

use super::*;

fn problem(message: &str, start: u32, end: u32) -> Problem<'_> {
	Problem {
		maybe_rule: Some("unused-variable"),
		is_error: false,
		message,
		range: TextRange::new(TextSize::new(start), TextSize::new(end)),
	}
}

#[test]
fn renders_concise_lines_with_character_columns() {
	let source = "// é\nvoid f() { int a; }\n";
	let output = render(
		OutputFormat::Concise,
		Path::new("a.gdshader"),
		source,
		[problem("`a` is never used", 21, 22)],
	);

	assert_eq!(output, "a.gdshader:2:16: warning[unused-variable]: `a` is never used\n");
}

#[test]
fn renders_escaped_github_commands() {
	let source = "a\nb\n";
	let output = render(
		OutputFormat::Github,
		Path::new("dir,x/a.gdshader"),
		source,
		[problem("50% off\nnext", 2, 3)],
	);

	assert_eq!(
		output,
		"::warning file=dir%2Cx/a.gdshader,line=2,col=1,endLine=2,endColumn=2,title=gdshine (unused-variable)::50%25 off%0Anext\n"
	);
}
