//! Statements and variable declarations.

use gdshine_syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TextRange};

use super::ty::{Access, ArraySize, Ty};
use super::{
	Analyzer, Check, Global, GlobalKind, Local, SamplerSettings, child, first_token, has_token, is_expression,
};
use crate::types::DataType;

/// Shader types whose shaders may use `discard`.
const DISCARD_SHADER_TYPES: &[&str] = &["canvas_item", "spatial"];

/// Whether Godot finds the end of a `switch` after its last case. It does when one of the case's own statements is a
/// `break` or `return`. When one is inside braces, what Godot does depends on what follows, so that is left alone.
fn ends_switch(last_clause: &SyntaxNode) -> bool {
	let is_ending = |kind: SyntaxKind| matches!(kind, SyntaxKind::BreakStmt | SyntaxKind::ReturnStmt);
	last_clause.children().any(|statement| is_ending(statement.kind()))
		|| last_clause
			.descendants()
			.filter(|node| node.kind() == SyntaxKind::Block)
			.any(|block| block.descendants().any(|node| is_ending(node.kind())))
}

impl<'t> Analyzer<'t> {
	/// The statements of a block, in the current scope.
	pub(super) fn block_statements(&mut self, block: &SyntaxNode<'t>) {
		for statement in block.children() {
			self.statement(&statement);
		}
	}

	fn statement(&mut self, statement: &SyntaxNode<'t>) {
		match statement.kind() {
			SyntaxKind::Block => {
				self.push_scope();
				self.block_statements(statement);
				self.pop_scope();
			}
			SyntaxKind::VarDecl => self.variable_declaration(statement, false),
			SyntaxKind::ExprStmt => {
				if let Some(expression) = statement.children().find(|child| is_expression(child.kind())) {
					self.expression(&expression);
				}
			}
			SyntaxKind::IfStmt => self.if_statement(statement),
			SyntaxKind::ForStmt => self.for_statement(statement),
			SyntaxKind::WhileStmt | SyntaxKind::DoWhileStmt => self.while_statement(statement),
			SyntaxKind::SwitchStmt => self.switch_statement(statement),
			SyntaxKind::BreakStmt if self.loop_depth == 0 && self.switch_depth == 0 => self.report(
				Check::InvalidStatement,
				"'break' is not allowed outside of a loop or 'switch' statement.",
				statement.text_range(),
			),
			SyntaxKind::ContinueStmt if self.continue_depth == 0 => self.report(
				Check::InvalidStatement,
				"'continue' is not allowed outside of a loop.",
				statement.text_range(),
			),
			SyntaxKind::ReturnStmt => self.return_statement(statement),
			SyntaxKind::DiscardStmt => self.discard_statement(statement),
			_ => {}
		}
	}

	/// A statement controlled by `if`, `else` or a loop, in its own scope.
	fn body(&mut self, body: &SyntaxNode<'t>) {
		self.push_scope();
		self.statement(body);
		self.pop_scope();
	}

	fn condition(&mut self, condition: &SyntaxNode<'t>) {
		let value = self.expression(condition);
		if !value.ty.is_unknown() && !value.ty.is(DataType::Bool) {
			self.report(
				Check::TypeMismatch,
				"Expected a boolean expression.",
				condition.text_range(),
			);
		}
	}

	fn if_statement(&mut self, statement: &SyntaxNode<'t>) {
		for part in statement.children() {
			match part.kind() {
				kind if is_expression(kind) => self.condition(&part),
				SyntaxKind::ElseBranch => {
					if let Some(body) = part.children().next() {
						self.body(&body);
					}
				}
				_ => self.body(&part),
			}
		}
	}

	fn for_statement(&mut self, statement: &SyntaxNode<'t>) {
		#[derive(PartialEq)]
		enum Part {
			Initializer,
			Condition,
			Update,
			Body,
		}

		self.push_scope();
		let mut part = Part::Initializer;
		for element in statement.children_with_tokens() {
			match element {
				SyntaxElement::Token(token) => match token.kind() {
					SyntaxKind::Semicolon if part == Part::Initializer => part = Part::Condition,
					SyntaxKind::Semicolon if part == Part::Condition => part = Part::Update,
					SyntaxKind::RParen => part = Part::Body,
					_ => {}
				},
				SyntaxElement::Node(node) => match part {
					Part::Initializer => {
						if node.kind() != SyntaxKind::VarDecl {
							self.report(
								Check::InvalidStatement,
								"The left expression is expected to be a variable declaration.",
								node.text_range(),
							);
						}
						self.statement(&node);
						part = Part::Condition;
					}
					Part::Condition => self.condition(&node),
					Part::Update => {
						self.expression(&node);
					}
					Part::Body => {
						self.loop_depth += 1;
						self.continue_depth += 1;
						self.body(&node);
						self.loop_depth -= 1;
						self.continue_depth -= 1;
					}
				},
			}
		}
		self.pop_scope();
	}

