//! Lexer and lossless syntax tree for Godot's shading language.

mod error;
#[allow(clippy::enum_glob_use)]
mod grammar;
mod lexer;
mod parser;
mod syntax_kind;

use std::fmt::Write;

use rowan::GreenNode;

pub use error::SyntaxError;
pub use lexer::{Token, Tokenized, tokenize};
pub use rowan::{TextRange, TextSize};
pub use syntax_kind::{GodotShaderLanguage, SyntaxKind};

pub type SyntaxNode = rowan::SyntaxNode<GodotShaderLanguage>;
pub type SyntaxToken = rowan::SyntaxToken<GodotShaderLanguage>;
pub type SyntaxElement = rowan::SyntaxElement<GodotShaderLanguage>;

/// The result of parsing a shader: a syntax tree that holds every character of the input, and the errors found.
#[derive(Debug, Clone)]
pub struct Parse {
	green: GreenNode,
	errors: Vec<SyntaxError>,
}

impl Parse {
	#[must_use]
	pub fn syntax(&self) -> SyntaxNode {
		SyntaxNode::new_root(self.green.clone())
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
	let Tokenized {
		tokens,
		errors: lexer_errors,
	} = tokenize(text);
	let mut parser = parser::Parser::new(&tokens);
	grammar::root(&mut parser);
	let (green, parser_errors) = parser.finish(text, &tokens);

	let mut errors = lexer_errors;
	errors.extend(parser_errors);
	errors.sort_by_key(|error| error.range.start());

	Parse { green, errors }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
