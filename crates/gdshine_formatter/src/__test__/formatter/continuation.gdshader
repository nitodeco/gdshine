shader_type spatial;

void fragment() {
    vec2 st = vec2(
        atan(NORMAL.x, NORMAL.z),
        acos(NORMAL.y));
    float weight = st.x > 0.5
        ? st.y
        : 1.0 - st.y;
    float list[3] = { 1.0,2.0 , 3.0 };
    switch (int(weight)) {
    case 0:
    ALBEDO = vec3(-weight); break;
    default: {
    ALBEDO = vec3(!true ? 1.0 : 0.0);
    }
    }
    do weight -= 1.0; while (weight > 0.0);
    int bits = ~(1 << 2) & 0xFFu;
    weight = list[1]++ + -list[2];
}

void light() {
	vec2 corner = vec2(
		LIGHT.x,
		LIGHT.y
	);
	if (corner.x > 0.0) {
		DIFFUSE_LIGHT = vec3(1.0);
	} else
#ifdef USE_RIM
	if (corner.y > 0.0) {
		DIFFUSE_LIGHT = vec3(0.5);
	}
#endif
	SPECULAR_LIGHT = vec3(0.0);
}