	/// Unlike for `if` and `for`, Godot takes a condition of any type.
	fn while_statement(&mut self, statement: &SyntaxNode<'t>) {
		for part in statement.children() {
			if is_expression(part.kind()) {
				self.expression(&part);
			} else {
				self.loop_depth += 1;
				self.continue_depth += 1;
				self.body(&part);
				self.loop_depth -= 1;
				self.continue_depth -= 1;
			}
		}
	}

	fn switch_statement(&mut self, statement: &SyntaxNode<'t>) {
		let mut case_values: Vec<i64> = Vec::new();
		let mut maybe_switch_type: Option<DataType> = None;
		let mut has_default = false;
		let maybe_last_clause = statement.children().filter(|part| !is_expression(part.kind())).last();
		// Godot doesn't let `continue` reach a loop from inside a `switch`.
		let outer_continue_depth = std::mem::take(&mut self.continue_depth);
		self.switch_depth += 1;

		for part in statement.children() {
			if is_expression(part.kind()) {
				let value = self.expression(&part);
				maybe_switch_type = value
					.ty
					.maybe_data()
					.filter(|data_type| matches!(data_type, DataType::Int | DataType::Uint));
				if !value.ty.is_unknown() && maybe_switch_type.is_none() {
					self.report(
						Check::TypeMismatch,
						"Expected an integer or unsigned integer expression.",
						part.text_range(),
					);
				}
				continue;
			}

			if part.kind() == SyntaxKind::DefaultClause {
				if has_default {
					let range = part.first_token().map_or(part.text_range(), SyntaxToken::text_range);
					self.report(
						Check::InvalidStatement,
						"Default case must be defined only once.",
						range,
					);
				}
				has_default = true;
			}

			// Each case is a scope of its own, and ends at its first `break` or `return`.
			self.push_scope();
			let mut maybe_ending: Option<&str> = None;
			for clause_part in part.children() {
				let is_case_value = part.kind() == SyntaxKind::CaseClause
					&& is_expression(clause_part.kind())
					&& clause_part.text_range().start() < first_colon_offset(&part);
				if is_case_value {
					self.case_value(&clause_part, maybe_switch_type, &mut case_values);
					continue;
				}

				if let Some(ending) = maybe_ending.take() {
					self.report(
						Check::InvalidStatement,
						format!("Expected 'case', 'default' or '}}' after '{ending}'."),
						clause_part.text_range(),
					);
				}
				self.statement(&clause_part);
				maybe_ending = match clause_part.kind() {
					SyntaxKind::BreakStmt => Some("break"),
					SyntaxKind::ReturnStmt => Some("return"),
					_ => maybe_ending,
				};
			}
			self.pop_scope();
		}

		match maybe_last_clause {
			Some(last_clause) if !ends_switch(&last_clause) => {
				let range = last_clause
					.first_token()
					.map_or(last_clause.text_range(), SyntaxToken::text_range);
				self.report(
					Check::InvalidStatement,
					"The last case of a 'switch' must end with 'break' or 'return'.",
					range,
				);
			}
			None if first_token(statement, SyntaxKind::LBrace).is_some() => self.report(
				Check::InvalidStatement,
				"Expected a 'case' or 'default'.",
				statement.text_range(),
			),
			_ => {}
		}

		self.switch_depth -= 1;
		self.continue_depth = outer_continue_depth;
	}

	/// Checks a case label, which Godot wants to be an integer literal or constant of the type switched on.
	fn case_value(
		&mut self,
		case_value: &SyntaxNode<'t>,
		maybe_switch_type: Option<DataType>,
		case_values: &mut Vec<i64>,
	) {
		let value = self.expression(case_value);
		let is_negated_literal = case_value.kind() == SyntaxKind::PrefixExpr
			&& case_value
				.first_token()
				.is_some_and(|operator| operator.kind() == SyntaxKind::Minus)
			&& case_value
				.first_child()
				.is_some_and(|operand| operand.kind() == SyntaxKind::Literal);
		let is_constant = match case_value.kind() {
			SyntaxKind::Literal => true,
			SyntaxKind::NameRef => value.access == Access::Constant || value.ty.is_unknown(),
			_ => is_negated_literal,
		};
		let has_switch_type = match (maybe_switch_type, value.ty.maybe_data()) {
			(Some(switch_type), Some(case_type)) => switch_type == case_type,
			(None, Some(case_type)) => matches!(case_type, DataType::Int | DataType::Uint),
			(_, None) => true,
		};
		if !is_constant || !has_switch_type {
			let message = if maybe_switch_type == Some(DataType::Uint) {
				"Expected an unsigned integer constant."
			} else {
				"Expected an integer constant."
			};
			self.report(Check::TypeMismatch, message, case_value.text_range());
			return;
		}

		let Some(label) = value
			.maybe_literal
			.and_then(super::ty::Literal::as_integer)
			.or_else(|| self.constant_integer(case_value))
		else {
			return;
		};
		if case_values.contains(&label) {
			self.report(
				Check::InvalidStatement,
				format!("Duplicated case label: {label}."),
				case_value.text_range(),
			);
		} else {
			case_values.push(label);
		}
	}

