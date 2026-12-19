//! Lexer and lossless syntax tree for Godot's shading language.

mod error;
mod lexer;
mod syntax_kind;

pub use error::SyntaxError;
pub use lexer::{Token, Tokenized, tokenize};
pub use syntax_kind::{GodotShaderLanguage, SyntaxKind};
