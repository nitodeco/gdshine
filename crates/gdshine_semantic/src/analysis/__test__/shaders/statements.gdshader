shader_type spatial;
render_mode unshaded, unshaded, blend_mix, blend_add, bogus;

uniform float range_on_vector : hint_range(0.0, 1.0);
uniform vec3 tint : color_conversion_disabled;
uniform float sampled : filter_linear;
uniform float scales[2] = {1.0, 2.0};
varying int index;

float no_return(float value) {
	if (value > 0.0) {
		value = 1.0;
	}
}

float recursive(float value) {
	return recursive(value);
}

void writes(out float result) {
	result = 1.0;
}

void vertex(float argument) {
	discard;
	continue;
	writes(1.0);
	TIME = 1.0;
	range_on_vector = 2.0;
	float derivative = dFdx(1.0);
	POSITION = vec4(VERTEX, 1.0);
}

void fragment() {
	int selector = 1;
	switch (selector) {
		case 1:
			break;
		case 1:
			break;
	}
	float x = 0.5;
	bool same = x == 0.5;
	vec2 v = vec2(1.0);
	v.xx = vec2(2.0);
	return 1.0;
}

void assignments(float a, float b) {
	(a + 1.0) = 2.0;
	-a = 2.0;
	1.0 = a;
	(true ? a : b) = 3.0;
	a++ = 2.0;
	sin(a) = 2.0;
	vec2(a).x = 1.0;
	vec3 color = vec3(a);
	color.r = b;
	color[1] = b;
}
