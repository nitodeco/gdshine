//! Lexer and lossless syntax tree for Godot's shading language.

mod error;
#[allow(clippy::enum_glob_use)]
mod grammar;
mod lexer;
mod parser;
mod syntax_kind;
mod tree;

use std::fmt::Write;

pub use error::SyntaxError;
pub use lexer::{Token, Tokenized, tokenize};
pub use syntax_kind::SyntaxKind;
pub use text_size::{TextRange, TextSize};
pub use tree::{SyntaxElement, SyntaxNode, SyntaxToken, Tree, WalkEvent};

/// The result of parsing a shader: a syntax tree that holds every character of the input, and the errors found.
#[derive(Debug, Clone)]
pub struct Parse {
	tree: Tree,
	errors: Vec<SyntaxError>,
}

impl Parse {
	/// The root node of the syntax tree.
	#[must_use]
	pub fn syntax(&self) -> SyntaxNode<'_> {
		self.tree.root()
	}

	#[must_use]
	pub fn tree(&self) -> &Tree {
		&self.tree
	}

	#[must_use]
	pub fn errors(&self) -> &[SyntaxError] {
		&self.errors
	}

	/// The tree and the errors as text, for tests and debugging.
	#[must_use]
	pub fn debug_dump(&self) -> String {
		self.errors
			.iter()
			.fold(format!("{:#?}", self.syntax()), |mut dump, error| {
				let _ = writeln!(dump, "error {:?}: {}", error.range, error.message);
				dump
			})
	}
}

/// Parses a shader. Never fails: problems are reported in [`Parse::errors`] and the tree still covers all the text.
#[must_use]
pub fn parse(text: &str) -> Parse {
	parse_tokens(text, tokenize(text))
}

/// Parses a shader that is already split into tokens, as [`tokenize`] does.
#[must_use]
pub fn parse_tokens(text: &str, tokenized: Tokenized) -> Parse {
	parse_token_slice(text, &tokenized.tokens, tokenized.errors)
}

/// Parses a shader from an already-tokenized slice, keeping the tokens available to the caller.
#[must_use]
pub fn parse_token_slice(text: &str, tokens: &[Token], mut errors: Vec<SyntaxError>) -> Parse {
	let mut parser = parser::Parser::new(tokens);
	grammar::root(&mut parser);
	let (tree, parser_errors) = parser.finish(text, tokens);

	if !parser_errors.is_empty() {
		errors.extend(parser_errors);
		errors.sort_by_key(|error| error.range.start());
	}

	Parse { tree, errors }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
