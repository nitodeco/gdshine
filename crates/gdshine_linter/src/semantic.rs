//! Runs Godot's compile-time checks on a shader, after preprocessing it.

use std::borrow::Cow;

use gdshine_semantic::analysis::{self, Check, Options};
use gdshine_semantic::preprocessor::{IncludeResolver, Preprocessed, SourceLocation, preprocess_tokens};
use gdshine_syntax::{Parse, SyntaxError, TextRange, TextSize, Token};

use crate::{Diagnostic, Rule};

fn rule(check: Check) -> Rule {
	match check {
		Check::UndefinedName => Rule::UndefinedName,
		Check::TypeMismatch => Rule::TypeMismatch,
		Check::InvalidCall => Rule::InvalidCall,
		Check::InvalidAssignment => Rule::InvalidAssignment,
		Check::InvalidMember => Rule::InvalidMember,
		Check::InvalidIndex => Rule::InvalidIndex,
		Check::Redefinition => Rule::Redefinition,
		Check::InvalidRenderMode => Rule::InvalidRenderMode,
		Check::InvalidHint => Rule::InvalidHint,
		Check::MissingReturn => Rule::MissingReturn,
		Check::Recursion => Rule::Recursion,
		Check::InvalidShaderType => Rule::InvalidShaderType,
		Check::InvalidStatement => Rule::InvalidStatement,
		Check::InvalidDeclaration => Rule::InvalidDeclaration,
		Check::FloatComparison => Rule::FloatComparison,
		Check::MagicPositionWrite => Rule::MagicPositionWrite,
		Check::DeviceLimitExceeded => Rule::DeviceLimitExceeded,
	}
}

fn text_range(range: std::ops::Range<usize>) -> TextRange {
	let to_size = |offset: usize| TextSize::try_from(offset).unwrap_or(TextSize::new(u32::MAX));
	TextRange::new(to_size(range.start), to_size(range.end.max(range.start)))
}

/// Where a diagnostic at `location` belongs in the shader, and the message to show there. Problems in included files
/// are shown at the `#include`, with the file and line they come from.
fn place(preprocessed: &Preprocessed, location: &SourceLocation, message: String) -> (TextRange, String) {
	let range = text_range(preprocessed.main_file_range(location));
	if location.file == 0 {
		return (range, message);
	}

	let Some(file) = preprocessed.files.get(location.file) else {
		return (range, message);
	};
	let line = file.text[..location.range.start.min(file.text.len())]
		.matches('\n')
		.count()
		+ 1;
	(range, format!("in {}:{line}: {message}", file.name))
}

/// What [`analyze`] found.
pub(crate) struct Analysis<'a> {
	/// The syntax errors of the preprocessed shader, when preprocessing changed it. They replace the errors of the
	/// shader as written, which may be in code that is never compiled or that only a macro completes.
	pub(crate) maybe_syntax_errors: Option<Vec<SyntaxError>>,
	pub(crate) diagnostics: Vec<Diagnostic>,
	/// The text of the files the shader includes, when they could all be read.
	pub(crate) maybe_included_texts: Option<Vec<Cow<'a, str>>>,
}

/// Preprocesses a shader, following its includes with `resolver`, and runs Godot's compile-time checks on the result.
/// `parsed` is the parsed `source`, reused when preprocessing changes nothing. `name` identifies the shader to the
/// resolver, and `is_include` tells whether it is an include file.
#[must_use]
pub(crate) fn analyze<'a>(
	parsed: &Parse,
	name: &'a str,
	source: &'a str,
	resolver: &dyn IncludeResolver,
	is_include: bool,
) -> Analysis<'a> {
	let root = parsed.syntax();
	let has_syntax_errors = !parsed.errors().is_empty();
	let tokens: Vec<Token> = root
		.tokens()
		.map(|token| Token {
			kind: token.kind(),
			len: token.text_range().len(),
		})
		.collect();
	let preprocessed = preprocess_tokens(name, source, &tokens, resolver);
	let mut diagnostics: Vec<Diagnostic> = preprocessed
		.errors
		.iter()
		.map(|error| Diagnostic::new(Rule::PreprocessorError, &error.message, text_range(error.range.clone())))
		.collect();

	let reparsed;
	let analyzed_root = if preprocessed.is_unchanged {
		if has_syntax_errors {
			return Analysis {
				maybe_syntax_errors: None,
				diagnostics,
				maybe_included_texts: None,
			};
		}
		root
	} else {
		reparsed = gdshine_syntax::parse(&preprocessed.text);
		if !reparsed.errors().is_empty() {
			// After a preprocessor error, such as a missing include, code that reads fine as written can turn into
			// nonsense. The preprocessor error is the one to fix.
			let is_only_fallout = !has_syntax_errors && !preprocessed.errors.is_empty();
			let mut syntax_errors: Vec<SyntaxError> = if is_only_fallout {
				Vec::new()
			} else {
				reparsed
					.errors()
					.iter()
					.map(|error| {
						let output_range = usize::from(error.range.start())..usize::from(error.range.end());
						let location = preprocessed.source_location(output_range);
						let (range, message) = place(&preprocessed, &location, error.message.clone());
						SyntaxError { message, range }
					})
					.collect()
			};
			syntax_errors.dedup();

			return Analysis {
				maybe_syntax_errors: Some(syntax_errors),
				diagnostics,
				maybe_included_texts: None,
			};
		}
		reparsed.syntax()
	};

	let options = Options {
		is_include,
		has_hidden_names: !preprocessed.errors.is_empty(),
	};
	for diagnostic in analysis::analyze(&analyzed_root, options) {
		let output_range = usize::from(diagnostic.range.start())..usize::from(diagnostic.range.end());
		let location = preprocessed.source_location(output_range);
		let (range, message) = place(&preprocessed, &location, diagnostic.message);
		diagnostics.push(Diagnostic::new(rule(diagnostic.check), message, range));
	}

	diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start(), diagnostic.rule));
	diagnostics.dedup();
	let maybe_included_texts = preprocessed
		.errors
		.is_empty()
		.then(|| preprocessed.files.into_iter().skip(1).map(|file| file.text).collect());
	Analysis {
		maybe_syntax_errors: (!preprocessed.is_unchanged).then(Vec::new),
		diagnostics,
		maybe_included_texts,
	}
}
