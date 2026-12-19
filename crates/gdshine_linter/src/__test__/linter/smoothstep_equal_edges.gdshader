shader_type spatial;

uniform float edge = 0.5;

void fragment() {
	float hard = smoothstep(edge, edge, UV.x);
	float literal = smoothstep(0.3, 0.3, UV.y);
	float soft = smoothstep(edge, edge + 0.1, UV.x);
	ALBEDO = vec3(hard, literal, soft);
}
