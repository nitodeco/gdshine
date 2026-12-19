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

group_uniforms surface.detail.fine;
uniform float fine_scale = 1.0;
group_uniforms;

struct Shared {
	float value;
};
uniform float Shared;
uniform float levels[2];

void loops() {
	int j = 0;
	for (int i = 0, k = 4; i < k, j < 2; i++, j++) {
	}
	while (j) {
		j--;
	}
	do {
		j++;
	} while (j - 3);
	levels[0] = fine_scale;
	levels[1] += 1.0;
	(j) = 2;
}
