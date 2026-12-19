use gdshine_syntax::SyntaxNode;

use crate::syntax::{arguments, callee_name, constant_number};
use crate::{Diagnostic, Rule};

/// Built-in math functions with a constant argument outside their domain return NaN or an undefined value.
pub(crate) fn check(call: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let Some(name) = callee_name(call) else {
		return;
	};
	let Some(first_argument) = arguments(call).into_iter().next() else {
		return;
	};
	let Some(value) = constant_number(&first_argument) else {
		return;
	};

	let name = name.text();
	let maybe_problem = match name {
		"sqrt" if value < 0.0 => Some("of a negative number"),
		"inversesqrt" | "log" | "log2" if value <= 0.0 => Some("of a number that isn't positive"),
		"pow" if value < 0.0 => Some("with a negative base"),
		"asin" | "acos" if value.abs() > 1.0 => Some("of a number outside -1 to 1"),
		"acosh" if value < 1.0 => Some("of a number below 1"),
		"atanh" if value.abs() >= 1.0 => Some("of a number outside -1 to 1 exclusive"),
		_ => None,
	};

	if let Some(problem) = maybe_problem {
		diagnostics.push(Diagnostic::new(
			Rule::InvalidMathArgument,
			format!("`{name}` {problem} is undefined"),
			first_argument.text_range(),
		));
	}
}
