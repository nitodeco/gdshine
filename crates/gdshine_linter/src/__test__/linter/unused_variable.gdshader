shader_type spatial;

#define SAMPLE(name) texture(albedo, name)

uniform sampler2D albedo;

void fragment() {
	float unused = 1.0;
	float _ignored = 2.0;
	vec2 coordinates = UV;
	vec4 color = SAMPLE(coordinates);
	float written;
	written = 3.0;
	for (int i = 0; i < 2; i++) {
		float inner = 0.0;
	}
	{
		float scoped = 1.0;
	}
	float scoped = 2.0;
	ALBEDO = color.rgb * scoped;
	float shadowed = 1.0;
	{
		float shadowed = 2.0;
		ALBEDO.r = shadowed;
	}
	float outer = 1.0;
	{
		float outer = outer;
	}
}
