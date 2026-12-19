//! The grammar of Godot's shading language, as a recursive-descent parser with error recovery.

mod expressions;
mod statements;

use crate::SyntaxKind::{self, *};
use crate::parser::Parser;

pub(crate) use expressions::expression;

const PRECISION_KEYWORDS: &[SyntaxKind] = &[LowpKw, MediumpKw, HighpKw];
const PARAMETER_FIRST: &[SyntaxKind] = &[ConstKw, InKw, OutKw, InoutKw, LowpKw, MediumpKw, HighpKw, Ident];

pub(crate) fn root(parser: &mut Parser) {
	let root = parser.open();
	while !parser.at_end() {
		top_level_item(parser);
	}
	parser.close(root, Root);
}

fn top_level_item(parser: &mut Parser) {
	match parser.current() {
		ShaderTypeKw => shader_type_declaration(parser),
		RenderModeKw => mode_declaration(parser, RenderModeDecl),
		StencilModeKw => mode_declaration(parser, StencilModeDecl),
		UniformKw | GlobalKw | InstanceKw => uniform_declaration(parser),
		GroupUniformsKw => group_uniforms_declaration(parser),
		VaryingKw => varying_declaration(parser),
		StructKw => struct_definition(parser),
		ConstKw | LowpKw | MediumpKw | HighpKw | Ident => variable_or_function(parser),
		_ => parser.skip_with_error("expected a declaration", TOP_LEVEL_RECOVERY),
	}
}

fn shader_type_declaration(parser: &mut Parser) {
	let declaration = parser.open();
	parser.advance();
	parser.expect(Ident);
	parser.expect(Semicolon);
	parser.close(declaration, ShaderTypeDecl);
}

fn mode_declaration(parser: &mut Parser, kind: SyntaxKind) {
	let declaration = parser.open();
	parser.advance();

	let modes = parser.open();
	mode(parser);
	while parser.eat(Comma) {
		mode(parser);
	}
	parser.close(modes, ModeList);

	parser.expect(Semicolon);
	parser.close(declaration, kind);
}

fn mode(parser: &mut Parser) {
	if parser.at_any(&[Ident, IntNumber]) {
		parser.advance();
		return;
	}

	parser.error("expected a mode");
}

fn uniform_declaration(parser: &mut Parser) {
	let declaration = parser.open();
	if !parser.eat(GlobalKw) {
		parser.eat(InstanceKw);
	}
	parser.expect(UniformKw);
	precision(parser);
	type_reference(parser);
	parser.expect(Ident);
	if parser.at(LBracket) {
		array_size(parser);
	}
	if parser.at(Colon) {
		hint_list(parser);
	}
	if parser.eat(Eq) {
		initializer(parser);
	}
	parser.expect(Semicolon);
	parser.close(declaration, UniformDecl);
}

fn hint_list(parser: &mut Parser) {
	let hints = parser.open();
	parser.advance();
	hint(parser);
	while parser.eat(Comma) {
		hint(parser);
	}
	parser.close(hints, HintList);
}

fn hint(parser: &mut Parser) {
	if !parser.at(Ident) {
		parser.error("expected a hint");
		return;
	}

	let hint = parser.open();
	parser.advance();
	if parser.at(LParen) {
		expressions::argument_list(parser);
	}
	parser.close(hint, Hint);
}

fn group_uniforms_declaration(parser: &mut Parser) {
	let declaration = parser.open();
	parser.advance();
	if parser.eat(Ident) {
		while parser.eat(Dot) {
			parser.expect(Ident);
		}
	}
	parser.expect(Semicolon);
	parser.close(declaration, GroupUniformsDecl);
}

fn varying_declaration(parser: &mut Parser) {
	let declaration = parser.open();
	parser.advance();
	if !parser.eat(FlatKw) {
		parser.eat(SmoothKw);
	}
	precision(parser);
	type_reference(parser);
	parser.expect(Ident);
	if parser.at(LBracket) {
		array_size(parser);
	}
	parser.expect(Semicolon);
	parser.close(declaration, VaryingDecl);
}

fn struct_definition(parser: &mut Parser) {
	let definition = parser.open();
	parser.advance();
	parser.expect(Ident);

	if parser.at(LBrace) {
		parser.advance();
		while !parser.at(RBrace) && !parser.at_end() {
			if parser.at_any(&[Ident, LowpKw, MediumpKw, HighpKw]) {
				struct_field(parser);
			} else if parser.at_any(TOP_LEVEL_FIRST) {
				break;
			} else {
				parser.advance_with_error("expected a struct member");
			}
		}
		parser.expect(RBrace);
	} else {
		parser.error("expected `{`");
	}

	parser.expect(Semicolon);
	parser.close(definition, StructDef);
}

const TOP_LEVEL_RECOVERY: &[SyntaxKind] = &[
	ShaderTypeKw,
	RenderModeKw,
	StencilModeKw,
	UniformKw,
	GlobalKw,
	InstanceKw,
	GroupUniformsKw,
	VaryingKw,
	StructKw,
	ConstKw,
	LowpKw,
	MediumpKw,
	HighpKw,
	Ident,
];

