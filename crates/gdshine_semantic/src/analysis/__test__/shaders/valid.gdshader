shader_type canvas_item;
render_mode blend_mix, unshaded;

uniform sampler2D noise : filter_linear_mipmap, repeat_enable;
uniform vec4 tint : source_color = vec4(1.0);
uniform int mode : hint_enum("Off", "On") = 0;
uniform float amount : hint_range(0.0, 1.0) = 1;

const int SAMPLES = 4;
const float WEIGHTS[SAMPLES] = {0.1, 0.2, 0.3, 0.4};

struct Sample {
	vec2 offset;
	float weight;
};

float weight_at(int index) {
	return WEIGHTS[index];
}

vec4 blur(sampler2D source, vec2 uv) {
	vec4 total = vec4(0.0);
	for (int i = 0; i < SAMPLES; i++) {
		Sample current = Sample(vec2(float(i) * 0.01), weight_at(i));
		total += texture(source, uv + current.offset) * current.weight;
	}
	return total;
}

void fragment() {
	vec4 color = blur(noise, UV) * tint;
	color.rgb = mix(color.rgb, vec3(1.0), amount);
	float fractional;
	float whole = modf(1.5, fractional);
	mat2 rotation = mat2(vec2(cos(TIME), -sin(TIME)), vec2(sin(TIME), cos(TIME)));
	vec2 turned = rotation * UV;
	turned *= rotation;
	uint mask = 1u << 2u;
	if (mode == 1 && turned.x > 0.5) {
		discard;
	}
	COLOR = color * float(mask);
}
