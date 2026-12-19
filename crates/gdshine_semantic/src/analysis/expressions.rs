//! Expressions: name resolution, operators, members, indexing and calls.

use gdshine_syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use super::ty::{self, Access, ArraySize, Base, Literal, Ty, Value};
use super::{
	Analyzer, Check, Function, GlobalKind, Qualifier, SamplerCallArg, VaryingStage, child, first_token, is_expression,
};
use crate::builtins::{self, FRAGMENT_ONLY_FUNCTIONS};
use crate::types::DataType;

/// Built-ins Godot 4 replaced with uniform hints.
const REMOVED_TEXTURES: [&str; 3] = ["SCREEN_TEXTURE", "DEPTH_TEXTURE", "NORMAL_ROUGHNESS_TEXTURE"];
const SWIZZLE_SETS: [&str; 3] = ["xyzw", "rgba", "stpq"];
const MAX_SWIZZLE_LENGTH: usize = 4;
/// The stage in which Godot forbids fragment-only functions such as `dFdx`.
const VERTEX_STAGE: &str = "vertex";

fn operator<'t>(node: &SyntaxNode<'t>) -> Option<SyntaxToken<'t>> {
	node.children_with_tokens()
		.filter_map(SyntaxElement::into_token)
		.find(|token| !token.kind().is_trivia() && token.kind() != SyntaxKind::ErrorToken)
}

fn is_assignment(kind: SyntaxKind) -> bool {
	matches!(
		kind,
		SyntaxKind::Eq
			| SyntaxKind::PlusEq
			| SyntaxKind::MinusEq
			| SyntaxKind::StarEq
			| SyntaxKind::SlashEq
			| SyntaxKind::PercentEq
			| SyntaxKind::ShlEq
			| SyntaxKind::ShrEq
			| SyntaxKind::AmpEq
			| SyntaxKind::PipeEq
			| SyntaxKind::CaretEq
	)
}

fn parse_literal(token: &SyntaxToken) -> Option<Literal> {
	let text = token.text();
	match token.kind() {
		SyntaxKind::TrueKw => Some(Literal::Bool(true)),
		SyntaxKind::FalseKw => Some(Literal::Bool(false)),
		SyntaxKind::FloatNumber => text.trim_end_matches(['f', 'F']).parse().ok().map(Literal::Float),
		SyntaxKind::IntNumber => {
			let is_unsigned = text.ends_with(['u', 'U']);
			let digits = text.trim_end_matches(['u', 'U']);
			let value = match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
				Some(hex_digits) => u64::from_str_radix(hex_digits, 16).ok()?,
				None => digits.parse::<u64>().ok()?,
			};
			if is_unsigned {
				Some(Literal::Uint(value))
			} else {
				i64::try_from(value).ok().map(Literal::Int)
			}
		}
		_ => None,
	}
}

/// Whether a token is a hexadecimal number without digits or with more than 32 bits.
fn is_invalid_hexadecimal(token: &SyntaxToken) -> bool {
	if token.kind() != SyntaxKind::IntNumber {
		return false;
	}

	let digits = token.text().trim_end_matches(['u', 'U']);
	digits
		.strip_prefix("0x")
		.or_else(|| digits.strip_prefix("0X"))
		.is_some_and(|hex_digits| u32::from_str_radix(hex_digits, 16).is_err())
}

/// The type a swizzle such as `.xy` gives on a vector, or Godot's message for an invalid one.
fn swizzle(data_type: DataType, text: &str) -> Result<DataType, String> {
	let invalid_member = || format!("Invalid member for '{}' expression: '.{text}'.", data_type.name());
	let count = data_type.component_count();
	let Some(scalar) = data_type.scalar().filter(|_| count >= 2) else {
		return Err(invalid_member());
	};
	if text.len() > MAX_SWIZZLE_LENGTH {
		return Err(invalid_member());
	}

	let Some(set) = text
		.chars()
		.next()
		.and_then(|first| SWIZZLE_SETS.into_iter().find(|set| set.contains(first)))
	else {
		return Err(invalid_member());
	};

	for component in text.chars() {
		match set.find(component) {
			Some(index) if index < count => {}
			None if SWIZZLE_SETS.iter().any(|other| other.contains(component)) => {
				return Err(format!(
					"Cannot combine symbols from different sets in expression '.{text}'."
				));
			}
			_ => return Err(invalid_member()),
		}
	}

	DataType::vector(scalar, text.len()).ok_or_else(invalid_member)
}

fn has_duplicate_components(text: &str) -> bool {
	text.char_indices()
		.any(|(index, component)| text[index + component.len_utf8()..].contains(component))
}

/// The operand Godot sees directly left of an operator: the rightmost primary of the left operand.
fn rightmost_operand<'t>(node: &SyntaxNode<'t>) -> Option<SyntaxNode<'t>> {
	match node.kind() {
		SyntaxKind::BinaryExpr | SyntaxKind::PrefixExpr | SyntaxKind::TernaryExpr => {
			rightmost_operand(&node.children().last()?)
		}
		_ => Some(*node),
	}
}

/// The operand Godot sees directly right of an operator, or `None` when that is a prefix operator.
fn leftmost_operand<'t>(node: &SyntaxNode<'t>) -> Option<SyntaxNode<'t>> {
	match node.kind() {
		SyntaxKind::BinaryExpr | SyntaxKind::TernaryExpr => leftmost_operand(&node.first_child()?),
		SyntaxKind::PrefixExpr => None,
		_ => Some(*node),
	}
}

