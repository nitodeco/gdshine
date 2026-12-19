shader_type spatial;
render_mode cull_disabled;

uniform vec4 tint : source_color = vec4(1.0);
uniform float threshold : hint_range(0.0, 1.0) = 0.5;

varying float height;

float remap(float value, float low, float high) {
	if (high == low) {
		return 0.0;
	}
	return (value - low) / (high - low);
}

void vertex() {
	height = VERTEX.y;
}

void fragment() {
	float mask = smoothstep(threshold - 0.1, threshold + 0.1, remap(height, -1.0, 1.0));
	float total = 0.0;
	for (int i = 0; i < 3; i++) {
		total += sqrt(float(i));
	}
	ALBEDO = tint.rgb * mask + vec3(total * pow(2.0, -1.0));
}
