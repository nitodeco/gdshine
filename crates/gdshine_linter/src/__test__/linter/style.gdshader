shader_type spatial;
render_mode unshaded;

#define max_steps 8
#define USE_FOG

const float goldenRatio = 1.618;
const int SIZE = 2;

uniform float Strength;
uniform vec3 colors[SIZE];
uniform sampler2D SCREEN_TEXTURE : hint_screen_texture;

struct Ray {
	vec3 Origin;
	vec3 direction;
};

void vertex() {
	VERTEX *= Strength;
}

varying float fadeAmount;

float computeHDRValue(float inputValue) {
	const float limit = 4.0;
	float scaledValue = inputValue * goldenRatio * colors[0].x;
	return min(scaledValue, limit);
}

void fragment() {
	Ray ray = Ray(vec3(0.0), vec3(0.0, 0.0, 1.0));
	ALBEDO = vec3(computeHDRValue(fadeAmount) + ray.Origin.x + float(max_steps)) + texture(SCREEN_TEXTURE, SCREEN_UV).rgb;
}
