shader_type spatial;

uniform float strength;
const int COUNT = 3;
const float PI = 3.14;

float helper(float value) {
	return value * missing;
}

void fragment() {
	float strength = 1.0;
	float local = undefined_call(1.0);
	ALBEDO = vec3(helper(local));
}

void vertex() {
	float a = 1.0;
	{
		float a = 2.0;
	}
	float a = 3.0;
	float screen = SCREEN_TEXTURE;
}
