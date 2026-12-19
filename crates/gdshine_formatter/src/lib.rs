//! Formats Godot shaders following Godot's shaders style guide.

mod printer;

use gdshine_syntax::{SyntaxError, SyntaxKind, Tokenized, Tree, parse, tokenize};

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

	let formatted = printer::print(parsed.tree());

	if formatted != text && !has_same_tokens(parsed.tree(), &formatted) {
		return Err(FormatError::ChangedMeaning);
	}

	Ok(formatted)
}

/// Whether the formatted text has the same significant tokens as the original, as the printer writes them.
/// The parser only looks at significant tokens, so equal tokens mean an equal parse.
fn has_same_tokens(original: &Tree, formatted: &str) -> bool {
	let mut original_tokens = original
		.root()
		.tokens()
		.filter(|token| !token.kind().is_trivia())
		.map(|token| (token.kind(), token.text()));
	let mut formatted_tokens = significant_tokens(formatted);

	loop {
		match (original_tokens.next(), formatted_tokens.next()) {
			(None, None) => return true,
			(Some((original_kind, original_text)), Some((formatted_kind, formatted_text))) => {
				let is_same = original_kind == formatted_kind
					&& printer::token_text(original_kind, original_text) == formatted_text;
				if !is_same {
					return false;
				}
			}
			_ => return false,
		}
	}
}

fn significant_tokens(text: &str) -> impl Iterator<Item = (SyntaxKind, &str)> {
	let Tokenized { tokens, errors } = tokenize(text);
	let is_valid = errors.is_empty();

	tokens
		.into_iter()
		.scan(0_usize, move |offset, token| {
			let start = *offset;
			*offset += usize::from(token.len);
			Some((token.kind, &text[start..*offset]))
		})
		.filter(|(kind, _)| !kind.is_trivia())
		.chain((!is_valid).then_some((SyntaxKind::ErrorToken, "")))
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
