//! Writes a syntax tree back out with normalized whitespace, in a single pass over its tokens.
//!
//! The printer keeps a stack of the nodes it is inside, so it knows each token's context without looking at the
//! tree around it. Comments and directives are held back until the next significant token, because where they go
//! depends on the code that follows them.

use std::borrow::Cow;

use gdshine_syntax::{SyntaxKind, Tree, WalkEvent};

use crate::is_statement;

/// Lines that continue a statement are indented two levels deeper than the statement.
const CONTINUATION_INDENT: usize = 2;

pub(crate) fn print(tree: &Tree) -> String {
	let mut printer = Printer {
		output: String::with_capacity(tree.text().len() + 64),
		..Printer::default()
	};

	for event in tree.walk() {
		match event {
			WalkEvent::Enter(kind) => printer.enter(kind),
			WalkEvent::Token(kind, text) => printer.token(kind, text),
			WalkEvent::Leave => {
				printer.frames.pop();
			}
		}
	}
	printer.flush_trivia(None);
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

/// A node the printer is inside.
struct Frame {
	kind: SyntaxKind,
	/// How many blocks, structs, switches and case clauses enclose the node: its indentation.
	depth: usize,
	/// The kind of the significant element before the node in its parent.
	previous_sibling: Option<SyntaxKind>,
	/// The kind of the last significant element seen in the node so far.
	last_child: Option<SyntaxKind>,
	/// Whether the node's first significant token has been printed.
	has_started: bool,
}

/// A token that starts a new line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineStart {
	indent: usize,
	role: LineRole,
	/// The frame of the statement the line holds, when it is the body of a control statement without braces. What
	/// is inside it is indented from there.
	maybe_body_frame: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineRole {
	/// A top-level declaration. Functions are surrounded by blank lines.
	TopLevel { is_function: bool },
	/// A statement, struct member, case clause or the body of a control statement.
	Nested,
	/// The `}` that closes a block, struct or switch.
	ClosingBrace,
}

/// A comment or directive waiting for the next significant token.
struct PendingTrivia<'a> {
	kind: SyntaxKind,
	text: &'a str,
	line_breaks_before: usize,
}

/// The previous significant token, for spacing.
#[derive(Clone, Copy)]
struct PreviousToken {
	kind: SyntaxKind,
	parent_kind: SyntaxKind,
}

/// The printer's state is a handful of independent facts about what was printed last.
#[allow(clippy::struct_excessive_bools)]
#[derive(Default)]
struct Printer<'a> {
	output: String,
	frames: Vec<Frame>,
	pending_trivia: Vec<PendingTrivia<'a>>,
	/// Line breaks in the input since the last token, comment or directive.
	source_line_breaks: usize,
	/// Whether the input had a line break anywhere between the previous significant token and the current one.
	has_line_break_since_token: bool,
	/// The indentation of the statement the current line belongs to.
	statement_indent: usize,
	previous_token: Option<PreviousToken>,
	/// Whether the last thing printed was a comment, so the next token needs a space or a new line.
	previous_was_comment: bool,
	/// Set after a line comment or directive: the next token must go on a new line.
	must_break: bool,
	/// Whether the last thing printed opened a block, struct or switch.
	is_after_opening_brace: bool,
	/// Whether the last line printed held only a comment or a conditional directive.
	is_after_comment_line: bool,
	/// Whether a top-level function just ended, so the next top-level line needs a blank line before it.
	is_after_function: bool,
}

fn is_braced_container(kind: SyntaxKind) -> bool {
	matches!(kind, SyntaxKind::Block | SyntaxKind::StructDef | SyntaxKind::SwitchStmt)
}

fn adds_indentation(kind: SyntaxKind) -> bool {
	is_braced_container(kind) || matches!(kind, SyntaxKind::CaseClause | SyntaxKind::DefaultClause)
}

fn is_line_node(kind: SyntaxKind, parent_kind: SyntaxKind) -> bool {
	match parent_kind {
		SyntaxKind::Root => true,
		SyntaxKind::Block | SyntaxKind::CaseClause | SyntaxKind::DefaultClause => is_statement(kind),
		SyntaxKind::StructDef => kind == SyntaxKind::StructField,
		SyntaxKind::SwitchStmt => matches!(kind, SyntaxKind::CaseClause | SyntaxKind::DefaultClause),
		_ => false,
	}
}

