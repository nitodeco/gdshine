//! The data types of Godot's shading language.

use std::sync::LazyLock;

use rustc_hash::FxHashMap;

/// A built-in data type. Structs and arrays are described by [`crate::analysis`] on top of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataType {
	Void,
	Bool,
	Bvec2,
	Bvec3,
	Bvec4,
	Int,
	Ivec2,
	Ivec3,
	Ivec4,
	Uint,
	Uvec2,
	Uvec3,
	Uvec4,
	Float,
	Vec2,
	Vec3,
	Vec4,
	Mat2,
	Mat3,
	Mat4,
	Sampler2D,
	Isampler2D,
	Usampler2D,
	Sampler2DArray,
	Isampler2DArray,
	Usampler2DArray,
	Sampler3D,
	Isampler3D,
	Usampler3D,
	SamplerCube,
	SamplerCubeArray,
	SamplerExternal,
}

const NAME_BY_TYPE: &[(DataType, &str)] = &[
	(DataType::Void, "void"),
	(DataType::Bool, "bool"),
	(DataType::Bvec2, "bvec2"),
	(DataType::Bvec3, "bvec3"),
	(DataType::Bvec4, "bvec4"),
	(DataType::Int, "int"),
	(DataType::Ivec2, "ivec2"),
	(DataType::Ivec3, "ivec3"),
	(DataType::Ivec4, "ivec4"),
	(DataType::Uint, "uint"),
	(DataType::Uvec2, "uvec2"),
	(DataType::Uvec3, "uvec3"),
	(DataType::Uvec4, "uvec4"),
	(DataType::Float, "float"),
	(DataType::Vec2, "vec2"),
	(DataType::Vec3, "vec3"),
	(DataType::Vec4, "vec4"),
	(DataType::Mat2, "mat2"),
	(DataType::Mat3, "mat3"),
	(DataType::Mat4, "mat4"),
	(DataType::Sampler2D, "sampler2D"),
	(DataType::Isampler2D, "isampler2D"),
	(DataType::Usampler2D, "usampler2D"),
	(DataType::Sampler2DArray, "sampler2DArray"),
	(DataType::Isampler2DArray, "isampler2DArray"),
	(DataType::Usampler2DArray, "usampler2DArray"),
	(DataType::Sampler3D, "sampler3D"),
	(DataType::Isampler3D, "isampler3D"),
	(DataType::Usampler3D, "usampler3D"),
	(DataType::SamplerCube, "samplerCube"),
	(DataType::SamplerCubeArray, "samplerCubeArray"),
	(DataType::SamplerExternal, "samplerExternalOES"),
];

static TYPE_BY_NAME: LazyLock<FxHashMap<&'static str, DataType>> = LazyLock::new(|| {
	NAME_BY_TYPE
		.iter()
		.map(|(data_type, name)| (*name, *data_type))
		.collect()
});

/// The vector types by scalar type, from one component (the scalar itself) to four.
const VECTORS_BY_SCALAR: &[(DataType, [DataType; 4])] = &[
	(
		DataType::Bool,
		[DataType::Bool, DataType::Bvec2, DataType::Bvec3, DataType::Bvec4],
	),
	(
		DataType::Int,
		[DataType::Int, DataType::Ivec2, DataType::Ivec3, DataType::Ivec4],
	),
	(
		DataType::Uint,
		[DataType::Uint, DataType::Uvec2, DataType::Uvec3, DataType::Uvec4],
	),
	(
		DataType::Float,
		[DataType::Float, DataType::Vec2, DataType::Vec3, DataType::Vec4],
	),
];

impl DataType {
	/// The type a name in source refers to, such as `vec3`.
	#[must_use]
	pub fn from_name(name: &str) -> Option<DataType> {
		TYPE_BY_NAME.get(name).copied()
	}

	#[must_use]
	pub fn name(self) -> &'static str {
		NAME_BY_TYPE
			.iter()
			.find(|(data_type, _)| *data_type == self)
			.map_or("void", |(_, name)| name)
	}

	#[must_use]
	pub fn is_sampler(self) -> bool {
		matches!(
			self,
			DataType::Sampler2D
				| DataType::Isampler2D
				| DataType::Usampler2D
				| DataType::Sampler2DArray
				| DataType::Isampler2DArray
				| DataType::Usampler2DArray
				| DataType::Sampler3D
				| DataType::Isampler3D
				| DataType::Usampler3D
				| DataType::SamplerCube
				| DataType::SamplerCubeArray
				| DataType::SamplerExternal
		)
	}

	#[must_use]
	pub fn is_matrix(self) -> bool {
		matches!(self, DataType::Mat2 | DataType::Mat3 | DataType::Mat4)
	}

	/// The scalar type of a scalar, vector or matrix: `float` for `vec3` and `mat4`.
	#[must_use]
	pub fn scalar(self) -> Option<DataType> {
		match self {
			DataType::Bool | DataType::Bvec2 | DataType::Bvec3 | DataType::Bvec4 => Some(DataType::Bool),
			DataType::Int | DataType::Ivec2 | DataType::Ivec3 | DataType::Ivec4 => Some(DataType::Int),
			DataType::Uint | DataType::Uvec2 | DataType::Uvec3 | DataType::Uvec4 => Some(DataType::Uint),
			DataType::Float
			| DataType::Vec2
			| DataType::Vec3
			| DataType::Vec4
			| DataType::Mat2
			| DataType::Mat3
			| DataType::Mat4 => Some(DataType::Float),
			_ => None,
		}
	}

	/// How many components a scalar or vector has, or 0 for other types.
	#[must_use]
	pub fn component_count(self) -> usize {
		match self {
			DataType::Bool | DataType::Int | DataType::Uint | DataType::Float => 1,
			DataType::Bvec2 | DataType::Ivec2 | DataType::Uvec2 | DataType::Vec2 => 2,
			DataType::Bvec3 | DataType::Ivec3 | DataType::Uvec3 | DataType::Vec3 => 3,
			DataType::Bvec4 | DataType::Ivec4 | DataType::Uvec4 | DataType::Vec4 => 4,
			_ => 0,
		}
	}

	/// The scalar or vector type with `count` components of `scalar`.
	#[must_use]
	pub fn vector(scalar: DataType, count: usize) -> Option<DataType> {
		let (_, vectors) = VECTORS_BY_SCALAR.iter().find(|(candidate, _)| *candidate == scalar)?;
		vectors.get(count.checked_sub(1)?).copied()
	}

	/// The number of columns (and rows) of a matrix.
	#[must_use]
	pub fn matrix_size(self) -> usize {
		match self {
			DataType::Mat2 => 2,
			DataType::Mat3 => 3,
			DataType::Mat4 => 4,
			_ => 0,
		}
	}

	#[must_use]
	pub fn is_scalar(self) -> bool {
		matches!(self, DataType::Bool | DataType::Int | DataType::Uint | DataType::Float)
	}
}

#[cfg(test)]
#[path = "types.test.rs"]
mod tests;
