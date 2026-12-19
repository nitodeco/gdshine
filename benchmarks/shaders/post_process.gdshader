shader_type canvas_item;

uniform sampler2D screen_texture : hint_screen_texture, repeat_disable, filter_linear_mipmap;
uniform float brightness : hint_range(0.0, 2.0) = 1.0;
uniform float contrast : hint_range(0.0, 2.0) = 1.1;
uniform float saturation : hint_range(0.0, 2.0) = 1.05;
uniform float vignette_strength : hint_range(0.0, 1.0) = 0.35;
uniform float chromatic_aberration : hint_range(0.0, 0.01) = 0.002;
uniform float grain_amount : hint_range(0.0, 0.2) = 0.03;
uniform int tonemapper : hint_enum("Linear", "Reinhard", "ACES") = 2;
uniform vec4 shadow_tint : source_color = vec4(0.0, 0.02, 0.05, 1.0);
uniform vec4 highlight_tint : source_color = vec4(0.05, 0.03, 0.0, 1.0);

const vec3 LUMINANCE_WEIGHTS = vec3(0.2126, 0.7152, 0.0722);
const float KERNEL[5] = float[](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);

vec3 aces(vec3 color) {
	const float A = 2.51;
	const float B = 0.03;
	const float C = 2.43;
	const float D = 0.59;
	const float ACES_E = 0.14;
	return clamp((color * (A * color + B)) / (color * (C * color + D) + ACES_E), 0.0, 1.0);
}

vec3 tonemap(vec3 color) {
	switch (tonemapper) {
		case 1:
			return color / (color + vec3(1.0));
		case 2:
			return aces(color);
		default:
			return clamp(color, 0.0, 1.0);
	}
}

vec3 blur(vec2 uv, vec2 direction, vec2 pixel_size) {
	vec3 total = texture(screen_texture, uv).rgb * KERNEL[0];
	for (int tap = 1; tap < 5; tap++) {
		vec2 offset = direction * pixel_size * float(tap);
		total += texture(screen_texture, uv + offset).rgb * KERNEL[tap];
		total += texture(screen_texture, uv - offset).rgb * KERNEL[tap];
	}
	return total;
}

float film_grain(vec2 uv, float time) {
	uint seed = uint(uv.x * 4096.0) * 1973u + uint(uv.y * 4096.0) * 9277u + uint(time * 60.0) * 26699u;
	seed = (seed ^ 61u) ^ (seed >> 16u);
	seed *= 9u;
	seed = seed ^ (seed >> 4u);
	seed *= 0x27d4eb2du;
	seed = seed ^ (seed >> 15u);
	return float(seed) / 4294967295.0 - 0.5;
}

void fragment() {
	vec2 centered = SCREEN_UV - 0.5;
	float distance_squared = dot(centered, centered);

	vec3 color;
	color.r = texture(screen_texture, SCREEN_UV + centered * chromatic_aberration).r;
	color.g = texture(screen_texture, SCREEN_UV).g;
	color.b = texture(screen_texture, SCREEN_UV - centered * chromatic_aberration).b;

	vec3 bloom = blur(SCREEN_UV, vec2(1.0, 0.0), SCREEN_PIXEL_SIZE) + blur(SCREEN_UV, vec2(0.0, 1.0), SCREEN_PIXEL_SIZE);
	color += max(bloom * 0.5 - 0.8, vec3(0.0));

	color *= brightness;
	color = (color - 0.5) * contrast + 0.5;
	float luminance = dot(color, LUMINANCE_WEIGHTS);
	color = mix(vec3(luminance), color, saturation);
	color += mix(shadow_tint.rgb, highlight_tint.rgb, smoothstep(0.0, 1.0, luminance));

	color = tonemap(max(color, vec3(0.0)));
	color *= 1.0 - vignette_strength * smoothstep(0.1, 0.5, distance_squared);
	color += film_grain(SCREEN_UV, TIME) * grain_amount;

	COLOR = vec4(color, 1.0);
}
