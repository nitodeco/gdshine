//! Runs Godot's compile-time checks on a shader, after preprocessing it.

use std::collections::HashSet;

use gdshine_semantic::analysis::{self, Check, Options};
use gdshine_semantic::preprocessor::{IncludeResolver, Preprocessed, SourceLocation, preprocess};
use gdshine_syntax::{SyntaxNode, TextRange, TextSize};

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
pub(crate) struct Analysis {
	pub(crate) diagnostics: Vec<Diagnostic>,
	/// Every word in the files the shader includes, when they could all be read.
	pub(crate) maybe_included_words: Option<HashSet<String>>,
}

fn included_words(preprocessed: &Preprocessed) -> HashSet<String> {
	preprocessed
		.files
		.iter()
		.skip(1)
		.flat_map(|file| {
			file.text
				.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
				.filter(|word| !word.is_empty())
				.map(str::to_owned)
				.collect::<Vec<_>>()
		})
		.collect()
}

/// Preprocesses a shader, following its includes with `resolver`, and runs Godot's compile-time checks on the result.
/// `root` is the parsed `source`, reused when preprocessing changes nothing. `name` identifies the shader to the
/// resolver, and `is_include` tells whether it is an include file.
#[must_use]
pub(crate) fn analyze(
	root: &SyntaxNode,
	name: &str,
	source: &str,
	resolver: &dyn IncludeResolver,
	is_include: bool,
) -> Analysis {
	let preprocessed = preprocess(name, source, resolver);
	let mut diagnostics: Vec<Diagnostic> = preprocessed
		.errors
		.iter()
		.map(|error| Diagnostic::new(Rule::PreprocessorError, &error.message, text_range(error.range.clone())))
		.collect();

	let reparsed;
	let analyzed_root = if preprocessed.text == source {
		root.clone()
	} else {
		reparsed = gdshine_syntax::parse(&preprocessed.text);
		if !reparsed.errors().is_empty() {
			return Analysis {
				diagnostics,
				maybe_included_words: None,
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
	let maybe_included_words = preprocessed.errors.is_empty().then(|| included_words(&preprocessed));
	Analysis {
		diagnostics,
		maybe_included_words,
	}
}
