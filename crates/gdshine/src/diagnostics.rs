use std::fmt::Write;
use std::path::Path;

use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use gdshine_linter::Diagnostic;
use gdshine_syntax::{SyntaxError, TextRange};

/// A problem to show to the user: a syntax error, or a diagnostic with its rule name.
pub struct Problem<'a> {
	pub maybe_rule: Option<&'a str>,
	pub is_error: bool,
	pub message: &'a str,
	pub range: TextRange,
}

impl<'a> From<&'a SyntaxError> for Problem<'a> {
	fn from(syntax_error: &'a SyntaxError) -> Self {
		Self {
			maybe_rule: None,
			is_error: true,
			message: &syntax_error.message,
			range: syntax_error.range,
		}
	}
}

impl<'a> From<&'a Diagnostic> for Problem<'a> {
	fn from(diagnostic: &'a Diagnostic) -> Self {
		Self {
			maybe_rule: Some(diagnostic.rule.name()),
			is_error: diagnostic.rule.is_error(),
			message: &diagnostic.message,
			range: diagnostic.range,
		}
	}
}

/// Renders problems with the lines of source they point at, as errors or warnings.
pub fn render_problems<'a>(path: &Path, source: &str, problems: impl IntoIterator<Item = Problem<'a>>) -> String {
	let renderer = Renderer::styled();
	let display_path = path.display().to_string();

	problems.into_iter().fold(String::new(), |mut output, problem| {
		let span = usize::from(problem.range.start())..usize::from(problem.range.end());
		let snippet = Snippet::source(source)
			.path(display_path.as_str())
			.annotation(AnnotationKind::Primary.span(span));
		let level = if problem.is_error { Level::ERROR } else { Level::WARNING };
		let title = match problem.maybe_rule {
			Some(rule) => level.primary_title(problem.message).id(rule),
			None => level.primary_title(problem.message),
		};
		let report = [title.element(snippet)];
		let _ = writeln!(output, "{}\n", renderer.render(&report));
		output
	})
}

pub fn plural<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
	if count == 1 { singular } else { plural }
}
