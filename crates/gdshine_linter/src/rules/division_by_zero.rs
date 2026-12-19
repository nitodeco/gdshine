use gdshine_syntax::{SyntaxKind, SyntaxNode};

use crate::syntax::{constant_number, operands, operator};
use crate::{Diagnostic, Rule};

/// Dividing by a constant zero gives infinity or NaN for floats, and an undefined result for integers.
pub(crate) fn check(binary: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let Some(operator) = operator(binary) else {
		return;
	};
	let is_division = matches!(
		operator.kind(),
		SyntaxKind::Slash | SyntaxKind::SlashEq | SyntaxKind::Percent | SyntaxKind::PercentEq
	);
	let Some((_, divisor)) = operands(binary).filter(|_| is_division) else {
		return;
	};

	if constant_number(&divisor) == Some(0.0) {
		diagnostics.push(Diagnostic::new(
			Rule::DivisionByZero,
			"division by zero",
			divisor.text_range(),
		));
	}
}
