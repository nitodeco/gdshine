use crate::SyntaxKind::{self, *};
use crate::parser::{MarkClosed, Parser};

const EXPRESSION_FIRST: &[SyntaxKind] = &[
	IntNumber,
	FloatNumber,
	TrueKw,
	FalseKw,
	String,
	Ident,
	LParen,
	Minus,
	Plus,
	Bang,
	Tilde,
	PlusPlus,
	MinusMinus,
];

const PREFIX_BINDING_POWER: u8 = 25;
const TERNARY_LEFT_BINDING_POWER: u8 = 4;
const TERNARY_ELSE_BINDING_POWER: u8 = 3;

pub(crate) fn at_expression_start(parser: &Parser) -> bool {
	parser.at_any(EXPRESSION_FIRST)
}

/// Parses a full expression, assignments included. Reports an error if there is none.
pub(crate) fn expression(parser: &mut Parser) {
	if expression_with_binding_power(parser, 0).is_none() {
		parser.error("expected an expression");
	}
}

fn infix_binding_power(kind: SyntaxKind) -> Option<(u8, u8)> {
	let binding_power = match kind {
		Eq | PlusEq | MinusEq | StarEq | SlashEq | PercentEq | ShlEq | ShrEq | AmpEq | PipeEq | CaretEq => (2, 1),
		PipePipe => (5, 6),
		AmpAmp => (7, 8),
		Pipe => (9, 10),
		Caret => (11, 12),
		Amp => (13, 14),
		EqEq | BangEq => (15, 16),
		Lt | Gt | LtEq | GtEq => (17, 18),
		Shl | Shr => (19, 20),
		Plus | Minus => (21, 22),
		Star | Slash | Percent => (23, 24),
		_ => return None,
	};

	Some(binding_power)
}

fn expression_with_binding_power(parser: &mut Parser, minimum_binding_power: u8) -> Option<MarkClosed> {
	if !parser.enter() {
		return None;
	}
	let Some(mut left) = prefix_or_primary(parser) else {
		parser.leave(1);
		return None;
	};

	// Every operator wraps what is to its left, which nests the tree one level deeper.
	let mut levels = 1;
	loop {
		let operator = parser.current();
		match operator {
			LParen => {
				let call = parser.open_before(&left);
				argument_list(parser);
				left = parser.close(call, CallExpr);
			}
			LBracket => {
				let index = parser.open_before(&left);
				parser.advance();
				if !parser.at(RBracket) {
					expression(parser);
				}
				parser.expect(RBracket);
				left = parser.close(index, IndexExpr);
			}
			Dot => {
				let field = parser.open_before(&left);
				parser.advance();
				parser.expect(Ident);
				left = parser.close(field, FieldExpr);
			}
			PlusPlus | MinusMinus => {
				let postfix = parser.open_before(&left);
				parser.advance();
				left = parser.close(postfix, PostfixExpr);
			}
			Question => {
				if TERNARY_LEFT_BINDING_POWER < minimum_binding_power {
					break;
				}

				let ternary = parser.open_before(&left);
				parser.advance();
				expression(parser);
				parser.expect(Colon);
				if expression_with_binding_power(parser, TERNARY_ELSE_BINDING_POWER).is_none() {
					parser.error("expected an expression");
				}
				left = parser.close(ternary, TernaryExpr);
			}
			_ => {
				let Some((left_binding_power, right_binding_power)) = infix_binding_power(operator) else {
					break;
				};
				if left_binding_power < minimum_binding_power {
					break;
				}

				let binary = parser.open_before(&left);
				parser.advance();
				if expression_with_binding_power(parser, right_binding_power).is_none() {
					parser.error("expected an expression");
				}
				left = parser.close(binary, BinaryExpr);
			}
		}

		if !parser.enter() {
			break;
		}
		levels += 1;
	}
	parser.leave(levels);

	Some(left)
}

fn prefix_or_primary(parser: &mut Parser) -> Option<MarkClosed> {
	let kind = match parser.current() {
		IntNumber | FloatNumber | TrueKw | FalseKw | String => Literal,
		Ident => NameRef,
		LParen => {
			let parenthesized = parser.open();
			parser.advance();
			expression(parser);
			parser.expect(RParen);
			return Some(parser.close(parenthesized, ParenExpr));
		}
		Minus | Plus | Bang | Tilde | PlusPlus | MinusMinus => {
			let prefix = parser.open();
			parser.advance();
			if expression_with_binding_power(parser, PREFIX_BINDING_POWER).is_none() {
				parser.error("expected an expression");
			}
			return Some(parser.close(prefix, PrefixExpr));
		}
		_ => return None,
	};

	let primary = parser.open();
	parser.advance();

	Some(parser.close(primary, kind))
}

pub(crate) fn argument_list(parser: &mut Parser) {
	let arguments = parser.open();
	parser.expect(LParen);
	while !parser.at(RParen) && !parser.at_end() {
		if at_expression_start(parser) {
			expression(parser);
			if !parser.at(RParen) {
				parser.expect(Comma);
			}
		} else if parser.at_any(&[Semicolon, LBrace, RBrace]) {
			break;
		} else {
			parser.advance_with_error("expected an expression");
		}
	}
	parser.expect(RParen);
	parser.close(arguments, ArgList);
}
