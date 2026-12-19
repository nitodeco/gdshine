use gdshine_syntax::{SyntaxKind, SyntaxNode};

use crate::{Diagnostic, Rule};

/// Statements after `return`, `discard`, `break` or `continue` in the same block never run.
///
/// A preprocessor directive between the two statements means they may not both be compiled, so that case is allowed.
pub(crate) fn check(block: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let mut is_after_jump = false;

	for element in block.children_with_tokens() {
		match element {
			rowan::NodeOrToken::Token(token) if token.kind() == SyntaxKind::PreprocessorDirective => {
				is_after_jump = false;
			}
			rowan::NodeOrToken::Token(_) => {}
			rowan::NodeOrToken::Node(statement) => {
				if is_after_jump {
					diagnostics.push(Diagnostic::new(
						Rule::UnreachableCode,
						"unreachable code",
						statement.text_range(),
					));
					return;
				}

				is_after_jump = matches!(
					statement.kind(),
					SyntaxKind::ReturnStmt | SyntaxKind::DiscardStmt | SyntaxKind::BreakStmt | SyntaxKind::ContinueStmt
				);
			}
		}
	}
}
