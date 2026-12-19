//! Automatic fixes for diagnostics that have one safe resolution.

use gdshine_semantic::builtins::{self, is_builtin_function};
use gdshine_semantic::types::DataType;
use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange, TextSize};

use crate::Diagnostic;
use crate::syntax::operator;

/// An edit that resolves a diagnostic: replace `range` with `replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
	pub range: TextRange,
	pub replacement: String,
}

/// Where a line starts, if only whitespace separates it from `token`, the token before a statement.
fn line_start(maybe_previous: Option<SyntaxToken>) -> Option<TextSize> {
	let Some(previous) = maybe_previous else {
		return Some(TextSize::new(0));
	};
	if previous.kind() != SyntaxKind::Whitespace {
		return None;
	}

	let newline = previous.text().rfind('\n')?;
	Some(previous.text_range().start() + TextSize::try_from(newline + 1).ok()?)
}

/// Where the next line starts, if only whitespace follows the statement before the line break.
fn line_end(maybe_next: Option<SyntaxToken>) -> Option<TextSize> {
	let next = maybe_next?;
	if next.kind() != SyntaxKind::Whitespace {
		return None;
	}

	let newline = next.text().find('\n')?;
	Some(next.text_range().start() + TextSize::try_from(newline + 1).ok()?)
}

/// How much of a whitespace token is spaces and tabs next to a statement: at its end if `is_before`, else at its
/// start.
fn horizontal_whitespace(maybe_token: Option<SyntaxToken>, is_before: bool) -> TextSize {
	let length = maybe_token
		.filter(|token| token.kind() == SyntaxKind::Whitespace)
		.map_or(0, |token| {
			let is_horizontal = |character: &char| matches!(character, ' ' | '\t');
			if is_before {
				token.text().chars().rev().take_while(is_horizontal).count()
			} else {
				token.text().chars().take_while(is_horizontal).count()
			}
		});
	TextSize::try_from(length).unwrap_or_default()
}

/// Removes the statements from `first` to `last`. Their lines go too when nothing else is on them; otherwise the
/// space that separated them from the rest of the line does. Statements that are the whole body of an `if` or a loop
/// are replaced with an empty block, so that the statement after them doesn't become the body.
pub(crate) fn remove_statements(first: &SyntaxNode, last: &SyntaxNode) -> Fix {
	let statements = TextRange::new(first.text_range().start(), last.text_range().end());
	let is_in_statement_list = first.parent().is_some_and(|parent| {
		matches!(
			parent.kind(),
			SyntaxKind::Block | SyntaxKind::CaseClause | SyntaxKind::DefaultClause
		)
	});
	if !is_in_statement_list {
		return Fix {
			range: statements,
			replacement: "{}".to_owned(),
		};
	}

	let maybe_previous = first.first_token().and_then(SyntaxToken::prev_token);
	let maybe_next = last.last_token().and_then(SyntaxToken::next_token);
	let range = match (line_start(maybe_previous), line_end(maybe_next)) {
		(Some(start), Some(end)) => TextRange::new(start, end),
		(Some(_), None) => TextRange::new(
			statements.start(),
			statements.end() + horizontal_whitespace(maybe_next, false),
		),
		(None, _) => TextRange::new(
			statements.start() - horizontal_whitespace(maybe_previous, true),
			statements.end(),
		),
	};

	Fix {
		range,
		replacement: String::new(),
	}
}

fn is_assignment(kind: SyntaxKind) -> bool {
	matches!(
		kind,
		SyntaxKind::Eq
			| SyntaxKind::PlusEq
			| SyntaxKind::MinusEq
			| SyntaxKind::StarEq
			| SyntaxKind::SlashEq
			| SyntaxKind::PercentEq
			| SyntaxKind::ShlEq
			| SyntaxKind::ShrEq
			| SyntaxKind::AmpEq
			| SyntaxKind::PipeEq
			| SyntaxKind::CaretEq
	)
}

/// Whether evaluating an expression changes nothing: no assignments, increments, or calls other than built-in
/// functions and constructors without `out` arguments.
pub(crate) fn has_no_side_effects(expression: &SyntaxNode) -> bool {
	expression.descendants().all(|node| match node.kind() {
		SyntaxKind::BinaryExpr => operator(&node).is_some_and(|token| !is_assignment(token.kind())),
		SyntaxKind::PrefixExpr | SyntaxKind::PostfixExpr => {
			operator(&node).is_some_and(|token| !matches!(token.kind(), SyntaxKind::PlusPlus | SyntaxKind::MinusMinus))
		}
		SyntaxKind::CallExpr => node.first_child().is_some_and(|callee| match callee.kind() {
			SyntaxKind::NameRef => callee.first_token().is_some_and(|name| {
				let name = name.text();
				DataType::from_name(name).is_some()
					|| (is_builtin_function(name) && builtins::out_arguments(name).is_empty())
			}),
			SyntaxKind::FieldExpr | SyntaxKind::IndexExpr => true,
			_ => false,
		}),
		SyntaxKind::Error => false,
		_ => true,
	})
}

/// Applies the fixes of `diagnostics` to `text`, skipping fixes that overlap an earlier one. Returns `None` when there
/// is nothing to fix.
#[must_use]
pub fn apply_fixes(text: &str, diagnostics: &[Diagnostic]) -> Option<String> {
	let mut fixes: Vec<&Fix> = diagnostics
		.iter()
		.filter_map(|diagnostic| diagnostic.maybe_fix.as_ref())
		.collect();
	if fixes.is_empty() {
		return None;
	}

	fixes.sort_by_key(|fix| (fix.range.start(), fix.range.end()));
	let mut output = String::with_capacity(text.len());
	let mut copied_until = 0_usize;
	for fix in fixes {
		let start = usize::from(fix.range.start());
		let end = usize::from(fix.range.end());
		if start < copied_until || end > text.len() {
			continue;
		}

		output.push_str(&text[copied_until..start]);
		output.push_str(&fix.replacement);
		copied_until = end;
	}
	output.push_str(&text[copied_until..]);

	(output != text).then_some(output)
}
