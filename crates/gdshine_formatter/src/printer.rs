//! Walks the tokens of a syntax tree in order and writes them out with normalized whitespace.

use std::borrow::Cow;

use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use crate::layout::{self, LineRole, LineStart};

/// Lines that continue a statement are indented two levels deeper than the statement.
const CONTINUATION_INDENT: usize = 2;

pub(crate) fn print(root: &SyntaxNode) -> String {
	let mut printer = Printer::default();

	for token in root
		.descendants_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
	{
		match token.kind() {
			SyntaxKind::Whitespace => printer.source_line_breaks += token.text().matches('\n').count(),
			SyntaxKind::LineComment | SyntaxKind::BlockComment => printer.comment(&token),
			SyntaxKind::PreprocessorDirective => printer.directive(&token),
			_ => printer.significant(&token),
		}
	}

	if !printer.output.is_empty() {
		printer.output.push('\n');
	}

	printer.output
}

/// The text a token is printed as. Floats get a digit on both sides of the point, so `5.` becomes `5.0`.
pub(crate) fn token_text(kind: SyntaxKind, text: &str) -> Cow<'_, str> {
	if kind != SyntaxKind::FloatNumber {
		return Cow::Borrowed(text);
	}

	let Some(point) = text.find('.') else {
		return Cow::Borrowed(text);
	};

	let (whole, fraction_and_rest) = text.split_at(point);
	let fraction_and_rest = &fraction_and_rest[1..];
	let needs_leading_zero = whole.is_empty();
	let needs_trailing_zero = !fraction_and_rest.starts_with(|character: char| character.is_ascii_digit());
	if !needs_leading_zero && !needs_trailing_zero {
		return Cow::Borrowed(text);
	}

	let leading = if needs_leading_zero { "0" } else { whole };
	let trailing_zero = if needs_trailing_zero { "0" } else { "" };

	Cow::Owned(format!("{leading}.{trailing_zero}{fraction_and_rest}"))
}

/// The printer's state is a handful of independent facts about what was printed last.
#[allow(clippy::struct_excessive_bools)]
#[derive(Default)]
struct Printer {
	output: String,
	/// Line breaks in the input since the last token, comment or directive that was printed.
	source_line_breaks: usize,
	/// The indentation of the statement the current line belongs to.
	statement_indent: usize,
	/// The last significant token printed, for spacing.
	previous_token: Option<SyntaxToken>,
	/// Whether the last thing printed was a comment, so the next token needs a space or a new line.
	previous_was_comment: bool,
	/// Set after a line comment or directive: the next token must go on a new line.
	must_break: bool,
	/// Whether the last thing printed opened a block, struct or switch.
	is_after_opening_brace: bool,
	/// Whether the last line printed held only a comment or a directive.
	is_after_comment_line: bool,
	/// Whether a top-level function just ended, so the next top-level line needs a blank line before it.
	is_after_function: bool,
}

impl Printer {
	fn source_blank_lines(&self) -> usize {
		self.source_line_breaks.saturating_sub(1).min(1)
	}

	fn start_line(&mut self, indent: usize, blank_lines: usize) {
		if !self.output.is_empty() {
			let line_breaks = if self.is_after_opening_brace {
				1
			} else {
				1 + blank_lines
			};
			self.output.extend(std::iter::repeat_n('\n', line_breaks));
		}
		self.output.extend(std::iter::repeat_n('\t', indent));
		self.source_line_breaks = 0;
		self.must_break = false;
	}

	fn significant(&mut self, token: &SyntaxToken) {
		let has_source_line_break = self.source_line_breaks > 0 || self.output.is_empty();

		if let Some(line_start) = layout::line_start(token, has_source_line_break) {
			let blank_lines = self.blank_lines_before(line_start);
			self.start_line(line_start.indent, blank_lines);
			self.statement_indent = line_start.indent;
			self.is_after_comment_line = false;
			if line_start.indent == 0 && line_start.role != LineRole::ClosingBrace {
				self.is_after_function = false;
			}
		} else if self.must_break || (has_source_line_break && keeps_line_break_before(token)) {
			let closes_continuation = matches!(token.kind(), SyntaxKind::RParen | SyntaxKind::RBracket);
			let indent = if closes_continuation {
				self.statement_indent
			} else {
				self.statement_indent + CONTINUATION_INDENT
			};
			self.start_line(indent, 0);
		} else if self.needs_space_before(token) {
			self.output.push(' ');
		}

		self.output.push_str(&token_text(token.kind(), token.text()));

		self.is_after_opening_brace = token.kind() == SyntaxKind::LBrace && layout::is_structural_brace(token);
		if token.kind() == SyntaxKind::RBrace && closes_top_level_function(token) {
			self.is_after_function = true;
		}
		self.source_line_breaks = 0;
		self.previous_was_comment = false;
		self.previous_token = Some(token.clone());
	}

	fn blank_lines_before(&self, line_start: LineStart) -> usize {
		match line_start.role {
			LineRole::ClosingBrace => 0,
			LineRole::TopLevel { is_function }
				if (is_function || self.is_after_function) && !self.is_after_comment_line =>
			{
				1
			}
			LineRole::TopLevel { .. } | LineRole::Nested => self.source_blank_lines(),
		}
	}

