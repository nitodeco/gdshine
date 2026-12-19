shader_type spatial;

float clamp_height(float height) {
	return clamp(height, 0.0, 1.0);
	height *= 2.0;
}

float pick(int index) {
	switch (index) {
		case 0:
			return 1.0;
			break;
		default:
			return 0.0;
	}
	return 0.5;
}

float variant() {
#ifdef FAST
	return 0.0;
#endif
	return 1.0;
}

void fragment() {
	for (int i = 0; i < 4; i++) {
		if (i == 2) {
			continue;
			ALPHA = 0.5;
		}
	}
	if (UV.x > 0.5) {
		discard;
	}
	ALBEDO = vec3(clamp_height(UV.y), pick(1), variant());
}