/// Whether a node is the statement controlled by an `if`, `else`, `for`, `while` or `do`.
fn is_body(kind: SyntaxKind, parent_kind: SyntaxKind, previous_sibling: Option<SyntaxKind>) -> bool {
	if !is_statement(kind) {
		return false;
	}

	match parent_kind {
		SyntaxKind::IfStmt | SyntaxKind::ForStmt | SyntaxKind::WhileStmt => {
			previous_sibling == Some(SyntaxKind::RParen)
		}
		SyntaxKind::DoWhileStmt => previous_sibling == Some(SyntaxKind::DoKw),
		SyntaxKind::ElseBranch => previous_sibling == Some(SyntaxKind::ElseKw),
		_ => false,
	}
}

impl<'a> Printer<'a> {
	fn enter(&mut self, kind: SyntaxKind) {
		let frame = match self.frames.last_mut() {
			Some(parent) => {
				let previous_sibling = parent.last_child.replace(kind);
				Frame {
					kind,
					depth: parent.depth + usize::from(adds_indentation(parent.kind)),
					previous_sibling,
					last_child: None,
					has_started: false,
				}
			}
			None => Frame {
				kind,
				depth: 0,
				previous_sibling: None,
				last_child: None,
				has_started: false,
			},
		};
		self.frames.push(frame);
	}

	fn token(&mut self, kind: SyntaxKind, text: &'a str) {
		match kind {
			SyntaxKind::Whitespace => {
				let line_breaks = text.bytes().filter(|&byte| byte == b'\n').count();
				self.source_line_breaks += line_breaks;
				self.has_line_break_since_token |= line_breaks > 0;
			}
			SyntaxKind::LineComment | SyntaxKind::BlockComment | SyntaxKind::PreprocessorDirective => {
				self.pending_trivia.push(PendingTrivia {
					kind,
					text,
					line_breaks_before: self.source_line_breaks,
				});
				self.source_line_breaks = 0;
			}
			_ => self.significant(kind, text),
		}
	}

	/// The frames whose first significant token is the current one: the nodes it starts.
	fn first_unstarted_frame(&self) -> usize {
		self.frames
			.iter()
			.rposition(|frame| frame.has_started)
			.map_or(0, |index| index + 1)
	}

	/// Where the current token goes: on a new line (and at which indentation), or on the current line.
	fn line_start(&self, kind: SyntaxKind) -> Option<LineStart> {
		let has_source_line_break = self.has_line_break_since_token || self.output.is_empty();
		let top = self.frames.last()?;

		match kind {
			SyntaxKind::RBrace if is_braced_container(top.kind) => {
				let is_empty = self.is_after_opening_brace && self.pending_trivia.is_empty();
				return (!is_empty).then_some(LineStart {
					indent: top.depth,
					role: LineRole::ClosingBrace,
					maybe_body_frame: None,
				});
			}
			SyntaxKind::ElseKw | SyntaxKind::WhileKw
				if matches!(top.kind, SyntaxKind::ElseBranch | SyntaxKind::DoWhileStmt) =>
			{
				let follows_block = self
					.previous_token
					.is_some_and(|previous| previous.kind == SyntaxKind::RBrace);
				return (!follows_block).then_some(LineStart {
					indent: top.depth,
					role: LineRole::Nested,
					maybe_body_frame: None,
				});
			}
			_ => {}
		}

		let starting_frames = || {
			let first_unstarted = self.first_unstarted_frame().max(1);
			self.frames[first_unstarted - 1..].windows(2)
		};

		if let Some([parent, frame]) =
			starting_frames().find(|pair| matches!(pair, [parent, frame] if is_line_node(frame.kind, parent.kind)))
		{
			let role = if parent.kind == SyntaxKind::Root {
				LineRole::TopLevel {
					is_function: frame.kind == SyntaxKind::FnDef,
				}
			} else {
				LineRole::Nested
			};
			return Some(LineStart {
				indent: frame.depth,
				role,
				maybe_body_frame: None,
			});
		}

		let first_candidate = self.first_unstarted_frame().max(1) - 1;
		let body_offset = starting_frames().position(
			|pair| matches!(pair, [parent, frame] if is_body(frame.kind, parent.kind, frame.previous_sibling)),
		)?;
		let [parent, frame] = &self.frames[first_candidate + body_offset..first_candidate + body_offset + 2] else {
			return None;
		};

		let is_braced = frame.kind == SyntaxKind::Block;
		if is_braced || !has_source_line_break {
			return None;
		}

		let is_else_if = frame.kind == SyntaxKind::IfStmt && parent.kind == SyntaxKind::ElseBranch;
		let indent = if is_else_if { parent.depth } else { parent.depth + 1 };

		Some(LineStart {
			indent,
			role: LineRole::Nested,
			maybe_body_frame: Some(first_candidate + body_offset + 1),
		})
	}

