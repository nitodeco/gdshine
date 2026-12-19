use super::DataType;

#[test]
fn names_round_trip() {
	for name in ["vec3", "mat4", "samplerExternalOES", "uvec2", "bool"] {
		assert_eq!(DataType::from_name(name).map(DataType::name), Some(name));
	}
}

#[test]
fn describes_vectors() {
	assert_eq!(DataType::Ivec3.scalar(), Some(DataType::Int));
	assert_eq!(DataType::Ivec3.component_count(), 3);
	assert_eq!(DataType::vector(DataType::Float, 4), Some(DataType::Vec4));
	assert_eq!(DataType::vector(DataType::Uint, 1), Some(DataType::Uint));
	assert_eq!(DataType::Mat3.scalar(), Some(DataType::Float));
	assert!(DataType::SamplerCube.is_sampler());
}