/// Whether a constructor argument is an operator giving `bool`, such as `a == b`. Godot accepts these for any
/// component type, so their type is ignored.
fn is_operator_bool(node: &SyntaxNode, value: &Value) -> bool {
	let inner = std::iter::successors(Some(*node), |current| {
		(current.kind() == SyntaxKind::ParenExpr)
			.then(|| current.first_child())
			.flatten()
	})
	.last()
	.unwrap_or(*node);
	value.ty.is(DataType::Bool)
		&& matches!(
			inner.kind(),
			SyntaxKind::BinaryExpr | SyntaxKind::PrefixExpr | SyntaxKind::TernaryExpr
		)
}

fn type_list(values: &[Value]) -> Vec<String> {
	values.iter().map(|value| value.ty.to_string()).collect()
}

/// Why an expression can't be assigned to, if it isn't a variable or part of one.
fn unassignable_reason(target: &SyntaxNode) -> Option<&'static str> {
	match target.kind() {
		SyntaxKind::NameRef | SyntaxKind::Error => None,
		SyntaxKind::ParenExpr | SyntaxKind::FieldExpr | SyntaxKind::IndexExpr => {
			target.first_child().and_then(|base| unassignable_reason(&base))
		}
		SyntaxKind::CallExpr => Some("Assignment to function."),
		_ => Some("Assignment to constant expression."),
	}
}

/// The variable token at the root of an lvalue such as `v`, `v.x`, or `v[0]`.
fn root_name<'t>(target: &SyntaxNode<'t>) -> Option<SyntaxToken<'t>> {
	match target.kind() {
		SyntaxKind::NameRef => target.first_token(),
		SyntaxKind::ParenExpr | SyntaxKind::FieldExpr | SyntaxKind::IndexExpr => {
			target.first_child().and_then(|base| root_name(&base))
		}
		_ => None,
	}
}

impl<'t> Analyzer<'t> {
	pub(super) fn expression(&mut self, node: &SyntaxNode<'t>) -> Value {
		let value = match node.kind() {
			SyntaxKind::Literal => {
				if node.first_token().is_some_and(|token| is_invalid_hexadecimal(&token)) {
					self.report(
						Check::TypeMismatch,
						"Invalid (hexadecimal) numeric constant.",
						node.text_range(),
					);
				}
				node.first_token()
					.and_then(|token| parse_literal(&token))
					.map_or(Value::UNKNOWN, |literal| Value {
						ty: Ty::data(literal.data_type()),
						maybe_literal: Some(literal),
						access: Access::Expression,
					})
			}
			SyntaxKind::NameRef => self.name(node),
			SyntaxKind::ParenExpr => node
				.first_child()
				.map_or(Value::UNKNOWN, |inner| self.expression(&inner)),
			SyntaxKind::PrefixExpr | SyntaxKind::PostfixExpr => self.unary(node),
			SyntaxKind::BinaryExpr => self.binary(node),
			SyntaxKind::TernaryExpr => self.ternary(node),
			SyntaxKind::CallExpr => self.call(node),
			SyntaxKind::IndexExpr => self.index(node),
			SyntaxKind::FieldExpr => self.field(node),
			_ => Value::UNKNOWN,
		};

		let maybe_needed_later = value
			.ty
			.maybe_data()
			.filter(|data_type| *data_type == DataType::Float || data_type.component_count() >= 2);
		if let Some(slot) = self.expression_types.get_mut(node.index()) {
			*slot = maybe_needed_later;
		}
		value
	}

	/// The type of an analyzed expression, if it is a float or a vector: the only types later checks ask about.
	fn expression_type(&self, node: &SyntaxNode<'t>) -> Ty {
		self.expression_types
			.get(node.index())
			.copied()
			.flatten()
			.map_or(Ty::UNKNOWN, Ty::data)
	}

	fn name(&mut self, node: &SyntaxNode<'t>) -> Value {
		let Some(token) = node.first_token() else {
			return Value::UNKNOWN;
		};
		let text = token.text();

		if let Some(local) = self.lookup_local(text) {
			return Value {
				ty: local.ty.clone(),
				maybe_literal: None,
				access: local.access,
			};
		}
		if let Some(global) = self.globals.get(text) {
			let access = match global.kind {
				GlobalKind::Uniform => Access::Uniform,
				GlobalKind::Varying => Access::Variable,
				GlobalKind::Constant => Access::Constant,
			};
			return Value {
				ty: global.ty.clone(),
				maybe_literal: None,
				access,
			};
		}
		if let Some(variable) = self.builtin_variable(text) {
			let access = if variable.is_constant {
				Access::Constant
			} else {
				Access::Variable
			};
			return Value {
				ty: Ty::data(variable.data_type),
				maybe_literal: None,
				access,
			};
		}

		if DataType::from_name(text).is_none()
			&& !self.structs.contains_key(text)
			&& (self.functions.contains_key(text) || builtins::is_builtin_function(text))
		{
			self.report(
				Check::UndefinedName,
				format!("Can't use function as identifier: '{text}'."),
				token.text_range(),
			);
			return Value::UNKNOWN;
		}

		let is_other_kind_of_name = DataType::from_name(text).is_some() || self.structs.contains_key(text);
		if !is_other_kind_of_name && self.reports_unknown_names() {
			let message = if REMOVED_TEXTURES.contains(&text) {
				let lower = text.to_lowercase();
				format!(
					"{text} has been removed in favor of using hint_{lower} with a uniform. To continue with minimal code changes add 'uniform sampler2D {text} : hint_{lower}, filter_linear_mipmap;' near the top of your shader."
				)
			} else {
				format!("Unknown identifier in expression: '{text}'.")
			};
			self.report(Check::UndefinedName, message, token.text_range());
		}

		Value::UNKNOWN
	}