	fn significant(&mut self, kind: SyntaxKind, text: &str) {
		let maybe_line_start = self.line_start(kind);
		self.flush_trivia(maybe_line_start);

		let has_source_line_break = self.source_line_breaks > 0 || self.output.is_empty();
		let parent_kind = self.frames.last().map_or(SyntaxKind::Root, |frame| frame.kind);

		if let Some(line_start) = maybe_line_start {
			if let Some(body_frame) = line_start.maybe_body_frame.and_then(|index| self.frames.get_mut(index)) {
				body_frame.depth = line_start.indent;
			}
			let blank_lines = self.blank_lines_before(line_start);
			self.start_line(line_start.indent, blank_lines);
			self.statement_indent = line_start.indent;
			self.is_after_comment_line = false;
			if line_start.indent == 0 && line_start.role != LineRole::ClosingBrace {
				self.is_after_function = false;
			}
		} else if self.must_break || (has_source_line_break && keeps_line_break_before(kind, parent_kind)) {
			// Closing brackets line up with the statement, and so does a `{` that a comment keeps off its line.
			let is_at_statement_indent = matches!(
				kind,
				SyntaxKind::RParen | SyntaxKind::RBracket | SyntaxKind::RBrace | SyntaxKind::LBrace
			);
			let indent = if is_at_statement_indent {
				self.statement_indent
			} else {
				self.statement_indent + CONTINUATION_INDENT
			};
			self.start_line(indent, 0);
		} else if self.needs_space_before(kind, parent_kind) {
			self.output.push(' ');
		}

		self.output.push_str(&token_text(kind, text));

		self.is_after_opening_brace = kind == SyntaxKind::LBrace && is_braced_container(parent_kind);
		if kind == SyntaxKind::RBrace && self.closes_top_level_function() {
			self.is_after_function = true;
		}

		let first_unstarted = self.first_unstarted_frame();
		for frame in &mut self.frames[first_unstarted..] {
			frame.has_started = true;
		}
		if let Some(top) = self.frames.last_mut() {
			top.last_child = Some(kind);
		}

		self.source_line_breaks = 0;
		self.has_line_break_since_token = false;
		self.previous_was_comment = false;
		self.previous_token = Some(PreviousToken { kind, parent_kind });
	}

	fn closes_top_level_function(&self) -> bool {
		let mut enclosing = self.frames.iter().rev().map(|frame| frame.kind);

		enclosing.next() == Some(SyntaxKind::Block)
			&& enclosing.next() == Some(SyntaxKind::FnDef)
			&& enclosing.next() == Some(SyntaxKind::Root)
	}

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

	/// Prints the comments and directives held back before the next significant token, whose line start is given.
	fn flush_trivia(&mut self, next_line_start: Option<LineStart>) {
		if self.pending_trivia.is_empty() {
			return;
		}

		let line_breaks_after = self.source_line_breaks;
		for pending in std::mem::take(&mut self.pending_trivia) {
			self.source_line_breaks = pending.line_breaks_before;
			if pending.kind == SyntaxKind::PreprocessorDirective {
				self.directive(pending.text);
			} else {
				self.comment(pending.kind, pending.text, next_line_start);
			}
		}
		self.source_line_breaks = line_breaks_after;
	}

	fn comment(&mut self, kind: SyntaxKind, text: &str, next_line_start: Option<LineStart>) {
		let is_own_line = self.source_line_breaks > 0 || self.output.is_empty();

		if is_own_line {
			let indent = match next_line_start {
				Some(LineStart {
					indent,
					role: LineRole::ClosingBrace,
					..
				}) => indent + 1,
				Some(line_start) => line_start.indent,
				None if self.frames.is_empty() => 0,
				None => self.statement_indent + CONTINUATION_INDENT,
			};
			let is_top_level_group_start = indent == 0 && !self.is_after_comment_line;
			let starts_function_group =
				next_line_start.is_some_and(|line_start| line_start.role == LineRole::TopLevel { is_function: true });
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
			push_reindented_comment(&mut self.output, text, indent);
		} else {
			self.output.push(' ');
			self.output.push_str(text.trim_end());
		}

		self.must_break = kind == SyntaxKind::LineComment;
		self.is_after_opening_brace = false;
		self.previous_was_comment = true;
		self.source_line_breaks = 0;
	}

