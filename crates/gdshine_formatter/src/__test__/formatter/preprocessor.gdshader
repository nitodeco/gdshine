shader_type spatial;
#include "res://shaders/noise.gdshaderinc"
  #define LAYERS 3
void fragment() {
	float total = 0.0;
	#ifdef USE_DETAIL
	total += 1.0;
	#endif
	ALBEDO = vec3(total / float(LAYERS));
}