	/// Reports a write to something that can't be written: a constant, a uniform, or a value that isn't stored
	/// anywhere. Godot lets elements of uniform arrays be assigned.
	fn check_writable(&mut self, value: &Value, target: &SyntaxNode<'t>) {
		let range = target.text_range();
		if let Some(message) = unassignable_reason(target) {
			self.report(Check::InvalidAssignment, message, range);
			return;
		}

		match value.access {
			Access::Constant => self.report(Check::InvalidAssignment, "Constants cannot be modified.", range),
			Access::Uniform if target.kind() != SyntaxKind::IndexExpr => {
				self.report(Check::InvalidAssignment, "Assignment to uniform.", range);
			}
			Access::Variable => self.check_varying_write(target),
			Access::Uniform | Access::Expression | Access::Unknown => {}
		}
	}

	/// Enforces Godot's rules on which processor functions may assign to a varying.
	fn check_varying_write(&mut self, target: &SyntaxNode<'t>) {
		let Some(name_token) = root_name(target) else {
			return;
		};
		let name = name_token.text();
		if self.lookup_local(name).is_some() {
			return;
		}
		let Some(global) = self.globals.get(name) else {
			return;
		};
		if global.kind != GlobalKind::Varying {
			return;
		}
		let Some(current_fn) = self.maybe_function.as_ref().map(|context| context.name) else {
			return;
		};
		let range = target.text_range();
		if current_fn != "vertex" && current_fn != "fragment" {
			self.report(
				Check::InvalidAssignment,
				format!("Varying may not be assigned in the '{current_fn}' function."),
				range,
			);
			return;
		}
		let maybe_data = global.ty.maybe_data();
		let stage = self.varying_stages.get(name).copied().unwrap_or(VaryingStage::Unknown);
		match stage {
			VaryingStage::Unknown => {
				if current_fn == "vertex" {
					if let Some(data_type) = maybe_data.filter(|data| data.scalar() == Some(DataType::Bool)) {
						self.report(
							Check::InvalidAssignment,
							format!(
								"Varying with '{}' data type may only be assigned in the 'fragment' function.",
								data_type.name()
							),
							range,
						);
						return;
					}
					self.varying_stages.insert(name, VaryingStage::Vertex);
				} else {
					self.varying_stages.insert(name, VaryingStage::Fragment);
				}
			}
			VaryingStage::Vertex if current_fn == "fragment" => {
				self.report(
					Check::InvalidAssignment,
					"Varyings which assigned in 'vertex' function may not be reassigned in 'fragment' or 'light'.",
					range,
				);
			}
			VaryingStage::Fragment if current_fn == "vertex" => {
				self.report(
					Check::InvalidAssignment,
					"Varyings which assigned in 'fragment' function may not be reassigned in 'vertex' or 'light'.",
					range,
				);
			}
			VaryingStage::Vertex | VaryingStage::Fragment => {}
		}
	}

	fn unary(&mut self, node: &SyntaxNode<'t>) -> Value {
		let (Some(operator), Some(operand)) = (operator(node), node.first_child()) else {
			return Value::UNKNOWN;
		};
		let value = self.expression(&operand);
		let kind = operator.kind();

		if kind == SyntaxKind::Minus
			&& let Some(literal) = value.maybe_literal.and_then(Literal::negated)
		{
			return Value {
				ty: value.ty,
				maybe_literal: Some(literal),
				access: Access::Expression,
			};
		}
		if matches!(kind, SyntaxKind::PlusPlus | SyntaxKind::MinusMinus) {
			self.check_writable(&value, &operand);
		}

		if let Ok(result) = ty::unary(kind, &value.ty) {
			return Value::expression(result);
		}

		self.report(
			Check::TypeMismatch,
			format!(
				"Invalid arguments to unary operator '{}': {}.",
				operator.text(),
				value.ty
			),
			node.text_range(),
		);
		Value::UNKNOWN
	}

	fn binary(&mut self, node: &SyntaxNode<'t>) -> Value {
		let mut operands = node.children();
		let (Some(operator), Some(left), Some(right)) = (operator(node), operands.next(), operands.next()) else {
			for operand in node.children() {
				self.expression(&operand);
			}
			return Value::UNKNOWN;
		};
		let kind = operator.kind();
		let left_value = self.expression(&left);
		let right_value = self.expression(&right);
		let invalid_operands = |left_ty: &Ty, right_ty: &Ty| {
			format!(
				"Invalid arguments to operator '{}': '{left_ty}, {right_ty}'.",
				operator.text()
			)
		};

		if is_assignment(kind) {
			self.check_writable(&left_value, &left);
			self.check_swizzle_assignment(&left);
			if kind == SyntaxKind::Eq {
				self.check_position_write(node, &left, &right);
			}

			let is_valid = if kind == SyntaxKind::Eq {
				!right_value.ty.differs_from(&left_value.ty)
			} else {
				ty::binary(kind, &left_value.ty, &right_value.ty).is_ok()
			};
			if !is_valid {
				let message = invalid_operands(&left_value.ty, &right_value.ty);
				self.report(Check::TypeMismatch, message, node.text_range());
			}
			return Value::expression(left_value.ty);
		}

		if matches!(kind, SyntaxKind::EqEq | SyntaxKind::BangEq) {
			self.check_float_comparison(node, &left, &right);
		}

		if let Ok(result) = ty::binary(kind, &left_value.ty, &right_value.ty) {
			return Value::expression(result);
		}

		let message = invalid_operands(&left_value.ty, &right_value.ty);
		self.report(Check::TypeMismatch, message, node.text_range());
		Value::UNKNOWN
	}

