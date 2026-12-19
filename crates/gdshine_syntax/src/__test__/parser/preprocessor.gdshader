// Shared helpers for every pass.
#include "res://shaders/common.gdshaderinc"
#define SAMPLES 8
#define SQUARE(x) \
	((x) * (x))

shader_type spatial;

/* Each sample is weighted
   by its distance. */
void fragment() {
#ifdef USE_FOG
	float fog = SQUARE(FRAGCOORD.z);
#else
	float fog = 0.0;
#endif
	ALBEDO = vec3(fog) / float(SAMPLES);
}