	fn directive(&mut self, directive: &str) {
		let text = directive.trim_end();
		let name = text.trim_start_matches('#').trim_start();
		let opens_condition = name.starts_with("if") || name.starts_with("el");
		let continues_condition = name.starts_with("el") || name.starts_with("endif");

		let blank_lines = if self.is_after_function && !self.is_after_comment_line && !continues_condition {
			1
		} else {
			self.source_blank_lines()
		};

		self.start_line(0, blank_lines);
		self.output.push_str(&text.replace("\r\n", "\n"));
		self.must_break = true;
		self.is_after_opening_brace = false;
		self.is_after_comment_line = opens_condition;
		self.is_after_function = false;
		self.previous_was_comment = true;
	}

	fn needs_space_before(&self, kind: SyntaxKind, parent_kind: SyntaxKind) -> bool {
		if self.previous_was_comment {
			return true;
		}

		let Some(previous) = self.previous_token else {
			return false;
		};

		if would_merge(previous.kind, kind) {
			return true;
		}

		let is_previous_prefix_operator =
			previous.parent_kind == SyntaxKind::PrefixExpr && previous.kind != SyntaxKind::LParen;
		if matches!(
			previous.kind,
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
			| SyntaxKind::Semicolon => false,
			// `1 .x` would read as the float `1.` followed by `x` without the space.
			SyntaxKind::Dot => previous.kind == SyntaxKind::IntNumber,
			SyntaxKind::PlusPlus | SyntaxKind::MinusMinus => parent_kind != SyntaxKind::PostfixExpr,
			SyntaxKind::LParen => !matches!(previous.kind, SyntaxKind::Ident | SyntaxKind::RBracket),
			SyntaxKind::Colon => !matches!(parent_kind, SyntaxKind::CaseClause | SyntaxKind::DefaultClause),
			SyntaxKind::RBrace => previous.kind != SyntaxKind::LBrace && parent_kind != SyntaxKind::InitList,
			_ => !(previous.kind == SyntaxKind::LBrace && previous.parent_kind == SyntaxKind::InitList),
		}
	}
}

/// Whether two operators written without a space would read as a different operator, such as `+ +x` as `++x`.
fn would_merge(previous: SyntaxKind, next: SyntaxKind) -> bool {
	let is_plus = |kind| matches!(kind, SyntaxKind::Plus | SyntaxKind::PlusPlus);
	let is_minus = |kind| matches!(kind, SyntaxKind::Minus | SyntaxKind::MinusMinus);
	(is_plus(previous) && is_plus(next)) || (is_minus(previous) && is_minus(next))
}

/// Whether a line break the input has before a token is kept. Punctuation that ends a line moves up instead.
fn keeps_line_break_before(kind: SyntaxKind, parent_kind: SyntaxKind) -> bool {
	match kind {
		SyntaxKind::Semicolon | SyntaxKind::Comma => false,
		// The braces of a block with nothing in it stay together.
		SyntaxKind::LBrace | SyntaxKind::RBrace => !is_braced_container(parent_kind),
		// These follow the `}` of a block when they get here; otherwise they start a line of their own.
		SyntaxKind::ElseKw => parent_kind != SyntaxKind::ElseBranch,
		SyntaxKind::WhileKw => parent_kind != SyntaxKind::DoWhileStmt,
		_ => true,
	}
}

/// Writes a comment, re-indenting the follow-up lines of a block comment that start with `*` so doc comments line up.
fn push_reindented_comment(output: &mut String, text: &str, indent: usize) {
	let text = text.trim_end();
	let mut lines = text.split('\n');
	output.push_str(lines.next().unwrap_or_default().trim_end());

	for line in lines {
		output.push('\n');
		let trimmed = line.trim_start();
		if trimmed.starts_with('*') {
			output.extend(std::iter::repeat_n('\t', indent));
			output.push(' ');
			output.push_str(trimmed.trim_end());
		} else {
			output.push_str(line.trim_end());
		}
	}
}