	fn check_swizzle_assignment(&mut self, target: &SyntaxNode<'t>) {
		if target.kind() != SyntaxKind::FieldExpr {
			return;
		}

		let (Some(base), Some(field)) = (target.first_child(), first_token(target, SyntaxKind::Ident)) else {
			return;
		};
		let is_vector = self
			.expression_type(&base)
			.maybe_data()
			.is_some_and(|data_type| data_type.component_count() >= 2);
		if is_vector && has_duplicate_components(field.text()) {
			self.report(
				Check::InvalidAssignment,
				"Swizzling assignment contains duplicates.",
				field.text_range(),
			);
		}
	}

	/// Godot warns about `POSITION = vec4(VERTEX, ...)`, which wrote model space into clip space before Godot 4.3.
	fn check_position_write(&mut self, assignment: &SyntaxNode<'t>, target: &SyntaxNode<'t>, value: &SyntaxNode<'t>) {
		let is_position = target.kind() == SyntaxKind::NameRef
			&& target.text() == "POSITION"
			&& self.lookup_local("POSITION").is_none()
			&& !self.globals.contains_key("POSITION")
			&& self.builtin_variable("POSITION").is_some();
		if !is_position {
			return;
		}

		let leading_tokens = value
			.tokens()
			.filter(|token| !token.kind().is_trivia())
			.map(SyntaxToken::text)
			.take(4);
		if leading_tokens.eq(["vec4", "(", "VERTEX", ","]) {
			self.report(
				Check::MagicPositionWrite,
				"You are attempting to assign the VERTEX position in model space to the vertex POSITION in clip space. The definition of clip space changed in version 4.3, so if this code was written prior to 4.3, it will not continue to work. Consider specifying the clip space z-component directly i.e. use `vec4(VERTEX.xy, 1.0, 1.0)`.",
				assignment.text_range(),
			);
		}
	}

	/// Godot warns when the operands right next to `==` or `!=` are both floats.
	fn check_float_comparison(&mut self, comparison: &SyntaxNode<'t>, left: &SyntaxNode<'t>, right: &SyntaxNode<'t>) {
		let (Some(left_operand), Some(right_operand)) = (rightmost_operand(left), leftmost_operand(right)) else {
			return;
		};

		let is_float = |analyzer: &Self, node: &SyntaxNode<'t>| analyzer.expression_type(node).is(DataType::Float);
		if is_float(self, &left_operand) && is_float(self, &right_operand) {
			self.report(
				Check::FloatComparison,
				"Direct floating-point comparison (this may not evaluate to `true` as you expect). Instead, use `abs(a - b) < 0.0001` for an approximate but predictable comparison.",
				comparison.text_range(),
			);
		}
	}

	fn ternary(&mut self, node: &SyntaxNode<'t>) -> Value {
		let mut values = node.children().map(|part| self.expression(&part));
		let (Some(condition), Some(when_true), Some(when_false)) = (values.next(), values.next(), values.next()) else {
			return Value::UNKNOWN;
		};
		let has_more_parts = values.count() > 0;
		if has_more_parts {
			return Value::UNKNOWN;
		}

		let is_valid = (condition.ty.is_unknown() || condition.ty.is(DataType::Bool))
			&& !when_true.ty.differs_from(&when_false.ty);
		if !is_valid {
			self.report(
				Check::TypeMismatch,
				format!(
					"Invalid argument to ternary operator: '{}, {}, {}'.",
					condition.ty, when_true.ty, when_false.ty
				),
				node.text_range(),
			);
			return Value::UNKNOWN;
		}

		Value::expression(if when_true.ty.is_unknown() {
			when_false.ty
		} else {
			when_true.ty
		})
	}

	fn index(&mut self, node: &SyntaxNode<'t>) -> Value {
		let mut parts = node.children();
		let Some(base) = parts.next() else {
			return Value::UNKNOWN;
		};
		let base_value = self.expression(&base);
		let maybe_index = parts.next().map(|index| (self.expression(&index), index));

		if let Some((index_value, index)) = &maybe_index {
			let is_integer = index_value.ty.is(DataType::Int) || index_value.ty.is(DataType::Uint);
			if !index_value.ty.is_unknown() && !is_integer {
				self.report(
					Check::InvalidIndex,
					"Only integer expressions are allowed for indexing.",
					index.text_range(),
				);
			}
		}

		let (ty, maybe_length) = match (&base_value.ty.base, base_value.ty.maybe_array) {
			(Base::Unknown, _) => (Ty::UNKNOWN, None),
			(_, Some(array_size)) => {
				let maybe_length = match array_size {
					ArraySize::Known(length) => Some(u64::from(length)),
					ArraySize::Unknown => None,
				};
				(base_value.ty.element(), maybe_length)
			}
			(Base::Data(data_type), None) if data_type.is_matrix() => (
				DataType::vector(DataType::Float, data_type.matrix_size()).map_or(Ty::UNKNOWN, Ty::data),
				Some(data_type.matrix_size() as u64),
			),
			(Base::Data(data_type), None) if data_type.component_count() >= 2 => (
				data_type.scalar().map_or(Ty::UNKNOWN, Ty::data),
				Some(data_type.component_count() as u64),
			),
			_ => {
				self.report(
					Check::InvalidIndex,
					format!("An object of type '{}' can't be indexed.", base_value.ty),
					node.text_range(),
				);
				(Ty::UNKNOWN, None)
			}
		};

		if let (Some(length), Some((index_value, index))) = (maybe_length, &maybe_index)
			&& let Some(position) = index_value.maybe_literal.and_then(Literal::as_integer)
		{
			let is_out_of_range = u64::try_from(position).map_or(true, |position| position >= length);
			if is_out_of_range {
				self.report(
					Check::InvalidIndex,
					format!("Index [{position}] out of range [0..{}].", length - 1),
					index.text_range(),
				);
			}
		}

		Value {
			ty,
			maybe_literal: None,
			access: base_value.access,
		}
	}

