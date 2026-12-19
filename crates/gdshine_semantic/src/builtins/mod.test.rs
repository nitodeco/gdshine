use super::*;

#[test]
fn has_every_shader_type() {
	let names: Vec<&str> = SHADER_TYPES.iter().map(|shader_type| shader_type.name).collect();

	assert_eq!(
		names,
		["spatial", "canvas_item", "particles", "sky", "fog", "texture_blit"]
	);
}

#[test]
fn describes_stages_and_variables() {
	let spatial = ShaderTypeInfo::find("spatial").expect("spatial exists");
	let fragment = spatial.stage("fragment").expect("fragment exists");

	assert!(fragment.is_main && fragment.can_discard);
	assert_eq!(
		fragment.variable("ALBEDO").map(|variable| variable.is_constant),
		Some(false)
	);
	assert_eq!(fragment.variable("UV").map(|variable| variable.is_constant), Some(true));
	assert!(
		spatial
			.stage(GLOBAL_STAGE)
			.and_then(|stage| stage.variable("TIME"))
			.is_some()
	);
	assert!(
		spatial
			.stage(CONSTANTS_STAGE)
			.and_then(|stage| stage.variable("PI"))
			.is_some()
	);
}

#[test]
fn matches_render_modes() {
	let spatial = ShaderTypeInfo::find("spatial").expect("spatial exists");

	assert!(spatial.has_mode("blend_mix", false));
	assert!(spatial.has_mode("unshaded", false));
	assert!(!spatial.has_mode("blend_nothing", false));
	assert!(spatial.has_mode("compare_less", true));
}

#[test]
fn finds_function_overloads() {
	assert!(builtin_function_overloads("texture").count() > 5);
	assert!(is_builtin_function("smoothstep"));
	assert!(!is_builtin_function("length_of"));
	assert_eq!(out_arguments("modf"), [1]);
}
