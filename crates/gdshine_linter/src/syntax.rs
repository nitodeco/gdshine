//! Helpers for reading expressions out of the syntax tree.

use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken};

/// The operator token of a binary, prefix or postfix expression: its first significant direct child token.
pub(crate) fn operator(expression: &SyntaxNode) -> Option<SyntaxToken> {
	expression
		.children_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.find(|token| !token.kind().is_trivia())
}

/// The left and right operands of a binary expression.
pub(crate) fn operands(binary: &SyntaxNode) -> Option<(SyntaxNode, SyntaxNode)> {
	let mut children = binary.children();
	Some((children.next()?, children.next()?))
}

/// The name of the function a call expression calls, if it calls one by name.
pub(crate) fn callee_name(call: &SyntaxNode) -> Option<SyntaxToken> {
	call.first_child()
		.filter(|child| child.kind() == SyntaxKind::NameRef)?
		.first_token()
}

/// The argument expressions of a call expression.
pub(crate) fn arguments(call: &SyntaxNode) -> Vec<SyntaxNode> {
	call.children()
		.find(|child| child.kind() == SyntaxKind::ArgList)
		.map_or_default(|argument_list| argument_list.children().collect())
}

/// Whether two expressions are written with the same significant tokens.
pub(crate) fn is_same_expression(first: &SyntaxNode, second: &SyntaxNode) -> bool {
	let significant_tokens = |node: &SyntaxNode| {
		node.descendants_with_tokens()
			.filter_map(rowan::NodeOrToken::into_token)
			.filter(|token| !token.kind().is_trivia())
	};

	let mut first_tokens = significant_tokens(first);
	let mut second_tokens = significant_tokens(second);

	loop {
		match (first_tokens.next(), second_tokens.next()) {
			(None, None) => return true,
			(Some(first_token), Some(second_token))
				if first_token.kind() == second_token.kind() && first_token.text() == second_token.text() => {}
			_ => return false,
		}
	}
}

/// The value of a numeric constant expression such as `2.0`, `-1` or `(0.5)`.
pub(crate) fn constant_number(expression: &SyntaxNode) -> Option<f64> {
	match expression.kind() {
		SyntaxKind::Literal => {
			let token = expression.first_token()?;
			match token.kind() {
				SyntaxKind::IntNumber => parse_int(token.text()),
				SyntaxKind::FloatNumber => token.text().trim_end_matches(['f', 'F']).parse().ok(),
				_ => None,
			}
		}
		SyntaxKind::ParenExpr => constant_number(&single_child(expression)?),
		SyntaxKind::PrefixExpr => {
			let value = constant_number(&single_child(expression)?)?;
			match operator(expression)?.kind() {
				SyntaxKind::Minus => Some(-value),
				SyntaxKind::Plus => Some(value),
				_ => None,
			}
		}
		_ => None,
	}
}

fn single_child(node: &SyntaxNode) -> Option<SyntaxNode> {
	let mut children = node.children();
	let child = children.next()?;
	children.next().is_none().then_some(child)
}

fn parse_int(text: &str) -> Option<f64> {
	let digits = text.trim_end_matches(['u', 'U']);
	let value = match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
		Some(hex_digits) => u64::from_str_radix(hex_digits, 16).ok()?,
		None => digits.parse::<u64>().ok()?,
	};

	#[allow(clippy::cast_precision_loss)]
	Some(value as f64)
}