	fn field(&mut self, node: &SyntaxNode<'t>) -> Value {
		let Some(base) = node.first_child() else {
			return Value::UNKNOWN;
		};
		let base_value = self.expression(&base);
		let Some(field) = first_token(node, SyntaxKind::Ident) else {
			return Value::UNKNOWN;
		};
		let text = field.text();

		if base_value.ty.is_unknown() || base_value.ty.maybe_array.is_some() {
			return Value::UNKNOWN;
		}

		let result = match &base_value.ty.base {
			Base::Struct(name) => self
				.structs
				.get(name.as_str())
				.and_then(|fields| fields.iter().find(|(field_name, _)| *field_name == text))
				.map(|(_, field_ty)| field_ty.clone())
				.ok_or_else(|| format!("Invalid member for '{name}' expression: '.{text}'.")),
			Base::Data(data_type) => swizzle(*data_type, text).map(Ty::data),
			Base::Unknown => Ok(Ty::UNKNOWN),
		};

		match result {
			Ok(ty) => Value {
				ty,
				maybe_literal: None,
				access: base_value.access,
			},
			Err(message) => {
				self.report(Check::InvalidMember, message, field.text_range());
				Value::UNKNOWN
			}
		}
	}

	fn call(&mut self, node: &SyntaxNode<'t>) -> Value {
		let Some(callee) = node.first_child() else {
			return Value::UNKNOWN;
		};
		let mut argument_nodes = self.node_buffers.pop().unwrap_or_default();
		if let Some(list) = child(node, SyntaxKind::ArgList) {
			argument_nodes.extend(list.children().filter(|part| is_expression(part.kind())));
		}
		let mut arguments = self.value_buffers.pop().unwrap_or_default();

		let value = match callee.kind() {
			SyntaxKind::FieldExpr => {
				self.arguments(&argument_nodes, &mut arguments);
				self.method_call(&callee, &arguments)
			}
			SyntaxKind::IndexExpr => {
				self.arguments(&argument_nodes, &mut arguments);
				self.array_constructor(&callee, &arguments, &argument_nodes)
			}
			SyntaxKind::NameRef => {
				self.arguments(&argument_nodes, &mut arguments);
				match callee.first_token() {
					Some(name) => self.named_call(node, &name, &mut arguments, &argument_nodes),
					None => Value::UNKNOWN,
				}
			}
			_ => {
				self.expression(&callee);
				self.arguments(&argument_nodes, &mut arguments);
				Value::UNKNOWN
			}
		};

		argument_nodes.clear();
		arguments.clear();
		self.node_buffers.push(argument_nodes);
		self.value_buffers.push(arguments);
		value
	}

	fn arguments(&mut self, argument_nodes: &[SyntaxNode<'t>], arguments: &mut Vec<Value>) {
		for argument in argument_nodes {
			let value = self.expression(argument);
			arguments.push(value);
		}
	}

	fn method_call(&mut self, callee: &SyntaxNode<'t>, arguments: &[Value]) -> Value {
		let Some(base) = callee.first_child() else {
			return Value::UNKNOWN;
		};
		let base_value = self.expression(&base);
		let Some(method) = first_token(callee, SyntaxKind::Ident) else {
			return Value::UNKNOWN;
		};

		if base_value.ty.base == Base::Unknown {
			return Value::UNKNOWN;
		}
		if base_value.ty.maybe_array.is_some() {
			let is_length = method.text() == "length" && arguments.is_empty();
			return if is_length {
				Value::expression(Ty::data(DataType::Int))
			} else {
				Value::UNKNOWN
			};
		}

		self.report(
			Check::InvalidMember,
			format!(
				"Invalid member for '{}' expression: '.{}'.",
				base_value.ty,
				method.text()
			),
			method.text_range(),
		);
		Value::UNKNOWN
	}

	/// `float[](a, b)` or `float[2](a, b)`.
	fn array_constructor(
		&mut self,
		callee: &SyntaxNode<'t>,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode<'t>],
	) -> Value {
		let Some(type_name) = callee
			.first_child()
			.filter(|base| base.kind() == SyntaxKind::NameRef)
			.and_then(SyntaxNode::first_token)
		else {
			self.expression(callee);
			return Value::UNKNOWN;
		};

		let element_ty = if let Some(data_type) = DataType::from_name(type_name.text()) {
			Ty::data(data_type)
		} else if self.structs.contains_key(type_name.text()) {
			Ty {
				base: Base::Struct(type_name.text().to_owned()),
				maybe_array: None,
			}
		} else {
			self.expression(callee);
			return Value::UNKNOWN;
		};

		for (argument, argument_node) in arguments.iter().zip(argument_nodes) {
			if argument.ty.differs_from(&element_ty) {
				self.report(
					Check::TypeMismatch,
					format!("Invalid assignment of '{}' to '{element_ty}'.", argument.ty),
					argument_node.text_range(),
				);
			}
		}

		let count = u32::try_from(arguments.len()).unwrap_or(u32::MAX);
		let maybe_declared_length = callee
			.children()
			.nth(1)
			.and_then(|size| self.expression(&size).maybe_literal)
			.and_then(Literal::as_integer);
		if let Some(length) = maybe_declared_length
			&& length != i64::from(count)
		{
			self.report(
				Check::TypeMismatch,
				format!("Array size mismatch. Expected {length} elements (found {count})."),
				callee.text_range(),
			);
		}

		Value::expression(element_ty.with_array(Some(ArraySize::Known(count))))
	}

