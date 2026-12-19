shader_type canvas_item;

void fragment() {
	float total = 0.0;
	vec2 offsets[3] = {vec2(0.0), vec2(1.0, 0.0), vec2(0.0, 1.0)};
	float[2] pair = float[](1.0, 2.0);
	Layer layer;

	for (int index = 0; index < 3; index++) {
		if (index == 1) {
			continue;
		} else if (total > 2.0) {
			break;
		} else {
			total += offsets[index].x;
		}
	}

	for (;;) {
		break;
	}

	while (total < 10.0) total *= 2.0;

	do {
		total -= 1.0;
	} while (total > 5.0);

	switch (int(total)) {
		case 0:
		case 1:
			COLOR = vec4(1.0);
			break;
		default:
			discard;
	}

	if (total < 0.0) return;
	;
}
