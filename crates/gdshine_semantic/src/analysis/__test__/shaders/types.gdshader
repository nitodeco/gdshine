shader_type spatial;

struct Light {
	vec3 color;
	float energy;
};

void fragment() {
	float whole = 1;
	float sum = whole + 1;
	vec3 color = vec3(1.0) * 2.0;
	vec2 bad = vec2(1.0, 2.0, 3.0);
	bool flag = 1 < 2.0;
	int bits = 2 % ivec2(1).x;
	mat3 basis = -mat3(1.0);
	float pick = flag ? 1.0 : 0;
	Light light = Light(vec3(1.0), 1);
	float energy = light.power;
	float swizzled = color.xq;
	vec2 wide = color.xyzw.xy;
	float array[2] = {1.0, 2.0, 3.0};
	float element = array[2];
	float component = color[3];
	int length = array.length();
	float max_int = max(1, 2);
	if (1) {
	}
	ALBEDO = color;
}
