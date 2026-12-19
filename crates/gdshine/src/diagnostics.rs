use std::fmt::Write;
use std::path::Path;

use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use clap::ValueEnum;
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

/// How `check` prints problems.
#[derive(Clone, Copy, Default, ValueEnum)]
pub enum OutputFormat {
	/// Each problem with the lines of source it points at.
	#[default]
	Full,
	/// One line per problem: `path:line:column: level[rule]: message`.
	Concise,
	/// GitHub Actions workflow commands, which annotate the problems in pull requests.
	Github,
}

impl OutputFormat {
	pub fn as_u8(self) -> u8 {
		match self {
			Self::Full => 0,
			Self::Concise => 1,
			Self::Github => 2,
		}
	}
}

/// A one-based line and column, counting columns in characters.
struct Position {
	line: usize,
	column: usize,
}

fn position(source: &str, offset: usize) -> Position {
	let before = &source[..offset.min(source.len())];
	let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
	Position {
		line: before.matches('\n').count() + 1,
		column: before[line_start..].chars().count() + 1,
	}
}

/// Renders problems in the given format.
pub fn render<'a>(
	output_format: OutputFormat,
	path: &Path,
	source: &str,
	problems: impl IntoIterator<Item = Problem<'a>>,
) -> String {
	match output_format {
		OutputFormat::Full => render_problems(path, source, problems),
		OutputFormat::Concise => problems.into_iter().fold(String::new(), |mut output, problem| {
			let start = position(source, usize::from(problem.range.start()));
			let level = if problem.is_error { "error" } else { "warning" };
			let rule = problem.maybe_rule.map_or_default(|rule| format!("[{rule}]"));
			let _ = writeln!(
				output,
				"{}:{}:{}: {level}{rule}: {}",
				path.display(),
				start.line,
				start.column,
				problem.message
			);
			output
		}),
		OutputFormat::Github => problems.into_iter().fold(String::new(), |mut output, problem| {
			let start = position(source, usize::from(problem.range.start()));
			let end = position(source, usize::from(problem.range.end()));
			let level = if problem.is_error { "error" } else { "warning" };
			let title = match problem.maybe_rule {
				Some(rule) => format!("gdshine ({rule})"),
				None => "gdshine".to_owned(),
			};
			let _ = writeln!(
				output,
				"::{level} file={},line={},col={},endLine={},endColumn={},title={}::{}",
				escape_github_property(&path.display().to_string()),
				start.line,
				start.column,
				end.line,
				end.column,
				escape_github_property(&title),
				escape_github_data(problem.message)
			);
			output
		}),
	}
}

/// Renders a problem that has no location in the source, such as a file that could not be read.
pub fn render_file_error(output_format: OutputFormat, path: &Path, message: &str) -> String {
	match output_format {
		OutputFormat::Full => format!("error: {message}\n\n"),
		OutputFormat::Concise => format!("{}: error: {message}\n", path.display()),
		OutputFormat::Github => format!(
			"::error file={},title=gdshine::{}\n",
			escape_github_property(&path.display().to_string()),
			escape_github_data(message)
		),
	}
}

fn escape_github_data(text: &str) -> String {
	text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A")
}

fn escape_github_property(text: &str) -> String {
	escape_github_data(text).replace(':', "%3A").replace(',', "%2C")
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

#[cfg(test)]
#[path = "diagnostics.test.rs"]
mod tests;

pub fn plural<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
	if count == 1 { singular } else { plural }
}
