use gdshine_syntax::SyntaxKind;

use super::{Literal, Ty, binary, unary};
use crate::types::DataType;

fn data(data_type: DataType) -> Ty {
	Ty::data(data_type)
}

#[test]
fn arithmetic_needs_matching_types() {
	assert_eq!(
		binary(SyntaxKind::Plus, &data(DataType::Float), &data(DataType::Float)),
		Ok(data(DataType::Float))
	);
	assert_eq!(
		binary(SyntaxKind::Plus, &data(DataType::Float), &data(DataType::Int)),
		Err(())
	);
	assert_eq!(
		binary(SyntaxKind::Star, &data(DataType::Float), &data(DataType::Vec3)),
		Ok(data(DataType::Vec3))
	);
	assert_eq!(
		binary(SyntaxKind::Star, &data(DataType::Mat3), &data(DataType::Vec3)),
		Ok(data(DataType::Vec3))
	);
	assert_eq!(
		binary(SyntaxKind::Plus, &data(DataType::Mat3), &data(DataType::Vec3)),
		Err(())
	);
}

#[test]
fn compound_assignment_keeps_scalar_on_right() {
	assert_eq!(
		binary(SyntaxKind::StarEq, &data(DataType::Vec2), &data(DataType::Float)),
		Ok(data(DataType::Vec2))
	);
	assert_eq!(
		binary(SyntaxKind::StarEq, &data(DataType::Float), &data(DataType::Vec2)),
		Err(())
	);
	assert_eq!(
		binary(SyntaxKind::StarEq, &data(DataType::Vec2), &data(DataType::Mat2)),
		Ok(data(DataType::Vec2))
	);
	assert_eq!(
		binary(SyntaxKind::StarEq, &data(DataType::Mat2), &data(DataType::Float)),
		Ok(data(DataType::Mat2))
	);
}

#[test]
fn integer_operators_take_scalar_on_right() {
	assert_eq!(
		binary(SyntaxKind::Percent, &data(DataType::Ivec2), &data(DataType::Int)),
		Ok(data(DataType::Ivec2))
	);
	assert_eq!(
		binary(SyntaxKind::Percent, &data(DataType::Int), &data(DataType::Ivec2)),
		Err(())
	);
	assert_eq!(
		binary(SyntaxKind::Shl, &data(DataType::Int), &data(DataType::Uint)),
		Err(())
	);
}

#[test]
fn unknown_operands_never_fail() {
	assert_eq!(
		binary(SyntaxKind::Plus, &Ty::UNKNOWN, &data(DataType::Int)),
		Ok(Ty::UNKNOWN)
	);
	assert_eq!(unary(SyntaxKind::Bang, &Ty::UNKNOWN), Ok(Ty::UNKNOWN));
}

#[test]
fn negation_excludes_matrices_and_booleans() {
	assert_eq!(
		unary(SyntaxKind::Minus, &data(DataType::Vec3)),
		Ok(data(DataType::Vec3))
	);
	assert_eq!(unary(SyntaxKind::Minus, &data(DataType::Mat3)), Err(()));
	assert_eq!(unary(SyntaxKind::Minus, &data(DataType::Bool)), Err(()));
}

#[test]
fn literals_convert_like_godot() {
	assert!(Literal::Int(1).converts_to(DataType::Float));
	assert!(Literal::Int(1).converts_to(DataType::Uint));
	assert!(!Literal::Int(-1).converts_to(DataType::Uint));
	assert!(!Literal::Float(1.0).converts_to(DataType::Int));
	assert!(!Literal::Bool(true).converts_to(DataType::Float));
}
