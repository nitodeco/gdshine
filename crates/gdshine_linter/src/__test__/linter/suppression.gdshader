shader_type spatial;

void fragment() {
	// gdshine-ignore
	float first = 1.0 / 0.0;
	float second = 1.0 / 0.0; // gdshine-ignore: division-by-zero
	// gdshine-ignore: unused-variable
	float third = 1.0 / 0.0;
	// gdshine-ignored
	float fourth = 1.0 / 0.0;
	ALBEDO = vec3(first, second, third + fourth);
}
