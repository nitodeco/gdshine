shader_type spatial;

#include "shared.gdshaderinc"

uniform float used_by_include = 1.0;

void fragment() {
	ALBEDO = vec3(0.5);
}
