shader_type spatial;
render_mode cull_back, diffuse_burley, specular_schlick_ggx;

#include "noise.gdshaderinc"

uniform sampler2D height_map : hint_default_black, filter_linear, repeat_disable;
uniform sampler2D splat_map : hint_default_white, filter_linear;
uniform sampler2DArray albedo_layers : source_color, filter_linear_mipmap_anisotropic, repeat_enable;
uniform sampler2DArray normal_layers : hint_normal, filter_linear_mipmap_anisotropic, repeat_enable;
uniform float height_scale : hint_range(0.0, 500.0) = 120.0;
uniform float layer_scales[4] = {0.25, 0.1, 0.05, 0.5};
uniform float blend_sharpness : hint_range(1.0, 32.0) = 8.0;
uniform float slope_start : hint_range(0.0, 1.0) = 0.6;
uniform float slope_end : hint_range(0.0, 1.0) = 0.8;
uniform float snow_height : hint_range(0.0, 500.0) = 90.0;
uniform vec4 snow_tint : source_color = vec4(0.92, 0.95, 1.0, 1.0);
instance uniform float wetness : hint_range(0.0, 1.0) = 0.0;
global uniform vec3 sun_direction;

struct Layer {
	vec3 albedo;
	vec3 normal;
	float height;
};

varying vec3 world_normal;
varying float world_height;

float sample_height(vec2 uv) {
	return texture(height_map, uv).r * height_scale;
}

vec3 normal_from_heights(vec2 uv, vec2 texel) {
	float left = sample_height(uv - vec2(texel.x, 0.0));
	float right = sample_height(uv + vec2(texel.x, 0.0));
	float down = sample_height(uv - vec2(0.0, texel.y));
	float up = sample_height(uv + vec2(0.0, texel.y));
	return normalize(vec3(left - right, 2.0, down - up));
}

void vertex() {
	vec2 texel = 1.0 / vec2(textureSize(height_map, 0));
	VERTEX.y = sample_height(UV);
	NORMAL = normal_from_heights(UV, texel);
	world_normal = (MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz;
	world_height = (MODEL_MATRIX * vec4(VERTEX, 1.0)).y;
}

Layer sample_layer(int index, vec2 world_uv) {
	vec3 uvw = vec3(world_uv * layer_scales[index], float(index));
	Layer layer;
	layer.albedo = texture(albedo_layers, uvw).rgb;
	layer.normal = texture(normal_layers, uvw).rgb;
	layer.height = texture(albedo_layers, uvw).a;
	return layer;
}

vec4 height_blend_weights(vec4 weights, vec4 heights) {
	vec4 combined = weights * pow(heights + 0.001, vec4(blend_sharpness));
	float total = combined.x + combined.y + combined.z + combined.w;
	return total > 0.0 ? combined / total : vec4(1.0, 0.0, 0.0, 0.0);
}

void fragment() {
	vec2 world_uv = (INV_VIEW_MATRIX * vec4(VERTEX, 1.0)).xz;
	vec4 weights = texture(splat_map, UV);

	Layer layers[4];
	vec4 heights;
	for (int index = 0; index < 4; index++) {
		layers[index] = sample_layer(index, world_uv);
		heights[index] = layers[index].height;
	}
	vec4 blend = height_blend_weights(weights, heights);

	vec3 albedo = vec3(0.0);
	vec3 normal = vec3(0.0);
	for (int index = 0; index < 4; index++) {
		albedo += layers[index].albedo * blend[index];
		normal += layers[index].normal * blend[index];
	}

	float slope = 1.0 - clamp(dot(normalize(world_normal), vec3(0.0, 1.0, 0.0)), 0.0, 1.0);
	float rock = smoothstep(slope_start, slope_end, slope);
	albedo = mix(albedo, layers[1].albedo, rock);

	float snow_noise = fractal_noise(world_uv * 0.02, 5, 2.0, 0.5) * 20.0;
	float snow = smoothstep(snow_height - 10.0, snow_height + 10.0, world_height + snow_noise) * (1.0 - rock);

	switch (int(wetness * 3.0)) {
		case 0:
			ROUGHNESS = 0.9;
			break;
		case 1:
			ROUGHNESS = 0.6;
			albedo *= 0.85;
			break;
		default:
			ROUGHNESS = 0.25;
			albedo *= 0.7;
			break;
	}

	ALBEDO = mix(albedo, snow_tint.rgb, snow);
	NORMAL_MAP = normalize(normal);
	METALLIC = 0.0;
	if (dot(sun_direction, vec3(0.0, 1.0, 0.0)) < 0.0) {
		ALBEDO *= 0.5;
	}
}