const TOP_LEVEL_FIRST: &[SyntaxKind] = &[
	ShaderTypeKw,
	RenderModeKw,
	StencilModeKw,
	UniformKw,
	GlobalKw,
	InstanceKw,
	GroupUniformsKw,
	VaryingKw,
	StructKw,
	ConstKw,
];

fn struct_field(parser: &mut Parser) {
	let field = parser.open();
	precision(parser);
	type_reference(parser);
	declarators(parser);
	parser.expect(Semicolon);
	parser.close(field, StructField);
}

fn variable_or_function(parser: &mut Parser) {
	let declaration = parser.open();
	let is_constant = parser.eat(ConstKw);
	precision(parser);
	type_reference(parser);

	if !is_constant && parser.at(Ident) && parser.nth(1) == LParen {
		parser.advance();
		parameter_list(parser);
		statements::block(parser);
		parser.close(declaration, FnDef);
		return;
	}

	declarators(parser);
	parser.expect(Semicolon);
	parser.close(declaration, VarDecl);
}

fn parameter_list(parser: &mut Parser) {
	let parameters = parser.open();
	parser.expect(LParen);
	while !parser.at(RParen) && !parser.at_end() {
		if parser.at_any(PARAMETER_FIRST) {
			parameter(parser);
			if !parser.at(RParen) {
				parser.expect(Comma);
			}
		} else if parser.at_any(&[LBrace, Semicolon]) {
			break;
		} else {
			parser.advance_with_error("expected a parameter");
		}
	}
	parser.expect(RParen);
	parser.close(parameters, ParamList);
}

fn parameter(parser: &mut Parser) {
	let parameter = parser.open();
	parser.eat(ConstKw);
	if !parser.eat(InKw) && !parser.eat(OutKw) {
		parser.eat(InoutKw);
	}
	precision(parser);
	type_reference(parser);
	if parser.eat(Ident) && parser.at(LBracket) {
		array_size(parser);
	}
	parser.close(parameter, Param);
}

/// A local or global variable declaration after its keywords: `[const] [precision] type declarators ;`.
pub(crate) fn variable_declaration(parser: &mut Parser) {
	let declaration = parser.open();
	parser.eat(ConstKw);
	precision(parser);
	type_reference(parser);
	declarators(parser);
	parser.expect(Semicolon);
	parser.close(declaration, VarDecl);
}

fn precision(parser: &mut Parser) {
	if parser.at_any(PRECISION_KEYWORDS) {
		parser.advance();
	}
}

fn type_reference(parser: &mut Parser) {
	if !parser.at(Ident) {
		parser.error("expected a type");
		return;
	}

	let type_reference = parser.open();
	parser.advance();
	if parser.at(LBracket) {
		array_size(parser);
	}
	parser.close(type_reference, TypeRef);
}

fn array_size(parser: &mut Parser) {
	let size = parser.open();
	parser.advance();
	if !parser.at(RBracket) {
		expression(parser);
	}
	parser.expect(RBracket);
	parser.close(size, ArraySize);
}

fn declarators(parser: &mut Parser) {
	declarator(parser);
	while parser.eat(Comma) {
		declarator(parser);
	}
}

fn declarator(parser: &mut Parser) {
	if !parser.at(Ident) {
		parser.error("expected a name");
		return;
	}

	let declarator = parser.open();
	parser.advance();
	if parser.at(LBracket) {
		array_size(parser);
	}
	if parser.eat(Eq) {
		initializer(parser);
	}
	parser.close(declarator, Declarator);
}

fn initializer(parser: &mut Parser) {
	if !parser.at(LBrace) {
		expression(parser);
		return;
	}

	let list = parser.open();
	parser.advance();
	while !parser.at(RBrace) && !parser.at_end() {
		if parser.at(LBrace) || expressions::at_expression_start(parser) {
			initializer(parser);
			if !parser.at(RBrace) {
				parser.expect(Comma);
				if parser.at(RBrace) {
					parser.error("expected an expression");
				}
			}
		} else if parser.at(Semicolon) {
			break;
		} else {
			parser.advance_with_error("expected an expression");
		}
	}
	parser.expect(RBrace);
	parser.close(list, InitList);
}

/// Whether the tokens ahead start a declaration such as `vec3 a`, `Light l` or `float[2] a`, rather than an
/// expression. Only called when the current token is an identifier.
pub(crate) fn at_declaration_start(parser: &Parser) -> bool {
	const MAX_ARRAY_SIZE_TOKENS: usize = 64;

	match parser.nth(1) {
		Ident => true,
		LBracket => {
			let mut depth = 0_usize;
			for lookahead in 1..MAX_ARRAY_SIZE_TOKENS {
				match parser.nth(lookahead) {
					LBracket => depth += 1,
					RBracket => {
						depth -= 1;
						if depth == 0 {
							return parser.nth(lookahead + 1) == Ident;
						}
					}
					Eof | Semicolon | LBrace | RBrace => return false,
					_ => {}
				}
			}

			false
		}
		_ => false,
	}
}
