shader_type sky;
render_mode use_half_res_pass, use_quarter_res_pass;

#include "noise.gdshaderinc"

uniform vec3 rayleigh_coefficients = vec3(5.8e-6, 13.5e-6, 33.1e-6);
uniform float mie_coefficient : hint_range(0.0, 1.0e-4) = 2.1e-5;
uniform float mie_direction : hint_range(-0.999, 0.999) = 0.76;
uniform float planet_radius = 6371.0e3;
uniform float atmosphere_radius = 6471.0e3;
uniform float rayleigh_scale_height = 8.0e3;
uniform float mie_scale_height = 1.2e3;
uniform float sun_intensity : hint_range(0.0, 100.0) = 22.0;
uniform float exposure : hint_range(0.0, 16.0) = 1.0;
uniform vec4 ground_color : source_color = vec4(0.1, 0.07, 0.05, 1.0);
uniform sampler2D star_texture : source_color, filter_linear_mipmap;

const int PRIMARY_STEPS = 16;
const int LIGHT_STEPS = 8;
const float PI = 3.14159265;

vec2 ray_sphere_intersection(vec3 origin, vec3 direction, float radius) {
	float b = dot(origin, direction);
	float c = dot(origin, origin) - radius * radius;
	float discriminant = b * b - c;
	if (discriminant < 0.0) {
		return vec2(1.0e5, -1.0e5);
	}
	float root = sqrt(discriminant);
	return vec2(-b - root, -b + root);
}

float rayleigh_phase(float cosine) {
	return 3.0 / (16.0 * PI) * (1.0 + cosine * cosine);
}

float mie_phase(float cosine, float asymmetry) {
	float squared = asymmetry * asymmetry;
	return 3.0 / (8.0 * PI) * ((1.0 - squared) * (1.0 + cosine * cosine))
			/ ((2.0 + squared) * pow(1.0 + squared - 2.0 * asymmetry * cosine, 1.5));
}

vec3 atmosphere(vec3 direction, vec3 origin, vec3 sun) {
	vec2 hit = ray_sphere_intersection(origin, direction, atmosphere_radius);
	if (hit.x > hit.y) {
		return vec3(0.0);
	}
	hit.y = min(hit.y, ray_sphere_intersection(origin, direction, planet_radius).x);
	float step_length = (hit.y - hit.x) / float(PRIMARY_STEPS);

	vec3 rayleigh_total = vec3(0.0);
	vec3 mie_total = vec3(0.0);
	float rayleigh_depth = 0.0;
	float mie_depth = 0.0;
	float time = 0.0;

	for (int primary = 0; primary < PRIMARY_STEPS; primary++) {
		vec3 position = origin + direction * (time + step_length * 0.5);
		float height = length(position) - planet_radius;
		float rayleigh_step = exp(-height / rayleigh_scale_height) * step_length;
		float mie_step = exp(-height / mie_scale_height) * step_length;
		rayleigh_depth += rayleigh_step;
		mie_depth += mie_step;

		float light_length = ray_sphere_intersection(position, sun, atmosphere_radius).y / float(LIGHT_STEPS);
		float light_rayleigh = 0.0;
		float light_mie = 0.0;
		float light_time = 0.0;
		for (int secondary = 0; secondary < LIGHT_STEPS; secondary++) {
			vec3 light_position = position + sun * (light_time + light_length * 0.5);
			float light_height = length(light_position) - planet_radius;
			light_rayleigh += exp(-light_height / rayleigh_scale_height) * light_length;
			light_mie += exp(-light_height / mie_scale_height) * light_length;
			light_time += light_length;
		}

		vec3 attenuation = exp(-(mie_coefficient * (mie_depth + light_mie)
				+ rayleigh_coefficients * (rayleigh_depth + light_rayleigh)));
		rayleigh_total += rayleigh_step * attenuation;
		mie_total += mie_step * attenuation;
		time += step_length;
	}

	float cosine = dot(direction, sun);
	return sun_intensity * (rayleigh_phase(cosine) * rayleigh_coefficients * rayleigh_total
			+ mie_phase(cosine, mie_direction) * mie_coefficient * mie_total);
}

void sky() {
	vec3 origin = vec3(0.0, planet_radius + 1.0, 0.0);
	vec3 sun = LIGHT0_ENABLED ? LIGHT0_DIRECTION : vec3(0.0, 1.0, 0.0);
	vec3 color;

	if (AT_QUARTER_RES_PASS) {
		color = atmosphere(EYEDIR, origin, sun);
	} else if (AT_HALF_RES_PASS) {
		color = QUARTER_RES_COLOR.rgb;
	} else {
		color = HALF_RES_COLOR.rgb;
		float horizon = smoothstep(-0.05, 0.0, EYEDIR.y);
		color = mix(ground_color.rgb * sun_intensity * 0.01, color, horizon);
		float twinkle = value_noise(SKY_COORDS * 400.0 + TIME * 0.5);
		vec3 stars = texture(star_texture, SKY_COORDS).rgb * twinkle * (1.0 - smoothstep(-0.1, 0.2, sun.y));
		color += stars * horizon;
	}

	COLOR = color * exposure;
}