	fn return_statement(&mut self, statement: &SyntaxNode<'t>) {
		let maybe_value = statement
			.children()
			.find(|part| is_expression(part.kind()))
			.map(|expression| (self.expression(&expression), expression.text_range()));
		let Some(context) = &self.maybe_function else {
			return;
		};
		if context.maybe_stage.is_some() {
			let message = format!(
				"Using 'return' in the '{}' processor function is incorrect.",
				context.name
			);
			self.report(Check::InvalidStatement, message, statement.text_range());
			return;
		}
		let return_ty = context.function.return_ty.clone();
		if return_ty.is_unknown() {
			return;
		}

		let is_void = return_ty.is(DataType::Void);
		match maybe_value {
			Some(_) if is_void => self.report(
				Check::TypeMismatch,
				"'void' function cannot return a value.",
				statement.text_range(),
			),
			None if !is_void => self.report(
				Check::TypeMismatch,
				format!("Expected 'return' with an expression of type '{return_ty}'."),
				statement.text_range(),
			),
			Some((value, range)) if value.ty.differs_from(&return_ty) => self.report(
				Check::TypeMismatch,
				format!("Expected return with an expression of type '{return_ty}'."),
				range,
			),
			_ => {}
		}
	}

	fn discard_statement(&mut self, statement: &SyntaxNode<'t>) {
		let Some(shader_type) = self.maybe_shader_type else {
			return;
		};

		if !DISCARD_SHADER_TYPES.contains(&shader_type.name) {
			self.report(
				Check::InvalidStatement,
				format!(
					"Use of 'discard' is not supported for the '{}' shader type.",
					shader_type.name
				),
				statement.text_range(),
			);
			return;
		}

		let maybe_stage = self.maybe_function.as_ref().and_then(|context| context.maybe_stage);
		if let Some(stage) = maybe_stage {
			if !stage.can_discard {
				self.report(
					Check::InvalidStatement,
					format!(
						"'discard' cannot be used within the '{}' processor function.",
						stage.name
					),
					statement.text_range(),
				);
			}
		} else if let Some(context) = self.maybe_function.as_mut() {
			context.restricted_uses.push(("discard", statement.text_range()));
		}
	}

	/// Reports a variable type Godot rejects: `void`, a sampler, or an invalid precision modifier.
	fn check_variable_type(
		&mut self,
		declaration: &SyntaxNode<'t>,
		base_ty: &Ty,
		type_range: TextRange,
		is_constant: bool,
	) {
		self.check_precision(declaration, base_ty, type_range);
		match base_ty.maybe_data() {
			Some(DataType::Void) => self.report(
				Check::InvalidDeclaration,
				"The 'void' data type is not allowed here.",
				type_range,
			),
			Some(data_type) if data_type.is_sampler() => {
				let kind = if is_constant { "constant" } else { "variable" };
				self.report(
					Check::InvalidDeclaration,
					format!("Invalid {kind} type (samplers are not allowed)."),
					type_range,
				);
			}
			_ => {}
		}
	}

