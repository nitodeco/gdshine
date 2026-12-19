//! The parser core: a cursor over the non-trivia tokens that records events, and the step that turns the events into
//! a lossless syntax tree. The grammar itself lives in [`crate::grammar`].

use std::cell::Cell;

use text_size::{TextRange, TextSize};

use crate::lexer::Token;
use crate::tree::{Element, Tree};
use crate::{SyntaxError, SyntaxKind};

/// How many times the parser may look at the same token before it is considered stuck.
const LOOKAHEAD_FUEL: u32 = 256;
/// How many more times it may look at the same token for each rule it is inside of, since every one of them looks at
/// the token after its last one.
const LOOKAHEAD_FUEL_PER_LEVEL: u32 = 32;
/// How deeply expressions and statements may nest. Everything that reads the tree recurses into it, so deeper input
/// is an error rather than a stack overflow.
const MAX_DEPTH: u32 = 256;

enum Event {
	Open {
		kind: SyntaxKind,
		/// How many events ahead the node that wraps this one opens, for nodes opened after their first child.
		maybe_wrapper_distance: Option<usize>,
	},
	/// An `Open` that was moved to where the node it wraps opens.
	Moved,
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
	depth: u32,
	has_given_up: bool,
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
			depth: 0,
			has_given_up: false,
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
			maybe_wrapper_distance: None,
		});

		mark
	}

	/// Opens a node that starts where an already closed node starts, so the closed node becomes its first child.
	pub(crate) fn open_before(&mut self, closed: &MarkClosed) -> MarkOpened {
		let mark = self.open();
		if let Event::Open {
			maybe_wrapper_distance, ..
		} = &mut self.events[closed.index]
		{
			*maybe_wrapper_distance = Some(mark.index - closed.index);
		}

		mark
	}

	pub(crate) fn close(&mut self, MarkOpened { index }: MarkOpened, kind: SyntaxKind) -> MarkClosed {
		if let Event::Open { kind: opened_kind, .. } = &mut self.events[index] {
			*opened_kind = kind;
		}
		self.events.push(Event::Close);

		MarkClosed { index }
	}

	pub(crate) fn advance(&mut self) {
		assert!(!self.at_end(), "the parser advanced past the end of the input");
		self.fuel.set(LOOKAHEAD_FUEL + LOOKAHEAD_FUEL_PER_LEVEL * self.depth);
		self.events.push(Event::Advance);
		self.position += 1;
	}

	/// Enters a rule that can contain itself. Returns `false` if that would nest too deeply, after reporting it and
	/// skipping the rest of the input; the rule must then return without calling [`Parser::leave`].
	pub(crate) fn enter(&mut self) -> bool {
		if self.depth < MAX_DEPTH {
			self.depth += 1;
			return true;
		}

		if !self.has_given_up {
			let range = self.current_range();
			self.errors
				.push(SyntaxError::new("this is nested too deeply to check", range));
			let rest = self.open();
			while !self.at_end() {
				self.advance();
			}
			self.close(rest, SyntaxKind::Error);
			self.has_given_up = true;
		}

		false
	}

	/// Leaves as many rules as were entered.
	pub(crate) fn leave(&mut self, levels: u32) {
		self.depth -= levels;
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
		if is_at_error_token || self.has_given_up {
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
		if is_at_error_token || self.has_given_up {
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

	pub(crate) fn finish(mut self, text: &str, tokens: &[Token]) -> (Tree, Vec<SyntaxError>) {
		let mut builder = TreeBuilder {
			tokens,
			token_index: 0,
			offset: 0,
			elements: Vec::with_capacity(tokens.len() + self.events.len() / 2),
			open: Vec::new(),
		};
		let mut wrapper_kinds = Vec::new();

		for index in 0..self.events.len() {
			match std::mem::replace(&mut self.events[index], Event::Moved) {
				Event::Open {
					kind,
					maybe_wrapper_distance,
				} => {
					if !builder.open.is_empty() {
						builder.flush_trivia();
					}

					// The nodes that wrap this one open here too, outermost first.
					wrapper_kinds.clear();
					let mut wrapper_index = index;
					let mut maybe_distance = maybe_wrapper_distance;
					while let Some(distance) = maybe_distance {
						wrapper_index += distance;
						maybe_distance = match std::mem::replace(&mut self.events[wrapper_index], Event::Moved) {
							Event::Open {
								kind,
								maybe_wrapper_distance,
							} => {
								wrapper_kinds.push(kind);
								maybe_wrapper_distance
							}
							_ => None,
						};
					}
					for wrapper_kind in wrapper_kinds.drain(..).rev() {
						builder.start_node(wrapper_kind);
					}
					builder.start_node(kind);
				}
				Event::Moved => {}
				Event::Close => {
					if builder.open.len() == 1 {
						builder.flush_trivia();
					}
					builder.finish_node();
				}
				Event::Advance => {
					builder.flush_trivia();
					builder.token();
				}
			}
		}

		assert_eq!(builder.token_index, tokens.len(), "every token belongs to the tree");
		assert!(builder.open.is_empty(), "every node is closed");

		let tree = Tree {
			text: text.into(),
			elements: builder.elements,
		};

		(tree, self.errors)
	}
}

struct TreeBuilder<'a> {
	tokens: &'a [Token],
	token_index: usize,
	offset: u32,
	elements: Vec<Element>,
	/// The indices of the nodes being built, outermost first.
	open: Vec<u32>,
}

impl TreeBuilder<'_> {
	fn next_index(&self) -> u32 {
		u32::try_from(self.elements.len()).expect("shader files are smaller than 4 GiB")
	}

	fn start_node(&mut self, kind: SyntaxKind) {
		let index = self.next_index();
		self.elements.push(Element {
			kind,
			parent: self.open.last().copied().unwrap_or(index),
			start: self.offset,
			end: self.offset,
			subtree_end: index + 1,
		});
		self.open.push(index);
	}

	fn finish_node(&mut self) {
		let subtree_end = self.next_index();
		let index = self.open.pop().expect("a node is open");
		let element = &mut self.elements[index as usize];
		element.end = self.offset;
		element.subtree_end = subtree_end;
	}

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
		let index = self.next_index();
		let end = self.offset + u32::from(token.len);
		self.elements.push(Element {
			kind: token.kind,
			parent: self.open.last().copied().unwrap_or(index),
			start: self.offset,
			end,
			subtree_end: index + 1,
		});
		self.offset = end;
		self.token_index += 1;
	}
}
