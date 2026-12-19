//! Types of expressions, and the rules Godot applies to operators.

use std::fmt;

use gdshine_syntax::SyntaxKind;

use crate::types::DataType;

/// What a type is built from: a built-in type, a struct, or unknown when an earlier problem hides it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Base {
	Unknown,
	Data(DataType),
	Struct(String),
}

/// The length of an array type, when it can be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArraySize {
	Known(u32),
	Unknown,
}

/// The type of a value. Unknown types never cause diagnostics, so one problem doesn't cascade into many.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ty {
	pub base: Base,
	pub maybe_array: Option<ArraySize>,
}

impl Ty {
	pub const UNKNOWN: Ty = Ty {
		base: Base::Unknown,
		maybe_array: None,
	};

	pub fn data(data_type: DataType) -> Ty {
		Ty {
			base: Base::Data(data_type),
			maybe_array: None,
		}
	}

	pub fn with_array(self, maybe_array: Option<ArraySize>) -> Ty {
		Ty { maybe_array, ..self }
	}

	pub fn is_unknown(&self) -> bool {
		self.base == Base::Unknown || self.maybe_array == Some(ArraySize::Unknown)
	}

	/// The built-in type of a value that is neither an array nor a struct.
	pub fn maybe_data(&self) -> Option<DataType> {
		match (&self.base, self.maybe_array) {
			(Base::Data(data_type), None) => Some(*data_type),
			_ => None,
		}
	}

	pub fn element(&self) -> Ty {
		Ty {
			base: self.base.clone(),
			maybe_array: None,
		}
	}

	/// Whether two types are known to differ. Unknown types differ from nothing.
	pub fn differs_from(&self, other: &Ty) -> bool {
		!self.is_unknown() && !other.is_unknown() && self != other
	}

	pub fn is(&self, data_type: DataType) -> bool {
		self.maybe_data() == Some(data_type)
	}
}

impl fmt::Display for Ty {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match &self.base {
			Base::Unknown => write!(formatter, "unknown")?,
			Base::Data(data_type) => write!(formatter, "{}", data_type.name())?,
			Base::Struct(name) => write!(formatter, "{name}")?,
		}

		match self.maybe_array {
			Some(ArraySize::Known(size)) => write!(formatter, "[{size}]"),
			Some(ArraySize::Unknown) => write!(formatter, "[]"),
			None => Ok(()),
		}
	}
}

/// The value of a literal, possibly negated or parenthesized. Godot converts these between scalar types when they are
/// passed to functions and constructors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Literal {
	Bool(bool),
	Int(i64),
	Uint(u64),
	Float(f64),
}

impl Literal {
	pub fn data_type(self) -> DataType {
		match self {
			Literal::Bool(_) => DataType::Bool,
			Literal::Int(_) => DataType::Int,
			Literal::Uint(_) => DataType::Uint,
			Literal::Float(_) => DataType::Float,
		}
	}

	/// Whether Godot's `convert_constant` turns this literal into `target`.
	pub fn converts_to(self, target: DataType) -> bool {
		match (self, target) {
			(literal, target) if literal.data_type() == target => true,
			(Literal::Int(value), DataType::Uint) => value >= 0,
			(Literal::Uint(value), DataType::Int) => value <= 0x7FFF_FFFF,
			(Literal::Int(_) | Literal::Uint(_), DataType::Float) => true,
			_ => false,
		}
	}

	pub fn as_integer(self) -> Option<i64> {
		match self {
			Literal::Int(value) => Some(value),
			Literal::Uint(value) => i64::try_from(value).ok(),
			_ => None,
		}
	}

	pub fn negated(self) -> Option<Literal> {
		match self {
			Literal::Int(value) => Some(Literal::Int(-value)),
			Literal::Float(value) => Some(Literal::Float(-value)),
			Literal::Bool(_) | Literal::Uint(_) => None,
		}
	}
}

/// Whether and how a value can be written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
	Variable,
	Constant,
	Uniform,
	Expression,
	Unknown,
}

/// What the analyzer knows about an expression.
#[derive(Debug, Clone)]
pub(crate) struct Value {
	pub ty: Ty,
	pub maybe_literal: Option<Literal>,
	pub access: Access,
}

impl Value {
	pub const UNKNOWN: Value = Value {
		ty: Ty::UNKNOWN,
		maybe_literal: None,
		access: Access::Unknown,
	};

	pub fn expression(ty: Ty) -> Value {
		Value {
			ty,
			maybe_literal: None,
			access: Access::Expression,
		}
	}

	/// Whether the value can be passed where `target` is expected: the same type, or a literal Godot converts.
	pub fn fits(&self, target: &Ty) -> bool {
		if self.ty.is_unknown() || target.is_unknown() || self.ty == *target {
			return true;
		}

		match (self.maybe_literal, target.maybe_data()) {
			(Some(literal), Some(data_type)) => literal.converts_to(data_type),
			_ => false,
		}
	}
}

