shader_type spatial;
render_mode blend_mix, cull_back, unshaded;
stencil_mode read, compare_greater, 128;

group_uniforms surface.detail;
uniform vec4 base_color : source_color = vec4(0.8, 0.6, 0.4, 1.0);
uniform float roughness : hint_range(0.0, 1.0, 0.01) = 0.5;
uniform int quality : hint_enum("Low", "High") = 1;
uniform sampler2D albedo_texture : source_color, filter_linear_mipmap, repeat_enable;
uniform mediump float weights[4];
global uniform vec3 wind_direction;
instance uniform float instance_seed : instance_index(2);
group_uniforms;

varying flat int cell_index;
varying smooth highp vec3 world_position;

const float TAU = 6.283185307;
const int OCTAVES = 4, MAX_STEPS = 64;

struct Layer {
	vec3 color;
	highp float heights[2], weight;
};

float sum(const in float values[4], out float largest, inout int count) {
	return values[0] + values[1] + values[2] + values[3];
}

void vertex() {}
