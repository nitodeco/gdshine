use gdshine_syntax::SyntaxNode;

use crate::syntax::{arguments, callee_name, is_same_expression};
use crate::{Diagnostic, Rule};

/// `smoothstep` divides by the distance between its edges, so equal edges give NaN.
pub(crate) fn check(call: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	if callee_name(call).is_none_or(|name| name.text() != "smoothstep") {
		return;
	}

	if let [first_edge, second_edge, _] = arguments(call).as_slice()
		&& is_same_expression(first_edge, second_edge)
	{
		diagnostics.push(Diagnostic::new(
			Rule::SmoothstepEqualEdges,
			"`smoothstep` with equal edges is undefined",
			call.text_range(),
		));
	}
}
