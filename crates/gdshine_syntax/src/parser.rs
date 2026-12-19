//! The parser core: a cursor over the non-trivia tokens that records events, and the step that turns the events into
//! a lossless rowan tree. The grammar itself lives in [`crate::grammar`].

use std::cell::Cell;

use rowan::{GreenNode, GreenNodeBuilder, TextRange, TextSize};

use crate::lexer::Token;
use crate::{SyntaxError, SyntaxKind};

/// How many times the parser may look at the same token before it is considered stuck.
const LOOKAHEAD_FUEL: u32 = 256;

enum Event {
	Open { kind: SyntaxKind },
	Close,
	Advance,
}

pub(crate) struct MarkOpened {
	index: usize,
}

pub(crate) struct MarkClosed {
	index: usize,
}

/// A token the grammar can see, with its position in the full token list.
struct SignificantToken {
	kind: SyntaxKind,
	range: TextRange,
}

pub(crate) struct Parser {
	significant_tokens: Vec<SignificantToken>,
	position: usize,
	fuel: Cell<u32>,
	events: Vec<Event>,
	errors: Vec<SyntaxError>,
	text_length: TextSize,
}

impl Parser {
	pub(crate) fn new(tokens: &[Token]) -> Self {
		let mut offset = TextSize::from(0);
		let mut significant_tokens = Vec::new();
		for token in tokens {
			let range = TextRange::at(offset, token.len);
			offset += token.len;
			if !token.kind.is_trivia() {
				significant_tokens.push(SignificantToken {
					kind: token.kind,
					range,
				});
			}
		}

		Self {
			significant_tokens,
			position: 0,
			fuel: Cell::new(LOOKAHEAD_FUEL),
			events: Vec::new(),
			errors: Vec::new(),
			text_length: offset,
		}
	}

	pub(crate) fn open(&mut self) -> MarkOpened {
		let mark = MarkOpened {
			index: self.events.len(),
		};
		self.events.push(Event::Open {
			kind: SyntaxKind::Error,
		});

		mark
	}

	/// Opens a node that starts where an already closed node starts, so the closed node becomes its first child.
	pub(crate) fn open_before(&mut self, closed: &MarkClosed) -> MarkOpened {
		let mark = MarkOpened { index: closed.index };
		self.events.insert(
			closed.index,
			Event::Open {
				kind: SyntaxKind::Error,
			},
		);

		mark
	}

	pub(crate) fn close(&mut self, MarkOpened { index }: MarkOpened, kind: SyntaxKind) -> MarkClosed {
		self.events[index] = Event::Open { kind };
		self.events.push(Event::Close);

		MarkClosed { index }
	}

	pub(crate) fn advance(&mut self) {
		assert!(!self.at_end(), "the parser advanced past the end of the input");
		self.fuel.set(LOOKAHEAD_FUEL);
		self.events.push(Event::Advance);
		self.position += 1;
	}

	pub(crate) fn at_end(&self) -> bool {
		self.position == self.significant_tokens.len()
	}

	/// The kind of the significant token `lookahead` tokens ahead, or [`SyntaxKind::Eof`].
	pub(crate) fn nth(&self, lookahead: usize) -> SyntaxKind {
		let remaining_fuel = self.fuel.get();
		assert!(remaining_fuel > 0, "the parser is stuck");
		self.fuel.set(remaining_fuel - 1);

		self.significant_tokens
			.get(self.position + lookahead)
			.map_or(SyntaxKind::Eof, |token| token.kind)
	}

	pub(crate) fn current(&self) -> SyntaxKind {
		self.nth(0)
	}

	pub(crate) fn at(&self, kind: SyntaxKind) -> bool {
		self.current() == kind
	}

	pub(crate) fn at_any(&self, kinds: &[SyntaxKind]) -> bool {
		kinds.contains(&self.current())
	}

	pub(crate) fn eat(&mut self, kind: SyntaxKind) -> bool {
		if self.at(kind) {
			self.advance();
			return true;
		}

		false
	}

