shader_type spatial;
shader_type canvas_item;
render_mode unshaded;
stencil_mode read, 1, 2;

struct Empty {
};

struct Material {
	float roughness;
	float roughness;
	sampler2D albedo_map;
	float metallic = 0.5;
	float weights[];
};

struct Light {
	vec3 direction;
	float energy;
};

uniform Light sun;
uniform void nothing;
uniform sampler2D noise_map = 1.0;
uniform mat4 bone_transform : source_color;
instance uniform sampler2D instance_map;
instance uniform mat4 instance_transform;
global uniform float wind_strengths[4];
uniform float fade_distances[];
uniform float exposure : hint_range(0.0);
uniform float gamma : hint_range(0.0, 4.0, 0.1, 0.2);
uniform int blend_mode : hint_enum();
uniform sampler2D detail_map : filter_nearest, filter_linear;
uniform sampler2D screen_map : hint_screen_texture, repeat_enable, repeat_disable;
uniform float hint_range = 1.0;

varying Light light_out;
varying sampler2D map_out;
varying flat bool is_lit;

const sampler2D CONSTANT_MAP = noise_map;
const float[2] FALLOFF[2] = { 1.0, 0.5 };

float sin(float angle) {
	return angle;
}

float[] unsized_result() {
	return float[1](1.0);
}

void blend(out sampler2D target_map, float amounts[], float) {
}

void vertex() {
	fragment();
}

void fragment() {
	sampler2D local_map;
	void nothing_local;
	lowp bool is_visible = true;
	float steps[];
	float negative_steps[-1];
	float fractional_steps[2.0];
	float toggled_steps[true];
	int overflow = 0x100000000;
	int mask = 0xFF;
	Light key_light = Light(vec3(0.0, 1.0, 0.0));
	Light fill_light = Light(vec3(1.0, 0.0, 0.0), 0.5);
	int mode = 2;
	int total = 0;
	for (total = 0; total < 4; total++) {
		switch (mode) {
			case 0:
				total += 1;
				break;
				total += 2;
			case 1:
				continue;
			case 1.5:
				break;
			case 1:
				break;
			default:
				break;
			default:
				total += 3;
		}
	}
	ALBEDO = key_light.direction * fill_light.energy * float(mask + overflow + total);
	return;
}