fn is_numeric(data_type: DataType) -> bool {
	data_type.scalar().is_some_and(|scalar| scalar != DataType::Bool)
}

fn is_integer(data_type: DataType) -> bool {
	matches!(data_type.scalar(), Some(DataType::Int | DataType::Uint)) && !data_type.is_matrix()
}

/// Whether `scalar` is the scalar type of the vector or matrix `other`.
fn is_scalar_of(scalar: DataType, other: DataType) -> bool {
	scalar.is_scalar() && !other.is_scalar() && other.scalar() == Some(scalar)
}

/// The vector a matrix multiplies, of the same size.
fn matrix_vector(matrix: DataType) -> Option<DataType> {
	DataType::vector(DataType::Float, matrix.matrix_size())
}

/// The result of an arithmetic operator `+ - * /`, or `None` if Godot rejects the operands.
fn arithmetic(operator: SyntaxKind, left: DataType, right: DataType) -> Option<DataType> {
	if !is_numeric(left) || !is_numeric(right) {
		return None;
	}
	if left == right {
		return Some(left);
	}
	if is_scalar_of(left, right) {
		return Some(right);
	}
	if is_scalar_of(right, left) {
		return Some(left);
	}

	let is_multiplication = matches!(operator, SyntaxKind::Star | SyntaxKind::StarEq);
	if is_multiplication && left.is_matrix() && matrix_vector(left) == Some(right) {
		return Some(right);
	}
	if is_multiplication && right.is_matrix() && matrix_vector(right) == Some(left) {
		return Some(left);
	}

	None
}

/// The result of `%`, the bitwise operators and shifts: integer operands with any scalar on the right.
fn integer_operation(left: DataType, right: DataType) -> Option<DataType> {
	if !is_integer(left) || !is_integer(right) {
		return None;
	}

	(left == right || is_scalar_of(right, left)).then_some(left)
}

/// The type a binary operator gives for these operands, or `Err(())` when Godot rejects them. Unknown operands give an
/// unknown result.
pub(crate) fn binary(operator: SyntaxKind, left: &Ty, right: &Ty) -> Result<Ty, ()> {
	use SyntaxKind::{
		Amp, AmpAmp, AmpEq, BangEq, Caret, CaretEq, EqEq, Gt, GtEq, Lt, LtEq, Minus, MinusEq, Percent, PercentEq, Pipe,
		PipeEq, PipePipe, Plus, PlusEq, Shl, ShlEq, Shr, ShrEq, Slash, SlashEq, Star, StarEq,
	};

	if left.is_unknown() || right.is_unknown() {
		return Ok(Ty::UNKNOWN);
	}

	if matches!(operator, EqEq | BangEq) {
		let is_valid = left == right && left.maybe_array.is_none();
		return if is_valid {
			Ok(Ty::data(DataType::Bool))
		} else {
			Err(())
		};
	}

	let (Some(left_data), Some(right_data)) = (left.maybe_data(), right.maybe_data()) else {
		return Err(());
	};

	let maybe_result = match operator {
		Lt | LtEq | Gt | GtEq => (left_data == right_data
			&& matches!(left_data, DataType::Int | DataType::Uint | DataType::Float))
		.then_some(DataType::Bool),
		AmpAmp | PipePipe => (left_data == DataType::Bool && right_data == DataType::Bool).then_some(DataType::Bool),
		Plus | Minus | Star | Slash => arithmetic(operator, left_data, right_data),
		PlusEq | MinusEq | SlashEq | StarEq => {
			let is_scalar_on_left = left_data.is_scalar() && !right_data.is_scalar();
			if is_scalar_on_left {
				None
			} else {
				arithmetic(operator, left_data, right_data).filter(|result| *result == left_data)
			}
		}
		Percent | Amp | Pipe | Caret | Shl | Shr | PercentEq | AmpEq | PipeEq | CaretEq | ShlEq | ShrEq => {
			integer_operation(left_data, right_data)
		}
		_ => return Ok(Ty::UNKNOWN),
	};

	maybe_result.map(Ty::data).ok_or(())
}

/// The type a prefix or postfix operator gives, or `Err(())` when Godot rejects the operand.
pub(crate) fn unary(operator: SyntaxKind, operand: &Ty) -> Result<Ty, ()> {
	if operand.is_unknown() {
		return Ok(Ty::UNKNOWN);
	}

	let Some(data_type) = operand.maybe_data() else {
		return Err(());
	};

	let is_valid = match operator {
		SyntaxKind::Bang => data_type == DataType::Bool,
		SyntaxKind::Tilde => is_integer(data_type),
		SyntaxKind::Minus | SyntaxKind::PlusPlus | SyntaxKind::MinusMinus => {
			is_numeric(data_type) && !data_type.is_matrix()
		}
		_ => return Ok(Ty::UNKNOWN),
	};

	if is_valid { Ok(operand.clone()) } else { Err(()) }
}

#[cfg(test)]
#[path = "ty.test.rs"]
mod tests;
