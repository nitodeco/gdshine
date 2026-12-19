shader_type spatial;

#define ignored_macro 1 // gdshine-ignore
#define reported_macro 1 // not a suppression

void fragment() {
	// gdshine-ignore
	float first = 1.0 / 0.0;
	float second = 1.0 / 0.0; // gdshine-ignore: division-by-zero
	// gdshine-ignore: unused-variable
	float third = 1.0 / 0.0;
	// gdshine-ignored
	float fourth = 1.0 / 0.0;
	float fifth = 1.0
		/ 0.0; // gdshine-ignore
	// gdshine-ignore: division-by-zero -- measuring what the driver does
	float sixth = 1.0 / 0.0;
	float seventh = 1.0 / 0.0; /* gdshine-ignore */
	float eighth = 1.0 / 0.0; // gdshine-ignore -- same here
	ALBEDO = vec3(first, second, third + fourth);
	ALBEDO *= fifth + sixth + seventh + eighth;
}
