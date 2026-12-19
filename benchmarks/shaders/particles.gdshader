shader_type particles;
render_mode disable_velocity;

#include "noise.gdshaderinc"

uniform float spawn_radius : hint_range(0.0, 50.0) = 4.0;
uniform float lifetime_variation : hint_range(0.0, 1.0) = 0.3;
uniform vec3 gravity = vec3(0.0, -2.0, 0.0);
uniform float turbulence_strength : hint_range(0.0, 10.0) = 1.5;
uniform float turbulence_scale : hint_range(0.01, 4.0) = 0.4;
uniform float drag : hint_range(0.0, 1.0) = 0.15;
uniform vec4 start_color : source_color = vec4(1.0, 0.7, 0.3, 1.0);
uniform vec4 end_color : source_color = vec4(0.3, 0.1, 0.05, 0.0);
uniform sampler2D size_curve : repeat_disable;

float random_from_seed(inout uint seed) {
	seed = seed * 747796405u + 2891336453u;
	uint word = ((seed >> ((seed >> 28u) + 4u)) ^ seed) * 277803737u;
	return float((word >> 22u) ^ word) / 4294967295.0;
}

vec3 random_in_sphere(inout uint seed) {
	float theta = random_from_seed(seed) * 6.283185307;
	float cosine = random_from_seed(seed) * 2.0 - 1.0;
	float radius = pow(random_from_seed(seed), 1.0 / 3.0);
	float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
	return vec3(sine * cos(theta), cosine, sine * sin(theta)) * radius;
}

vec3 curl_noise(vec3 position) {
	const float EPSILON = 0.01;
	vec2 offset_x = vec2(EPSILON, 0.0);
	float dx = value_noise(position.yz + offset_x) - value_noise(position.yz - offset_x);
	float dy = value_noise(position.zx + offset_x) - value_noise(position.zx - offset_x);
	float dz = value_noise(position.xy + offset_x) - value_noise(position.xy - offset_x);
	return vec3(dy - dz, dz - dx, dx - dy) / (2.0 * EPSILON);
}

void start() {
	uint seed = NUMBER + RANDOM_SEED;
	if (RESTART_POSITION) {
		TRANSFORM = mat4(1.0);
		TRANSFORM[3].xyz = EMISSION_TRANSFORM[3].xyz + random_in_sphere(seed) * spawn_radius;
	}
	if (RESTART_VELOCITY) {
		VELOCITY = normalize(random_in_sphere(seed) + vec3(0.0, 1.0, 0.0)) * (2.0 + random_from_seed(seed));
	}
	CUSTOM.x = 0.0;
	CUSTOM.y = LIFETIME * (1.0 - lifetime_variation * random_from_seed(seed));
	COLOR = start_color;
}

void process() {
	CUSTOM.x += DELTA;
	float age = clamp(CUSTOM.x / CUSTOM.y, 0.0, 1.0);
	if (age >= 1.0) {
		ACTIVE = false;
	}

	vec3 position = TRANSFORM[3].xyz;
	vec3 turbulence = curl_noise(position * turbulence_scale + TIME * 0.1) * turbulence_strength;
	VELOCITY += (gravity + turbulence) * DELTA;
	VELOCITY *= 1.0 - drag * DELTA;

	float size = texture(size_curve, vec2(age, 0.0)).r;
	TRANSFORM[0].xyz = vec3(size, 0.0, 0.0);
	TRANSFORM[1].xyz = vec3(0.0, size, 0.0);
	TRANSFORM[2].xyz = vec3(0.0, 0.0, size);
	COLOR = mix(start_color, end_color, age);
}
