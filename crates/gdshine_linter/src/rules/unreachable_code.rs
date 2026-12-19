use gdshine_syntax::{SyntaxKind, SyntaxNode};

use crate::fix::remove_statements;
use crate::{Diagnostic, Rule};

/// Statements after `return`, `discard`, `break` or `continue` in the same block never run.
///
/// A preprocessor directive between the two statements means they may not both be compiled, so that case is allowed.
pub(crate) fn check(block: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let mut is_after_jump = false;
	let mut unreachable: Vec<SyntaxNode> = Vec::new();

	for element in block.children_with_tokens() {
		match element {
			rowan::NodeOrToken::Token(token) if token.kind() == SyntaxKind::PreprocessorDirective => {
				if !unreachable.is_empty() {
					break;
				}
				is_after_jump = false;
			}
			rowan::NodeOrToken::Token(_) => {}
			rowan::NodeOrToken::Node(statement) if is_after_jump => unreachable.push(statement),
			rowan::NodeOrToken::Node(statement) => {
				is_after_jump = matches!(
					statement.kind(),
					SyntaxKind::ReturnStmt | SyntaxKind::DiscardStmt | SyntaxKind::BreakStmt | SyntaxKind::ContinueStmt
				);
			}
		}
	}

	if let (Some(first), Some(last)) = (unreachable.first(), unreachable.last()) {
		diagnostics.push(
			Diagnostic::new(Rule::UnreachableCode, "unreachable code", first.text_range())
				.with_fix(remove_statements(first, last)),
		);
	}
}
