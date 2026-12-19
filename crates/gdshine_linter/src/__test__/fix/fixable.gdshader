shader_type spatial;

uniform float strength;

float scaled(float value) {
	float unused = value * 2.0;
	float chained = sin(value);
	float user = chained;
	float fractional;
	float kept = modf(value, fractional);
	return value;
	value = 1.0;
	value += 2.0;
}

void fragment() {
	vec3 color = vec3(scaled(strength));
	color = color;
	float first = 1.0, second = 2.0;
	for (int index = 0; index < 2; index++) {
		continue;
		color *= 2.0;
	}
	ALBEDO = color; // keep this comment
	switch (int(strength)) {
		case 0:
			break;
			color = vec3(0.0);
		default:
			break;
	}
}
