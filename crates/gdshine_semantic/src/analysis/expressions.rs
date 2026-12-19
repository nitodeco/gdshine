//! Expressions: name resolution, operators, members, indexing and calls.

use gdshine_syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TextRange};

use super::ty::{self, Access, ArraySize, Base, Literal, Ty, Value};
use super::{Analyzer, Check, Function, GlobalKind, Qualifier, child, first_token, is_expression};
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

impl Analyzer {
	pub(super) fn expression(&mut self, node: &SyntaxNode) -> Value {
		let value = match node.kind() {
			SyntaxKind::Literal => {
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

		let is_needed_later = value
			.ty
			.maybe_data()
			.is_some_and(|data_type| data_type == DataType::Float || data_type.component_count() >= 2);
		if is_needed_later {
			self.expression_types.insert(node.text_range(), value.ty.clone());
		}
		value
	}

	/// The type of an analyzed expression, if it is a float or a vector: the only types later checks ask about.
	fn expression_type(&self, node: &SyntaxNode) -> Ty {
		self.expression_types
			.get(&node.text_range())
			.cloned()
			.unwrap_or(Ty::UNKNOWN)
	}

	fn name(&mut self, node: &SyntaxNode) -> Value {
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

		let is_other_kind_of_name = DataType::from_name(text).is_some()
			|| self.structs.contains_key(text)
			|| self.functions.contains_key(text)
			|| builtins::is_builtin_function(text);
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

	/// Reports a write to a constant or uniform. Returns whether the value can be written.
	fn check_writable(&mut self, value: &Value, range: TextRange) {
		match value.access {
			Access::Constant => self.report(Check::InvalidAssignment, "Constants cannot be modified.", range),
			Access::Uniform => self.report(Check::InvalidAssignment, "Assignment to uniform.", range),
			Access::Variable | Access::Expression | Access::Unknown => {}
		}
	}

	fn unary(&mut self, node: &SyntaxNode) -> Value {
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
			self.check_writable(&value, operand.text_range());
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

	fn binary(&mut self, node: &SyntaxNode) -> Value {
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
		let invalid_operands = format!(
			"Invalid arguments to operator '{}': '{}, {}'.",
			operator.text(),
			left_value.ty,
			right_value.ty
		);

		if is_assignment(kind) {
			self.check_writable(&left_value, left.text_range());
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
				self.report(Check::TypeMismatch, invalid_operands, node.text_range());
			}
			return Value::expression(left_value.ty);
		}

		if matches!(kind, SyntaxKind::EqEq | SyntaxKind::BangEq) {
			self.check_float_comparison(node, &left, &right);
		}

		if let Ok(result) = ty::binary(kind, &left_value.ty, &right_value.ty) {
			return Value::expression(result);
		}

		self.report(Check::TypeMismatch, invalid_operands, node.text_range());
		Value::UNKNOWN
	}

	fn check_swizzle_assignment(&mut self, target: &SyntaxNode) {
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
	fn check_position_write(&mut self, assignment: &SyntaxNode, target: &SyntaxNode, value: &SyntaxNode) {
		let is_position = target.kind() == SyntaxKind::NameRef
			&& target.text() == "POSITION"
			&& self.lookup_local("POSITION").is_none()
			&& !self.globals.contains_key("POSITION")
			&& self.builtin_variable("POSITION").is_some();
		if !is_position {
			return;
		}

		let leading_tokens: Vec<String> = value
			.descendants_with_tokens()
			.filter_map(SyntaxElement::into_token)
			.filter(|token| !token.kind().is_trivia())
			.take(4)
			.map(|token| token.text().to_owned())
			.collect();
		if leading_tokens == ["vec4", "(", "VERTEX", ","] {
			self.report(
				Check::MagicPositionWrite,
				"You are attempting to assign the VERTEX position in model space to the vertex POSITION in clip space. The definition of clip space changed in version 4.3, so if this code was written prior to 4.3, it will not continue to work. Consider specifying the clip space z-component directly i.e. use `vec4(VERTEX.xy, 1.0, 1.0)`.",
				assignment.text_range(),
			);
		}
	}

	/// Godot warns when the operands right next to `==` or `!=` are both floats.
	fn check_float_comparison(&mut self, comparison: &SyntaxNode, left: &SyntaxNode, right: &SyntaxNode) {
		let (Some(left_operand), Some(right_operand)) = (rightmost_operand(left), leftmost_operand(right)) else {
			return;
		};

		let is_float = |analyzer: &Self, node: &SyntaxNode| analyzer.expression_type(node).is(DataType::Float);
		if is_float(self, &left_operand) && is_float(self, &right_operand) {
			self.report(
				Check::FloatComparison,
				"Direct floating-point comparison (this may not evaluate to `true` as you expect). Instead, use `abs(a - b) < 0.0001` for an approximate but predictable comparison.",
				comparison.text_range(),
			);
		}
	}

	fn ternary(&mut self, node: &SyntaxNode) -> Value {
		let parts: Vec<SyntaxNode> = node.children().collect();
		let values: Vec<Value> = parts.iter().map(|part| self.expression(part)).collect();
		let [condition, when_true, when_false] = values.as_slice() else {
			return Value::UNKNOWN;
		};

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
			when_false.ty.clone()
		} else {
			when_true.ty.clone()
		})
	}

	fn index(&mut self, node: &SyntaxNode) -> Value {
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
			_ => (Ty::UNKNOWN, None),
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

	fn field(&mut self, node: &SyntaxNode) -> Value {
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
				.get(name)
				.and_then(|fields| fields.iter().find(|(field_name, _)| field_name == text))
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

	fn call(&mut self, node: &SyntaxNode) -> Value {
		let Some(callee) = node.first_child() else {
			return Value::UNKNOWN;
		};
		let argument_nodes: Vec<SyntaxNode> = child(node, SyntaxKind::ArgList)
			.map_or_default(|list| list.children().filter(|part| is_expression(part.kind())).collect());

		match callee.kind() {
			SyntaxKind::FieldExpr => {
				let arguments = self.arguments(&argument_nodes);
				self.method_call(&callee, &arguments)
			}
			SyntaxKind::IndexExpr => {
				let arguments = self.arguments(&argument_nodes);
				self.array_constructor(&callee, &arguments, &argument_nodes)
			}
			SyntaxKind::NameRef => {
				let arguments = self.arguments(&argument_nodes);
				let Some(name) = callee.first_token() else {
					return Value::UNKNOWN;
				};
				self.named_call(node, &name, &arguments, &argument_nodes)
			}
			_ => {
				self.expression(&callee);
				self.arguments(&argument_nodes);
				Value::UNKNOWN
			}
		}
	}

	fn arguments(&mut self, argument_nodes: &[SyntaxNode]) -> Vec<Value> {
		argument_nodes
			.iter()
			.map(|argument| self.expression(argument))
			.collect()
	}

	fn method_call(&mut self, callee: &SyntaxNode, arguments: &[Value]) -> Value {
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
	fn array_constructor(&mut self, callee: &SyntaxNode, arguments: &[Value], argument_nodes: &[SyntaxNode]) -> Value {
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
		call: &SyntaxNode,
		name: &SyntaxToken,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode],
	) -> Value {
		let text = name.text();

		if DataType::from_name(text).is_some() {
			let arguments: Vec<Value> = arguments
				.iter()
				.zip(argument_nodes)
				.map(|(argument, argument_node)| {
					if is_operator_bool(argument_node, argument) {
						Value::UNKNOWN
					} else {
						argument.clone()
					}
				})
				.collect();
			return self.builtin_call(call, text, &arguments, argument_nodes);
		}
		if let Some(fields) = self.structs.get(text).cloned() {
			return self.struct_constructor(text, &fields, arguments, argument_nodes);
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
		call: &SyntaxNode,
		name: &str,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode],
	) -> Value {
		let overloads: Vec<&builtins::BuiltinFunction> = builtins::builtin_function_overloads(name)
			.filter(|overload| overload.arguments.len() == arguments.len())
			.collect();

		if arguments.iter().any(|argument| argument.ty.is_unknown()) {
			let candidates: Vec<DataType> = overloads
				.iter()
				.filter(|overload| {
					arguments
						.iter()
						.zip(overload.arguments)
						.all(|(argument, parameter)| argument.fits(&Ty::data(*parameter)))
				})
				.map(|overload| overload.return_type)
				.collect();
			return match candidates.split_first() {
				Some((first, rest)) if rest.iter().all(|other| other == first) => Value::expression(Ty::data(*first)),
				_ => Value::UNKNOWN,
			};
		}

		let maybe_exact = overloads.iter().find(|overload| {
			arguments
				.iter()
				.zip(overload.arguments)
				.all(|(argument, parameter)| argument.ty.is(*parameter))
		});
		let maybe_match = maybe_exact.or_else(|| {
			overloads.iter().find(|overload| {
				arguments
					.iter()
					.zip(overload.arguments)
					.all(|(argument, parameter)| argument.fits(&Ty::data(*parameter)))
			})
		});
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

		let maybe_stage = self.maybe_function.as_ref().and_then(|context| context.maybe_stage);
		if FRAGMENT_ONLY_FUNCTIONS.contains(&name)
			&& let Some(stage) = maybe_stage
			&& stage.name == VERTEX_STAGE
		{
			self.report(
				Check::InvalidCall,
				format!("'{name}' cannot be used within the '{VERTEX_STAGE}' processor function."),
				call.text_range(),
			);
		}

		Value::expression(Ty::data(overload.return_type))
	}

	fn struct_constructor(
		&mut self,
		name: &str,
		fields: &[(String, Ty)],
		arguments: &[Value],
		argument_nodes: &[SyntaxNode],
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
		}

		Value::expression(Ty {
			base: Base::Struct(name.to_owned()),
			maybe_array: None,
		})
	}

	fn user_call(
		&mut self,
		call: &SyntaxNode,
		name: &SyntaxToken,
		overloads: &[Function],
		maybe_current: Option<Function>,
		arguments: &[Value],
		argument_nodes: &[SyntaxNode],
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
			.find(|function| accepts(function, true))
			.or_else(|| overloads.iter().find(|function| accepts(function, false)));
		if let Some(function) = maybe_match {
			self.check_out_arguments(function, arguments, argument_nodes);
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

	fn check_out_arguments(&mut self, function: &Function, arguments: &[Value], argument_nodes: &[SyntaxNode]) {
		for ((parameter, argument), argument_node) in function.parameters.iter().zip(arguments).zip(argument_nodes) {
			let qualifier = match parameter.qualifier {
				Qualifier::In => continue,
				Qualifier::Out => "out",
				Qualifier::Inout => "inout",
			};
			if matches!(argument.access, Access::Expression | Access::Constant | Access::Uniform) {
				self.report(
					Check::InvalidCall,
					format!("A constant value cannot be passed for the '{qualifier}' parameter."),
					argument_node.text_range(),
				);
			}
		}
	}
}
