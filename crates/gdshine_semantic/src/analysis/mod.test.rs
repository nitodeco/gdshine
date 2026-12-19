use std::fmt::Write;
use std::fs;

use gdshine_syntax::parse;

use super::{Options, analyze};

fn analysis_report(text: &str, options: Options) -> String {
	let parsed = parse(text);
	assert_eq!(parsed.errors(), [], "test shaders have no syntax errors");

	analyze(&parsed.syntax(), options)
		.iter()
		.fold(String::new(), |mut report, diagnostic| {
			let start = usize::from(diagnostic.range.start());
			let line = text[..start].matches('\n').count() + 1;
			let _ = writeln!(report, "{line}: {:?}: {}", diagnostic.check, diagnostic.message);
			report
		})
}

#[test]
fn analyzes_test_shaders() {
	insta::with_settings!({
		snapshot_path => "__test__/snapshots",
		prepend_module_to_snapshot => false,
	}, {
		insta::glob!("__test__/shaders/*.gdshader", |path| {
			let text = fs::read_to_string(path).expect("test shader is readable");
			insta::assert_snapshot!(analysis_report(&text, Options::default()));
		});
	});
}

#[test]
fn accepts_valid_shader() {
	let text = fs::read_to_string("src/analysis/__test__/shaders/valid.gdshader").expect("test shader is readable");

	assert_eq!(analysis_report(&text, Options::default()), "");
}

#[test]
fn include_files_have_no_shader_type_and_see_every_built_in() {
	let text = "float brightness(vec3 color) { return dot(color, vec3(0.3)) * TIME; }\nvoid fragment() { ALBEDO = vec3(undefined_name); }\n";
	let options = Options {
		is_include: true,
		has_hidden_names: false,
	};

	assert_eq!(analysis_report(text, options), "");
}

#[test]
fn hidden_names_are_not_reported() {
	let text = "shader_type spatial;\nvoid fragment() { ALBEDO = vec3(from_include); }\n";
	let options = Options {
		is_include: false,
		has_hidden_names: true,
	};

	assert_eq!(analysis_report(text, options), "");
}

#[test]
fn empty_shaders_need_no_shader_type() {
	assert_eq!(analysis_report("// nothing yet\n", Options::default()), "");
}

#[test]
fn warns_when_uniforms_exceed_buffer() {
	let text = "shader_type spatial;\nuniform mat4 transforms[1100];\nuniform mat4 more[100];\n";

	assert_eq!(
		analysis_report(text, Options::default()),
		"2: DeviceLimitExceeded: The total size of the uniform buffer for this shader on this device has been exceeded (76800/65536). The shader may not work correctly.\n"
	);
}

#[test]
fn enforces_declarations_precision_constness_and_indexing() {
	let text = "\
shader_type spatial;
group_uniforms;
float global_var = 1.0;
uniform lowp bool flag_u;
uniform float arr[2] : hint_range(0.0, 1.0);
uniform int mode : hint_enum(1, 2);
uniform float rng : hint_range(\"a\", \"b\");
uniform float u = 1.0;
uniform float bad_default = u;
const float BAD_CONST = u;
uniform int idx = 0;
instance uniform float inst : instance_index(idx);
struct S { void bad_void; lowp bool bad_bool; };
sampler2D bad_return() { return 0; }
void bad_param(void x, lowp bool b, highp S s) {}
highp S bad_ret_prec() { return S(); }
void fragment() {
	float x = TIME;
	const float C = x;
	float f = 1.0;
	float y = f[0];
	float z = bad_ret_prec;
	highp S local_s;
}
";
	let report = analysis_report(text, Options::default());
	for expected in [
		"Group needs to be opened before.",
		"Global non-constant variables are not supported.",
		"The precision modifier cannot be used on boolean types.",
		"This hint is not supported for uniform arrays.",
		"Expected a string constant.",
		"Expected a valid numeric expression.",
		"Expected constant expression after '='.",
		"Expected constant expression.",
		"Expected an integer constant.",
		"A 'void' data type is not allowed here.",
		"Invalid function type (samplers are not allowed).",
		"Void type not allowed as argument.",
		"The precision modifier cannot be used on structs.",
		"An object of type 'float' can't be indexed.",
		"Can't use function as identifier: 'bad_ret_prec'.",
	] {
		assert!(report.contains(expected), "missing {expected:?} in:\n{report}");
	}
}

#[test]
fn enforces_varying_stage_sampler_and_instance_limits() {
	let varying_and_stage = "\
shader_type spatial;
varying float v;
varying bool vb;
uniform sampler2D tex_a : filter_nearest;
uniform sampler2D tex_b : filter_linear;
vec4 sample_tex(sampler2D s, vec2 uv) { return texture(s, uv); }
void helper_discard() { discard; }
float helper_dfdx(float x) { return dFdx(x); }
void take_out(out float x) { x = 1.0; }
void vertex() {
	vb = true;
	take_out(v);
	helper_discard();
	float d = helper_dfdx(1.0);
}
void fragment() {
	v = 1.0;
	ALBEDO = (sample_tex(tex_a, UV) + sample_tex(tex_b, UV)).rgb;
}
void light() {
	v = 2.0;
}
";
	let report = analysis_report(varying_and_stage, Options::default());
	for expected in [
		"Varying with 'bool' data type may only be assigned in the 'fragment' function.",
		"Varying 'v' cannot be passed for the 'out' parameter in that context.",
		"'discard' cannot be used here, because 'helper_discard' is called by the 'vertex' processor function",
		"'dFdx' cannot be used here, because 'helper_dfdx' is called by the 'vertex' processor function",
		"Sampler argument 0 of function 'sample_tex' called more than once using textures that differ",
		"Varying may not be assigned in the 'light' function.",
	] {
		assert!(report.contains(expected), "missing {expected:?} in:\n{report}");
	}

	let sky_radiance = "shader_type sky;\nvec4 s(samplerCube c) { return texture(c, vec3(0.0, 1.0, 0.0)); }\nvoid sky() { COLOR = s(RADIANCE).rgb; }\n";
	assert!(analysis_report(sky_radiance, Options::default()).contains("Unable to pass RADIANCE"));

	let canvas_sdf = "shader_type canvas_item;\nfloat h(vec2 p) { return texture_sdf(p); }\nvoid vertex() { float d = h(vec2(0.0)); }\n";
	assert!(analysis_report(canvas_sdf, Options::default()).contains("'texture_sdf' cannot be used here"));

	let mut too_many_instances = String::from("shader_type spatial;\n");
	for i in 0..17 {
		let _ = writeln!(too_many_instances, "instance uniform float u{i};");
	}
	assert!(analysis_report(&too_many_instances, Options::default()).contains("Too many 'instance' uniforms"));

	let mut too_many_varyings = String::from("shader_type spatial;\n");
	for i in 0..8 {
		let _ = writeln!(too_many_varyings, "varying mat4 v{i};");
	}
	assert!(analysis_report(&too_many_varyings, Options::default()).contains("Too many varyings used"));
}
