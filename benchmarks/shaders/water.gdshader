shader_type spatial;
render_mode blend_mix, depth_draw_always, cull_back, specular_schlick_ggx;

#include "noise.gdshaderinc"

group_uniforms colors;
uniform vec4 shallow_color : source_color = vec4(0.22, 0.66, 0.72, 0.8);
uniform vec4 deep_color : source_color = vec4(0.02, 0.12, 0.25, 1.0);
uniform vec4 foam_color : source_color = vec4(0.95, 0.97, 1.0, 1.0);
uniform float depth_fade_distance : hint_range(0.1, 50.0) = 6.0;

group_uniforms waves;
uniform vec2 wave_direction_a = vec2(1.0, 0.3);
uniform vec2 wave_direction_b = vec2(-0.4, 0.9);
uniform float wave_height : hint_range(0.0, 4.0) = 0.6;
uniform float wave_length : hint_range(0.5, 100.0) = 12.0;
uniform float wave_speed : hint_range(0.0, 10.0) = 1.2;
uniform float steepness : hint_range(0.0, 1.0) = 0.35;

group_uniforms surface;
uniform sampler2D normal_map_a : hint_normal, filter_linear_mipmap, repeat_enable;
uniform sampler2D normal_map_b : hint_normal, filter_linear_mipmap, repeat_enable;
uniform sampler2D depth_texture : hint_depth_texture, filter_nearest;
uniform sampler2D screen_texture : hint_screen_texture, filter_linear_mipmap;
uniform float normal_strength : hint_range(0.0, 2.0) = 0.7;
uniform float refraction_strength : hint_range(0.0, 0.2) = 0.04;
uniform float foam_threshold : hint_range(0.0, 2.0) = 0.4;
group_uniforms;

const float TAU = 6.283185307;

varying vec3 world_position;
varying float crest;

vec3 gerstner_wave(vec2 direction, vec2 position, float time, inout vec3 tangent, inout vec3 binormal) {
	float wave_number = TAU / wave_length;
	float phase_speed = sqrt(9.8 / wave_number) * wave_speed;
	vec2 unit_direction = normalize(direction);
	float phase = wave_number * (dot(unit_direction, position) - phase_speed * time);
	float amplitude = steepness / wave_number;

	tangent += vec3(
			-unit_direction.x * unit_direction.x * steepness * sin(phase),
			unit_direction.x * steepness * cos(phase),
			-unit_direction.x * unit_direction.y * steepness * sin(phase));
	binormal += vec3(
			-unit_direction.x * unit_direction.y * steepness * sin(phase),
			unit_direction.y * steepness * cos(phase),
			-unit_direction.y * unit_direction.y * steepness * sin(phase));

	return vec3(unit_direction.x * amplitude * cos(phase), amplitude * sin(phase), unit_direction.y * amplitude * cos(phase));
}

void vertex() {
	world_position = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	vec3 tangent = vec3(1.0, 0.0, 0.0);
	vec3 binormal = vec3(0.0, 0.0, 1.0);

	vec3 offset = gerstner_wave(wave_direction_a, world_position.xz, TIME, tangent, binormal);
	offset += gerstner_wave(wave_direction_b, world_position.xz, TIME * 0.8, tangent, binormal) * 0.5;
	VERTEX += offset * wave_height;
	crest = clamp(offset.y * wave_height, 0.0, 1.0);

	NORMAL = normalize(cross(binormal, tangent));
	TANGENT = normalize(tangent);
	BINORMAL = normalize(binormal);
}

float linear_depth(float raw_depth, vec2 screen_uv, mat4 inverse_projection) {
	vec4 ndc = vec4(screen_uv * 2.0 - 1.0, raw_depth, 1.0);
	vec4 view = inverse_projection * ndc;
	return -view.z / view.w;
}

void fragment() {
	vec2 flow_a = world_position.xz * 0.05 + TIME * 0.02 * wave_direction_a;
	vec2 flow_b = world_position.xz * 0.08 - TIME * 0.015 * wave_direction_b;
	vec3 normal_a = texture(normal_map_a, flow_a).rgb;
	vec3 normal_b = texture(normal_map_b, flow_b).rgb;
	NORMAL_MAP = mix(normal_a, normal_b, 0.5);
	NORMAL_MAP_DEPTH = normal_strength;

	float scene_depth = linear_depth(texture(depth_texture, SCREEN_UV).r, SCREEN_UV, INV_PROJECTION_MATRIX);
	float surface_depth = linear_depth(FRAGCOORD.z, SCREEN_UV, INV_PROJECTION_MATRIX);
	float water_depth = max(scene_depth - surface_depth, 0.0);
	float depth_blend = clamp(water_depth / depth_fade_distance, 0.0, 1.0);

	vec2 refracted_uv = SCREEN_UV + (NORMAL_MAP.xy - 0.5) * refraction_strength * depth_blend;
	vec3 refracted = textureLod(screen_texture, refracted_uv, 0.0).rgb;

	float foam_noise = fractal_noise(world_position.xz * 0.6 + TIME * 0.1, 4, 2.0, 0.5);
	float shore_foam = 1.0 - smoothstep(0.0, foam_threshold, water_depth);
	float crest_foam = smoothstep(0.55, 0.9, crest + foam_noise * 0.3);
	float foam = clamp(max(shore_foam, crest_foam) * step(0.45, foam_noise), 0.0, 1.0);

	vec3 water = mix(shallow_color.rgb, deep_color.rgb, depth_blend);
	ALBEDO = mix(mix(refracted, water, mix(shallow_color.a, deep_color.a, depth_blend)), foam_color.rgb, foam);
	ROUGHNESS = mix(0.05, 0.6, foam);
	METALLIC = 0.0;
	SPECULAR = 0.5;
}