	/// A local variable declaration, or a global constant when `is_global`.
	pub(super) fn variable_declaration(&mut self, declaration: &SyntaxNode<'t>, is_global: bool) {
		let is_constant = has_token(declaration, SyntaxKind::ConstKw);
		if is_global && !is_constant {
			self.report(
				Check::InvalidDeclaration,
				"Global non-constant variables are not supported. Expected 'const' keyword before constant definition.",
				declaration.text_range(),
			);
		}
		let maybe_type_reference = child(declaration, SyntaxKind::TypeRef);
		let base_ty = maybe_type_reference.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));
		let type_range = maybe_type_reference.map_or(declaration.text_range(), SyntaxNode::text_range);
		self.check_variable_type(declaration, &base_ty, type_range, is_constant);

		for declarator in declaration
			.children()
			.filter(|candidate| candidate.kind() == SyntaxKind::Declarator)
		{
			self.declarator(&declarator, maybe_type_reference, &base_ty, is_global, is_constant);
		}
	}

	fn declarator(
		&mut self,
		declarator: &SyntaxNode<'t>,
		maybe_type_reference: Option<SyntaxNode<'t>>,
		base_ty: &Ty,
		is_global: bool,
		is_constant: bool,
	) {
		let Some(name) = first_token(declarator, SyntaxKind::Ident) else {
			return;
		};
		let maybe_size = child(declarator, SyntaxKind::ArraySize);
		if let Some(size) = maybe_size.filter(|_| base_ty.maybe_array.is_some()) {
			self.report(
				Check::InvalidDeclaration,
				"Array size is already defined.",
				size.text_range(),
			);
		}
		let mut ty = match maybe_size {
			Some(size) => {
				let array_size = self.array_size(&size);
				base_ty.clone().with_array(Some(array_size))
			}
			None => base_ty.clone(),
		};
		let has_empty_size = maybe_size
			.or_else(|| maybe_type_reference.and_then(|type_reference| child(&type_reference, SyntaxKind::ArraySize)))
			.is_some_and(|size| size.first_child().is_none());

		let maybe_initializer = declarator
			.children()
			.find(|candidate| is_expression(candidate.kind()) || candidate.kind() == SyntaxKind::InitList);
		let mut maybe_literal = None;
		match maybe_initializer {
			Some(initializer) if initializer.kind() == SyntaxKind::InitList => {
				ty = self.initializer_list(&initializer, ty, is_constant);
			}
			Some(initializer) => {
				let value = self.expression(&initializer);
				if ty.maybe_array == Some(ArraySize::Unknown)
					&& ty.base == value.ty.base
					&& value.ty.maybe_array.is_some()
				{
					ty.maybe_array = value.ty.maybe_array;
				}
				if value.ty.differs_from(&ty) {
					self.report(
						Check::TypeMismatch,
						format!("Invalid assignment of '{}' to '{ty}'.", value.ty),
						initializer.text_range(),
					);
				} else if is_constant {
					let is_sampler = ty.maybe_data().is_some_and(DataType::is_sampler);
					if !is_sampler && !self.is_constant_expression(&initializer) {
						self.report(
							Check::InvalidDeclaration,
							"Expected constant expression.",
							initializer.text_range(),
						);
					}
					maybe_literal = value.maybe_literal;
				}
			}
			None if is_constant => self.report(
				Check::InvalidDeclaration,
				"Expected initialization of constant.",
				name.text_range(),
			),
			None if has_empty_size => self.report(
				Check::InvalidDeclaration,
				"Expected array initialization.",
				name.text_range(),
			),
			None => {}
		}

		if is_global {
			if self.check_global_name(&name, GlobalKind::Constant) {
				self.globals.insert(
					name.text(),
					Global {
						kind: GlobalKind::Constant,
						ty,
						maybe_literal,
						sampler_settings: SamplerSettings::default(),
					},
				);
			}
		} else {
			let access = if is_constant {
				Access::Constant
			} else {
				Access::Variable
			};
			self.declare_local(
				&name,
				Local {
					ty,
					access,
					maybe_literal,
				},
			);
		}
	}

	/// Checks an array initializer `{a, b}` against the declared type, returning the type with its length filled in.
	fn initializer_list(&mut self, list: &SyntaxNode<'t>, ty: Ty, is_constant: bool) -> Ty {
		let elements: Vec<SyntaxNode<'t>> = list.children().collect();
		let Some(array_size) = ty.maybe_array else {
			return ty;
		};

		let element_ty = ty.element();
		for element in &elements {
			if !is_expression(element.kind()) {
				continue;
			}

			let value = self.expression(element);
			if value.ty.differs_from(&element_ty) {
				self.report(
					Check::TypeMismatch,
					format!("Invalid assignment of '{}' to '{element_ty}'.", value.ty),
					element.text_range(),
				);
			} else if is_constant && !self.is_constant_expression(element) {
				self.report(
					Check::InvalidDeclaration,
					"Expected constant expression.",
					element.text_range(),
				);
			}
		}

		let count = u32::try_from(elements.len()).unwrap_or(u32::MAX);
		match array_size {
			ArraySize::Known(length) if length != count => {
				self.report(
					Check::TypeMismatch,
					format!("Array size mismatch. Expected {length} elements (found {count})."),
					list.text_range(),
				);
				ty
			}
			ArraySize::Known(_) => ty,
			ArraySize::Unknown => ty.with_array(Some(ArraySize::Known(count))),
		}
	}

	pub(super) fn global_constant(&mut self, declaration: &SyntaxNode<'t>) {
		self.variable_declaration(declaration, true);
	}
}

/// Where the `:` that ends a `case` label is.
fn first_colon_offset(clause: &SyntaxNode) -> gdshine_syntax::TextSize {
	first_token(clause, SyntaxKind::Colon).map_or(clause.text_range().end(), |colon| colon.text_range().start())
}
