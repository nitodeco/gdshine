//! Formats Godot shaders following Godot's shaders style guide.

mod printer;

use gdshine_syntax::{SyntaxError, SyntaxKind, SyntaxNode, parse};

/// Why a shader could not be formatted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
	/// The shader has syntax errors, so its structure is not reliable enough to reformat.
	Syntax(Vec<SyntaxError>),
	/// Formatting would have changed the meaning of the shader. This is a bug in gdshine.
	ChangedMeaning,
}

/// Formats a shader. Returns the formatted text, which equals the input when it is already formatted.
///
/// # Errors
///
/// Fails when the shader has syntax errors, or when the formatted text would not match the input token for token.
pub fn format(text: &str) -> Result<String, FormatError> {
	let parsed = parse(text);
	if !parsed.errors().is_empty() {
		return Err(FormatError::Syntax(parsed.errors().to_vec()));
	}

	let formatted = printer::print(&parsed.syntax());

	let reparsed = parse(&formatted);
	let has_same_meaning = reparsed.errors().is_empty() && has_same_tokens(&parsed.syntax(), &reparsed.syntax());
	if !has_same_meaning {
		return Err(FormatError::ChangedMeaning);
	}

	Ok(formatted)
}

/// Whether two trees have the same significant tokens, comparing the original as the printer writes it.
fn has_same_tokens(original: &SyntaxNode, formatted: &SyntaxNode) -> bool {
	let mut original_tokens = significant_tokens(original);
	let mut formatted_tokens = significant_tokens(formatted);

	loop {
		match (original_tokens.next(), formatted_tokens.next()) {
			(None, None) => return true,
			(Some(original_token), Some(formatted_token)) => {
				let is_same = original_token.kind() == formatted_token.kind()
					&& printer::token_text(original_token.kind(), original_token.text()) == formatted_token.text();
				if !is_same {
					return false;
				}
			}
			_ => return false,
		}
	}
}

fn significant_tokens(root: &SyntaxNode) -> impl Iterator<Item = gdshine_syntax::SyntaxToken> {
	root.descendants_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.filter(|token| !token.kind().is_trivia())
}

pub(crate) fn is_statement(kind: SyntaxKind) -> bool {
	matches!(
		kind,
		SyntaxKind::Block
			| SyntaxKind::VarDecl
			| SyntaxKind::ExprStmt
			| SyntaxKind::IfStmt
			| SyntaxKind::ForStmt
			| SyntaxKind::WhileStmt
			| SyntaxKind::DoWhileStmt
			| SyntaxKind::SwitchStmt
			| SyntaxKind::BreakStmt
			| SyntaxKind::ContinueStmt
			| SyntaxKind::ReturnStmt
			| SyntaxKind::DiscardStmt
			| SyntaxKind::EmptyStmt
	)
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
