shader_type spatial;

void vertex() {
	vec3 position = VERTEX;
	position = position;
	position.xy = position.xy;
	position.x = position.y;
	VERTEX = position;
}

void fragment() {
	NORMAL = NORMAL;
	ALBEDO.rgb = ALBEDO.rgb;
}
