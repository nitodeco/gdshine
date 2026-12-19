use gdshine_syntax::{SyntaxKind, SyntaxNode};

use crate::fix::remove_statements;
use crate::syntax::{is_same_expression, operands, operator};
use crate::{Diagnostic, Rule};

/// Assigning a variable to itself does nothing, and usually means another variable was meant.
///
/// Built-ins such as `VERTEX` are allowed: Godot compiles a shader differently when it writes to them.
pub(crate) fn check(binary: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let is_assignment = operator(binary).is_some_and(|operator| operator.kind() == SyntaxKind::Eq);
	let Some((target, value)) = operands(binary).filter(|_| is_assignment) else {
		return;
	};

	if has_no_side_effects(&value) && !is_built_in(&target) && is_same_expression(&target, &value) {
		let diagnostic = Diagnostic::new(
			Rule::SelfAssignment,
			format!("`{}` is assigned to itself", target.text()),
			binary.text_range(),
		);
		let maybe_statement = binary
			.parent()
			.filter(|statement| statement.kind() == SyntaxKind::ExprStmt);
		diagnostics.push(match maybe_statement {
			Some(statement) => diagnostic.with_fix(remove_statements(&statement, &statement)),
			None => diagnostic,
		});
	}
}

/// Whether an assignment target is, or is part of, a built-in. Built-ins are written in upper case.
fn is_built_in(target: &SyntaxNode) -> bool {
	target
		.descendants_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.find(|token| token.kind() == SyntaxKind::Ident)
		.is_some_and(|name| !name.text().bytes().any(|byte| byte.is_ascii_lowercase()))
}

fn has_no_side_effects(expression: &SyntaxNode) -> bool {
	expression.descendants().all(|node| {
		matches!(
			node.kind(),
			SyntaxKind::NameRef
				| SyntaxKind::FieldExpr
				| SyntaxKind::IndexExpr
				| SyntaxKind::Literal
				| SyntaxKind::ParenExpr
		)
	})
}
