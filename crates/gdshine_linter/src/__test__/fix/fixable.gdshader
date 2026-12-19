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
	if (strength > 0.5) color = color;
	ROUGHNESS = 0.5;
	if (strength > 0.5) color = color; else color = color;
	while (strength > 2.0) color = color;
	float third = 1.0; float fourth = third; // keep this one too
	if (strength > 1.0) {
		discard; color = vec3(1.0); // and this
	}
	switch (int(strength)) {
		case 0:
			break;
			color = vec3(0.0);
		default:
			break;
	}
}
