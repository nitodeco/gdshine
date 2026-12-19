use std::fmt::Write;
use std::path::Path;

use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use gdshine_syntax::SyntaxError;

/// Renders syntax errors with the lines of source they point at.
pub fn render_syntax_errors(path: &Path, source: &str, errors: &[SyntaxError]) -> String {
	let renderer = Renderer::styled();
	let display_path = path.display().to_string();

	errors.iter().fold(String::new(), |mut output, syntax_error| {
		let span = usize::from(syntax_error.range.start())..usize::from(syntax_error.range.end());
		let report = [Level::ERROR.primary_title(&syntax_error.message).element(
			Snippet::source(source)
				.path(display_path.as_str())
				.annotation(AnnotationKind::Primary.span(span)),
		)];
		let _ = writeln!(output, "{}\n", renderer.render(&report));
		output
	})
}

pub fn plural<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
	if count == 1 { singular } else { plural }
}