	fn named_call(
		&mut self,
		call: &SyntaxNode<'t>,
		name: &SyntaxToken<'t>,
		arguments: &mut [Value],
		argument_nodes: &[SyntaxNode<'t>],
	) -> Value {
		let text = name.text();

		if DataType::from_name(text).is_some() {
			for (argument, argument_node) in arguments.iter_mut().zip(argument_nodes) {
				if is_operator_bool(argument_node, argument) {
					*argument = Value::UNKNOWN;
				}
			}
			return self.builtin_call(call, text, arguments, argument_nodes);
		}
		if let Some(fields) = self.structs.get(text).cloned() {
			return self.struct_constructor(call, text, &fields, arguments, argument_nodes);
		}

		let is_processor = self.maybe_shader_type.is_some_and(|shader_type| {
			shader_type
				.stages
				.iter()
				.any(|stage| stage.is_main && stage.name == text)
		});
		if is_processor {
			self.report(
				Check::InvalidCall,
				format!("Function '{text}' can't be called from source code."),
				call.text_range(),
			);

			return Value::UNKNOWN;
		}

		let maybe_overloads = self.functions.get(text).cloned();
		let maybe_current = self
			.maybe_function
			.as_ref()
			.filter(|context| context.name == text)
			.map(|context| context.function.clone());
		if maybe_overloads.is_some() || maybe_current.is_some() {
			return self.user_call(
				call,
				name,
				&maybe_overloads.unwrap_or_default(),
				maybe_current,
				arguments,
				argument_nodes,
			);
		}

		if let Some(stage_function) = self.stage_function(text) {
			let parameters: Vec<Ty> = stage_function.arguments.iter().copied().map(Ty::data).collect();
			let is_match = parameters.len() == arguments.len()
				&& arguments
					.iter()
					.zip(&parameters)
					.all(|(argument, parameter)| argument.fits(parameter));
			if !is_match {
				self.report(
					Check::InvalidCall,
					format!(
						"Invalid arguments for the built-in function: \"{text}({})\".",
						type_list(arguments).join(",")
					),
					call.text_range(),
				);
			}
			if let Some(context) = self.maybe_function.as_mut()
				&& context.maybe_stage.is_none()
			{
				context.restricted_uses.push((stage_function.name, call.text_range()));
			}
			return Value::expression(Ty::data(stage_function.return_type));
		}

		if builtins::is_builtin_function(text) {
			return self.builtin_call(call, text, arguments, argument_nodes);
		}

		if self.reports_unknown_names() && self.lookup_local(text).is_none() && !self.globals.contains_key(text) {
			self.report(
				Check::UndefinedName,
				format!("No matching function found for: '{text}'."),
				name.text_range(),
			);
		}
		Value::UNKNOWN
	}

	fn builtin_call(
		&mut self,
		call: &SyntaxNode<'t>,
		name: &str,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode<'t>],
	) -> Value {
		let overloads = || {
			builtins::builtin_function_overloads(name).filter(|overload| overload.arguments.len() == arguments.len())
		};
		let fits = |overload: &builtins::BuiltinFunction| {
			arguments
				.iter()
				.zip(overload.arguments)
				.all(|(argument, parameter)| argument.fits(&Ty::data(*parameter)))
		};

		if arguments.iter().any(|argument| argument.ty.is_unknown()) {
			let mut candidates = overloads()
				.filter(|overload| fits(overload))
				.map(|overload| overload.return_type);
			return match candidates.next() {
				Some(first) if candidates.all(|other| other == first) => Value::expression(Ty::data(first)),
				_ => Value::UNKNOWN,
			};
		}

		let maybe_exact = overloads().find(|overload| {
			arguments
				.iter()
				.zip(overload.arguments)
				.all(|(argument, parameter)| argument.ty.is(*parameter))
		});
		let maybe_match = maybe_exact.or_else(|| overloads().find(|overload| fits(overload)));
		let Some(overload) = maybe_match else {
			self.report(
				Check::InvalidCall,
				format!(
					"Invalid arguments for the built-in function: \"{name}({})\".",
					type_list(arguments).join(",")
				),
				call.text_range(),
			);
			return Value::UNKNOWN;
		};

		for &index in builtins::out_arguments(name) {
			if let (Some(argument), Some(argument_node)) = (arguments.get(index), argument_nodes.get(index))
				&& argument.access == Access::Expression
			{
				self.report(
					Check::InvalidCall,
					format!(
						"Argument {} of function '{name}' is not a variable, array, or member.",
						index + 1
					),
					argument_node.text_range(),
				);
			}
		}

		if let Some(&fragment_only_name) = FRAGMENT_ONLY_FUNCTIONS.iter().find(|&&candidate| candidate == name) {
			let maybe_stage = self.maybe_function.as_ref().and_then(|context| context.maybe_stage);
			if let Some(stage) = maybe_stage {
				if stage.name == VERTEX_STAGE {
					self.report(
						Check::InvalidCall,
						format!(
							"'{fragment_only_name}' cannot be used within the '{VERTEX_STAGE}' processor function."
						),
						call.text_range(),
					);
				}
			} else if let Some(context) = self.maybe_function.as_mut() {
				context.restricted_uses.push((fragment_only_name, call.text_range()));
			}
		}

		Value::expression(Ty::data(overload.return_type))
	}

	fn struct_constructor(
		&mut self,
		call: &SyntaxNode<'t>,
		name: &str,
		fields: &[(&str, Ty)],
		arguments: &[Value],
		argument_nodes: &[SyntaxNode<'t>],
	) -> Value {
		if fields.len() == arguments.len() {
			for ((_, field_ty), (argument, argument_node)) in fields.iter().zip(arguments.iter().zip(argument_nodes)) {
				if argument.ty.differs_from(field_ty) {
					self.report(
						Check::TypeMismatch,
						format!("Invalid assignment of '{}' to '{field_ty}'.", argument.ty),
						argument_node.text_range(),
					);
				}
			}
		} else {
			let range = match (argument_nodes.first(), argument_nodes.last()) {
				(Some(first), Some(last)) => first.text_range().cover(last.text_range()),
				_ => call.text_range(),
			};
			self.report(
				Check::InvalidCall,
				format!(
					"Expected {} arguments for the '{name}' constructor, found {}.",
					fields.len(),
					arguments.len()
				),
				range,
			);
		}

		Value::expression(Ty {
			base: Base::Struct(name.to_owned()),
			maybe_array: None,
		})
	}

	fn user_call(
		&mut self,
		call: &SyntaxNode<'t>,
		name: &SyntaxToken<'t>,
		overloads: &[Function],
		maybe_current: Option<Function>,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode<'t>],
	) -> Value {
		let text = name.text();
		let accepts = |function: &Function, is_exact: bool| {
			function.parameters.len() == arguments.len()
				&& arguments.iter().zip(&function.parameters).all(|(argument, parameter)| {
					if is_exact {
						argument.ty.is_unknown() || argument.ty == parameter.ty
					} else {
						argument.fits(&parameter.ty)
					}
				})
		};

		let maybe_match = overloads
			.iter()
			.enumerate()
			.find(|(_, function)| accepts(function, true))
			.or_else(|| {
				overloads
					.iter()
					.enumerate()
					.find(|(_, function)| accepts(function, false))
			});
		if let Some((overload_index, function)) = maybe_match {
			self.check_user_call_arguments(text, overload_index, function, arguments, argument_nodes);
			self.check_restricted_uses(text, function);
			return Value::expression(function.return_ty.clone());
		}

		if let Some(current) = maybe_current {
			self.report(Check::Recursion, "Recursion is not allowed.", call.text_range());
			return Value::expression(current.return_ty);
		}

		if arguments.iter().any(|argument| argument.ty.is_unknown()) {
			return Value::UNKNOWN;
		}

		let message = match overloads {
			[function] => {
				let parameters: Vec<String> = function
					.parameters
					.iter()
					.map(|parameter| parameter.ty.to_string())
					.collect();
				let signature = format!("{text}({})", parameters.join(", "));
				let expected = function.parameters.len();
				let received = arguments.len();
				match received.cmp(&expected) {
					std::cmp::Ordering::Greater => format!(
						"Too many arguments for \"{signature}\" call. Expected at most {expected} but received {received}."
					),
					std::cmp::Ordering::Less => format!(
						"Too few arguments for \"{signature}\" call. Expected at least {expected} but received {received}."
					),
					std::cmp::Ordering::Equal => arguments
						.iter()
						.zip(&function.parameters)
						.enumerate()
						.find(|(_, (argument, parameter))| !argument.fits(&parameter.ty))
						.map_or_else(
							|| format!("No matching function for \"{signature}\" call."),
							|(index, (argument, parameter))| {
								format!(
									"No matching function for \"{signature}\" call: argument {} should be {} but is {}.",
									index + 1,
									parameter.ty,
									argument.ty
								)
							},
						),
				}
			}
			_ => format!("No matching function for \"{text}\" call."),
		};
		self.report(Check::InvalidCall, message, call.text_range());
		Value::UNKNOWN
	}

	fn check_restricted_uses(&mut self, callee_name: &'t str, callee: &Function) {
		if callee.restricted_uses.is_empty() {
			return;
		}
		let maybe_stage = self.maybe_function.as_ref().and_then(|context| context.maybe_stage);
		if let Some(stage) = maybe_stage {
			for &(item, item_range) in &callee.restricted_uses {
				if item == "discard" && !stage.can_discard {
					self.report(
						Check::InvalidStatement,
						format!(
							"'discard' cannot be used here, because '{callee_name}' is called by the '{}' processor function (which is not allowed).",
							stage.name
						),
						item_range,
					);
				} else if FRAGMENT_ONLY_FUNCTIONS.contains(&item) && stage.name == VERTEX_STAGE {
					self.report(
						Check::InvalidCall,
						format!(
							"'{item}' cannot be used here, because '{callee_name}' is called by the '{VERTEX_STAGE}' processor function (which is not allowed)."
						),
						item_range,
					);
				} else if item != "discard"
					&& !FRAGMENT_ONLY_FUNCTIONS.contains(&item)
					&& stage.function(item).is_none()
				{
					self.report(
						Check::InvalidCall,
						format!(
							"'{item}' cannot be used here, because '{callee_name}' is called by the '{}' processor function (which is not allowed).",
							stage.name
						),
						item_range,
					);
				}
			}
		} else if let Some(context) = self.maybe_function.as_mut() {
			for &entry in &callee.restricted_uses {
				if !context.restricted_uses.contains(&entry) {
					context.restricted_uses.push(entry);
				}
			}
		}
	}

	fn check_user_call_arguments(
		&mut self,
		callee_name: &'t str,
		overload_index: usize,
		function: &Function,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode<'t>],
	) {
		let current_fn = self.maybe_function.as_ref().map(|context| context.name);
		for (arg_index, ((parameter, argument), argument_node)) in function
			.parameters
			.iter()
			.zip(arguments)
			.zip(argument_nodes)
			.enumerate()
		{
			let is_out = parameter.qualifier != Qualifier::In;
			if is_out && matches!(argument.access, Access::Expression | Access::Constant | Access::Uniform) {
				let qualifier = if parameter.qualifier == Qualifier::Out {
					"out"
				} else {
					"inout"
				};
				self.report(
					Check::InvalidCall,
					format!("A constant value cannot be passed for the '{qualifier}' parameter."),
					argument_node.text_range(),
				);
			}

			self.check_varying_argument(parameter.qualifier, current_fn, argument_node);

			if parameter.ty.maybe_data().is_some_and(DataType::is_sampler) {
				self.check_sampler_argument(callee_name, overload_index, arg_index, argument_node);
			}
		}
	}

	fn check_varying_argument(
		&mut self,
		qualifier: Qualifier,
		maybe_current_fn: Option<&'t str>,
		argument_node: &SyntaxNode<'t>,
	) {
		let Some(name_token) = root_name(argument_node) else {
			return;
		};
		let var_name = name_token.text();
		if self.lookup_local(var_name).is_some() {
			return;
		}
		if !self
			.globals
			.get(var_name)
			.is_some_and(|global| global.kind == GlobalKind::Varying)
		{
			return;
		}

		let is_out = qualifier != Qualifier::In;
		let stage = self
			.varying_stages
			.get(var_name)
			.copied()
			.unwrap_or(VaryingStage::Unknown);
		let is_forbidden = match stage {
			VaryingStage::Unknown => is_out,
			VaryingStage::Vertex => is_out && maybe_current_fn != Some("vertex"),
			VaryingStage::Fragment => {
				if is_out {
					maybe_current_fn != Some("fragment")
				} else {
					!matches!(maybe_current_fn, Some("fragment" | "light"))
				}
			}
		};
		if is_forbidden {
			let qualifier_name = match qualifier {
				Qualifier::In => "in",
				Qualifier::Out => "out",
				Qualifier::Inout => "inout",
			};
			self.report(
				Check::InvalidCall,
				format!("Varying '{var_name}' cannot be passed for the '{qualifier_name}' parameter in that context."),
				argument_node.text_range(),
			);
		}
	}

	fn check_sampler_argument(
		&mut self,
		callee_name: &'t str,
		overload_index: usize,
		arg_index: usize,
		argument_node: &SyntaxNode<'t>,
	) {
		if argument_node.kind() != SyntaxKind::NameRef {
			return;
		}
		let Some(token) = argument_node.first_token() else {
			return;
		};
		let var_name = token.text();
		if self.lookup_local(var_name).is_some() {
			return;
		}

		let current_arg = if let Some(global) = self.globals.get(var_name) {
			if global.kind != GlobalKind::Uniform {
				return;
			}
			SamplerCallArg::Uniform(global.sampler_settings)
		} else if let Some(builtin) = self.builtin_variable(var_name) {
			if builtin.name == "RADIANCE" {
				self.report(
					Check::InvalidCall,
					"Unable to pass RADIANCE texture sampler as a parameter to a custom function. Consider sampling it in the main function and then passing the vector result to the custom function.",
					argument_node.text_range(),
				);
				return;
			}
			SamplerCallArg::Builtin(builtin.name)
		} else {
			return;
		};

		let key = (callee_name, overload_index, arg_index);
		match self.sampler_call_args.get(&key).copied() {
			None => {
				self.sampler_call_args.insert(key, current_arg);
			}
			Some(previous) if previous == current_arg => {}
			Some(SamplerCallArg::Builtin(_)) if matches!(current_arg, SamplerCallArg::Uniform(_)) => {
				self.report(
					Check::InvalidCall,
					format!("Sampler argument {arg_index} of function '{callee_name}' called more than once using both built-ins and uniform textures, this is not supported (use either one or the other)."),
					argument_node.text_range(),
				);
			}
			Some(SamplerCallArg::Uniform(_)) if matches!(current_arg, SamplerCallArg::Builtin(_)) => {
				self.report(
					Check::InvalidCall,
					format!("Sampler argument {arg_index} of function '{callee_name}' called more than once using both built-ins and uniform textures, this is not supported (use either one or the other)."),
					argument_node.text_range(),
				);
			}
			Some(SamplerCallArg::Builtin(_)) => {
				self.report(
					Check::InvalidCall,
					format!("Sampler argument {arg_index} of function '{callee_name}' called more than once using different built-ins. Only calling with the same built-in is supported."),
					argument_node.text_range(),
				);
			}
			Some(SamplerCallArg::Uniform(_)) => {
				self.report(
					Check::InvalidCall,
					format!("Sampler argument {arg_index} of function '{callee_name}' called more than once using textures that differ in either filter, repeat, or texture hint setting."),
					argument_node.text_range(),
				);
			}
		}
	}
}
