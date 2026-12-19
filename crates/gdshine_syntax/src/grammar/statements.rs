use super::expressions::at_expression_start;
use super::{at_declaration_start, expression, variable_declaration};
use crate::SyntaxKind::{self, *};
use crate::parser::Parser;

const STATEMENT_RECOVERY: &[SyntaxKind] = &[
	IfKw, ForKw, WhileKw, DoKw, SwitchKw, ReturnKw, BreakKw, ContinueKw, DiscardKw, ConstKw, LowpKw, MediumpKw,
	HighpKw, Ident,
];

pub(crate) fn block(parser: &mut Parser) {
	let block = parser.open();
	if !parser.eat(LBrace) {
		parser.error("expected `{`");
		parser.close(block, Block);
		return;
	}

	while !parser.at(RBrace) && !parser.at_end() {
		statement(parser);
	}
	parser.expect(RBrace);
	parser.close(block, Block);
}

fn statement(parser: &mut Parser) {
	if !parser.enter() {
		return;
	}

	match parser.current() {
		LBrace => block(parser),
		IfKw => if_statement(parser),
		ForKw => for_statement(parser),
		WhileKw => while_statement(parser),
		DoKw => do_while_statement(parser),
		SwitchKw => switch_statement(parser),
		BreakKw => keyword_statement(parser, BreakStmt),
		ContinueKw => keyword_statement(parser, ContinueStmt),
		DiscardKw => keyword_statement(parser, DiscardStmt),
		ReturnKw => return_statement(parser),
		Semicolon => keyword_statement(parser, EmptyStmt),
		ConstKw | LowpKw | MediumpKw | HighpKw => variable_declaration(parser),
		Ident if at_declaration_start(parser) => variable_declaration(parser),
		_ if at_expression_start(parser) => expression_statement(parser),
		_ => parser.skip_with_error("expected a statement", STATEMENT_RECOVERY),
	}
	parser.leave(1);
}

fn keyword_statement(parser: &mut Parser, kind: SyntaxKind) {
	let statement = parser.open();
	let is_empty_statement = kind == EmptyStmt;
	parser.advance();
	if !is_empty_statement {
		parser.expect(Semicolon);
	}
	parser.close(statement, kind);
}

fn return_statement(parser: &mut Parser) {
	let statement = parser.open();
	parser.advance();
	if !parser.at(Semicolon) {
		expression(parser);
	}
	parser.expect(Semicolon);
	parser.close(statement, ReturnStmt);
}

fn expression_statement(parser: &mut Parser) {
	let statement = parser.open();
	expression(parser);
	parser.expect(Semicolon);
	parser.close(statement, ExprStmt);
}

fn condition(parser: &mut Parser) {
	parser.expect(LParen);
	expression(parser);
	parser.expect(RParen);
}

fn if_statement(parser: &mut Parser) {
	let statement = parser.open();
	parser.advance();
	condition(parser);
	body(parser);
	if parser.at(ElseKw) {
		let else_branch = parser.open();
		parser.advance();
		body(parser);
		parser.close(else_branch, ElseBranch);
	}
	parser.close(statement, IfStmt);
}

/// The statement controlled by `if`, `else`, `for`, `while` or `do`. Reports an error instead of consuming a `}`.
fn body(parser: &mut Parser) {
	if parser.at_any(&[RBrace, SyntaxKind::Eof]) {
		parser.error("expected a statement");
		return;
	}

	statement(parser);
}

fn for_statement(parser: &mut Parser) {
	let statement = parser.open();
	parser.advance();
	parser.expect(LParen);

	if parser.at_any(&[ConstKw, LowpKw, MediumpKw, HighpKw]) || (parser.at(Ident) && at_declaration_start(parser)) {
		variable_declaration(parser);
	} else if parser.at(Semicolon) {
		parser.advance();
	} else {
		expression_statement(parser);
	}

	if !parser.at(Semicolon) {
		expression_list(parser);
	}
	parser.expect(Semicolon);

	if !parser.at(RParen) {
		expression_list(parser);
	}
	parser.expect(RParen);
	body(parser);
	parser.close(statement, ForStmt);
}

/// The conditions or the updates of a `for` loop, which can be several separated by commas.
fn expression_list(parser: &mut Parser) {
	expression(parser);
	while parser.eat(Comma) {
		expression(parser);
	}
}

fn while_statement(parser: &mut Parser) {
	let statement = parser.open();
	parser.advance();
	condition(parser);
	body(parser);
	parser.close(statement, WhileStmt);
}

fn do_while_statement(parser: &mut Parser) {
	let statement = parser.open();
	parser.advance();
	body(parser);
	parser.expect(WhileKw);
	condition(parser);
	parser.expect(Semicolon);
	parser.close(statement, DoWhileStmt);
}

fn switch_statement(parser: &mut Parser) {
	let statement = parser.open();
	parser.advance();
	condition(parser);

	if parser.eat(LBrace) {
		while !parser.at(RBrace) && !parser.at_end() {
			match parser.current() {
				CaseKw => switch_clause(parser, CaseClause),
				DefaultKw => switch_clause(parser, DefaultClause),
				_ => parser.advance_with_error("expected `case` or `default`"),
			}
		}
		parser.expect(RBrace);
	} else {
		parser.error("expected `{`");
	}

	parser.close(statement, SwitchStmt);
}

fn switch_clause(parser: &mut Parser, kind: SyntaxKind) {
	let clause = parser.open();
	parser.advance();
	if kind == CaseClause {
		expression(parser);
	}
	parser.expect(Colon);
	while !parser.at_any(&[CaseKw, DefaultKw, RBrace]) && !parser.at_end() {
		statement(parser);
	}
	parser.close(clause, kind);
}