	pub(crate) fn expect(&mut self, kind: SyntaxKind) {
		if self.eat(kind) {
			return;
		}

		let is_at_error_token = self
			.significant_tokens
			.get(self.position)
			.is_some_and(|token| token.kind == SyntaxKind::ErrorToken);
		if is_at_error_token {
			return;
		}

		let range = self
			.position
			.checked_sub(1)
			.and_then(|previous| self.significant_tokens.get(previous))
			.map_or_else(|| self.current_range(), |token| TextRange::empty(token.range.end()));
		self.errors
			.push(SyntaxError::new(format!("expected {}", kind.description()), range));
	}

	/// Reports an error at the current token without consuming it. The lexer has already reported error tokens.
	pub(crate) fn error(&mut self, message: impl Into<String>) {
		let is_at_error_token = self
			.significant_tokens
			.get(self.position)
			.is_some_and(|token| token.kind == SyntaxKind::ErrorToken);
		if is_at_error_token {
			return;
		}

		let range = self.current_range();
		self.errors.push(SyntaxError::new(message, range));
	}

	/// Reports an error and wraps the current token in an error node, so parsing can move on.
	pub(crate) fn advance_with_error(&mut self, message: impl Into<String>) {
		let mark = self.open();
		self.error(message);
		self.advance();
		self.close(mark, SyntaxKind::Error);
	}

	/// Reports one error and skips tokens until one in `recovery` or the end of a statement, so a run of unexpected
	/// tokens produces a single error. Always consumes at least one token. Braced groups are skipped whole, and a `}`
	/// that closes an enclosing block is left for it.
	pub(crate) fn skip_with_error(&mut self, message: impl Into<String>, recovery: &[SyntaxKind]) {
		let mark = self.open();
		self.error(message);
		let mut brace_depth = 0_usize;
		let mut has_skipped = false;

		loop {
			match self.current() {
				SyntaxKind::LBrace => brace_depth += 1,
				SyntaxKind::RBrace if brace_depth == 0 && has_skipped => break,
				SyntaxKind::RBrace if brace_depth > 0 => brace_depth -= 1,
				_ => {}
			}
			has_skipped = true;

			let kind = self.current();
			self.advance();
			let is_statement_end = brace_depth == 0
				&& (kind == SyntaxKind::Semicolon || (kind == SyntaxKind::RBrace && !self.at(SyntaxKind::Semicolon)));
			if is_statement_end || self.at_end() || (brace_depth == 0 && self.at_any(recovery)) {
				break;
			}
		}

		self.close(mark, SyntaxKind::Error);
	}

	fn current_range(&self) -> TextRange {
		if let Some(token) = self.significant_tokens.get(self.position) {
			return token.range;
		}

		let end = self
			.significant_tokens
			.last()
			.map_or(self.text_length, |token| token.range.end());

		TextRange::empty(end)
	}

	pub(crate) fn finish(self, text: &str, tokens: &[Token]) -> (GreenNode, Vec<SyntaxError>) {
		let mut builder = GreenNodeBuilder::new();
		let mut tree_builder = TreeBuilder {
			text,
			tokens,
			token_index: 0,
			offset: 0,
			builder: &mut builder,
		};
		let mut depth = 0_usize;

		for event in self.events {
			match event {
				Event::Open { kind } => {
					if depth > 0 {
						tree_builder.flush_trivia();
					}
					tree_builder.builder.start_node(kind.into());
					depth += 1;
				}
				Event::Close => {
					depth -= 1;
					if depth == 0 {
						tree_builder.flush_trivia();
					}
					tree_builder.builder.finish_node();
				}
				Event::Advance => {
					tree_builder.flush_trivia();
					tree_builder.token();
				}
			}
		}

		assert_eq!(
			tree_builder.token_index,
			tokens.len(),
			"every token belongs to the tree"
		);

		(builder.finish(), self.errors)
	}
}

struct TreeBuilder<'a, 'b> {
	text: &'a str,
	tokens: &'a [Token],
	token_index: usize,
	offset: usize,
	builder: &'b mut GreenNodeBuilder<'static>,
}

impl TreeBuilder<'_, '_> {
	fn flush_trivia(&mut self) {
		while self
			.tokens
			.get(self.token_index)
			.is_some_and(|token| token.kind.is_trivia())
		{
			self.token();
		}
	}

	fn token(&mut self) {
		let token = self.tokens[self.token_index];
		let end = self.offset + usize::from(token.len);
		self.builder.token(token.kind.into(), &self.text[self.offset..end]);
		self.offset = end;
		self.token_index += 1;
	}
}