	fn comment(&mut self, comment: &SyntaxToken) {
		let is_own_line = self.source_line_breaks > 0 || self.output.is_empty();

		if is_own_line {
			let next_token = next_significant_token(comment);
			let indent = next_token.as_ref().map_or(0, |token| self.comment_indent(token));
			let is_top_level_group_start = indent == 0 && !self.is_after_comment_line;
			let starts_function_group = next_token
				.as_ref()
				.and_then(|token| layout::line_start(token, true))
				.is_some_and(|line_start| line_start.role == LineRole::TopLevel { is_function: true });
			let blank_lines = if is_top_level_group_start && (starts_function_group || self.is_after_function) {
				1
			} else {
				self.source_blank_lines()
			};

			self.start_line(indent, blank_lines);
			self.is_after_comment_line = true;
			if indent == 0 {
				self.is_after_function = false;
			}
			self.output.push_str(&reindent_comment(comment.text(), indent));
		} else {
			self.output.push(' ');
			self.output.push_str(comment.text().trim_end());
		}

		self.must_break = comment.kind() == SyntaxKind::LineComment;
		self.is_after_opening_brace = false;
		self.previous_was_comment = true;
		self.source_line_breaks = 0;
	}

	/// The indentation of a comment on its own line: that of the code after it.
	fn comment_indent(&self, next_token: &SyntaxToken) -> usize {
		match layout::line_start(next_token, true) {
			Some(LineStart {
				indent,
				role: LineRole::ClosingBrace,
			}) => indent + 1,
			Some(line_start) => line_start.indent,
			None => self.statement_indent + CONTINUATION_INDENT,
		}
	}

	fn directive(&mut self, directive: &SyntaxToken) {
		let text = directive.text().trim_end();
		let name = text.trim_start_matches('#').trim_start();
		let opens_condition = name.starts_with("if") || name.starts_with("el");
		let continues_condition = name.starts_with("el") || name.starts_with("endif");

		let blank_lines = if self.is_after_function && !self.is_after_comment_line && !continues_condition {
			1
		} else {
			self.source_blank_lines()
		};

		self.start_line(0, blank_lines);
		self.output.push_str(text);
		self.must_break = true;
		self.is_after_opening_brace = false;
		self.is_after_comment_line = opens_condition;
		self.is_after_function = false;
		self.previous_was_comment = true;
	}

	fn needs_space_before(&self, token: &SyntaxToken) -> bool {
		if self.previous_was_comment {
			return true;
		}

		let Some(previous) = &self.previous_token else {
			return false;
		};

		let kind = token.kind();
		let parent_kind = token.parent().map(|parent| parent.kind());
		let previous_kind = previous.kind();
		let previous_parent_kind = previous.parent().map(|parent| parent.kind());

		let is_previous_prefix_operator =
			previous_parent_kind == Some(SyntaxKind::PrefixExpr) && previous_kind != SyntaxKind::LParen;
		if matches!(
			previous_kind,
			SyntaxKind::LParen | SyntaxKind::LBracket | SyntaxKind::Dot
		) || is_previous_prefix_operator
		{
			return false;
		}

		match kind {
			SyntaxKind::RParen
			| SyntaxKind::RBracket
			| SyntaxKind::LBracket
			| SyntaxKind::Comma
			| SyntaxKind::Semicolon
			| SyntaxKind::Dot => false,
			SyntaxKind::PlusPlus | SyntaxKind::MinusMinus => parent_kind != Some(SyntaxKind::PostfixExpr),
			SyntaxKind::LParen => !matches!(previous_kind, SyntaxKind::Ident | SyntaxKind::RBracket),
			SyntaxKind::Colon => !matches!(parent_kind, Some(SyntaxKind::CaseClause | SyntaxKind::DefaultClause)),
			SyntaxKind::RBrace => previous_kind != SyntaxKind::LBrace && parent_kind != Some(SyntaxKind::InitList),
			_ => !(previous_kind == SyntaxKind::LBrace && previous_parent_kind == Some(SyntaxKind::InitList)),
		}
	}
}

/// Whether a line break the input has before `token` is kept. Punctuation that ends a line moves up instead.
fn keeps_line_break_before(token: &SyntaxToken) -> bool {
	match token.kind() {
		SyntaxKind::Semicolon | SyntaxKind::Comma => false,
		SyntaxKind::LBrace => !layout::is_structural_brace(token),
		_ => true,
	}
}

fn closes_top_level_function(token: &SyntaxToken) -> bool {
	token.parent().is_some_and(|block| {
		block.kind() == SyntaxKind::Block
			&& block.parent().is_some_and(|function| {
				function.kind() == SyntaxKind::FnDef
					&& function.parent().is_some_and(|root| root.kind() == SyntaxKind::Root)
			})
	})
}

fn next_significant_token(token: &SyntaxToken) -> Option<SyntaxToken> {
	std::iter::successors(token.next_token(), SyntaxToken::next_token).find(|candidate| !candidate.kind().is_trivia())
}

/// Re-indents the follow-up lines of a block comment that start with `*`, so doc comments line up.
fn reindent_comment(text: &str, indent: usize) -> String {
	let text = text.trim_end();
	if !text.contains('\n') {
		return text.to_owned();
	}

	let mut lines = text.lines();
	let first_line = lines.next().unwrap_or_default().trim_end();
	let indentation = "\t".repeat(indent);

	lines.fold(first_line.to_owned(), |mut reindented, line| {
		reindented.push('\n');
		let trimmed = line.trim_start();
		if trimmed.starts_with('*') {
			reindented.push_str(&indentation);
			reindented.push(' ');
			reindented.push_str(trimmed.trim_end());
		} else {
			reindented.push_str(line.trim_end());
		}
		reindented
	})
}
