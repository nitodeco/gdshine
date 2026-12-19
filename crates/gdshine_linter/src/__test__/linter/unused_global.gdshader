shader_type spatial;

#define TINT_STRENGTH tint_amount

uniform vec4 tint : source_color;
uniform float tint_amount = 0.5;
uniform sampler2D unused_texture;
varying vec3 world_normal;
varying float unused_height;
const float SCALE = 2.0;
const int UNUSED_COUNT = 4;

struct Layer {
	float weight;
};

struct UnusedLayer {
	float weight;
};

float helper(Layer layer) {
	return layer.weight * SCALE;
}

float unused_helper() {
	return 1.0;
}

void vertex() {
	world_normal = NORMAL;
}

void fragment() {
	Layer layer = Layer(TINT_STRENGTH);
	ALBEDO = tint.rgb * helper(layer) + world_normal;
}

void light() {
	DIFFUSE_LIGHT += ATTENUATION * LIGHT_COLOR;
}
