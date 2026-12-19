// Hash and noise helpers shared by the benchmark shaders.

float hash_2d(vec2 point) {
	vec3 scrambled = fract(vec3(point.xyx) * 0.1031);
	scrambled += dot(scrambled, scrambled.yzx + 33.33);
	return fract((scrambled.x + scrambled.y) * scrambled.z);
}

vec2 hash_2d_to_2d(vec2 point) {
	vec3 scrambled = fract(vec3(point.xyx) * vec3(0.1031, 0.1030, 0.0973));
	scrambled += dot(scrambled, scrambled.yzx + 33.33);
	return fract((scrambled.xx + scrambled.yz) * scrambled.zy);
}

float value_noise(vec2 point) {
	vec2 cell = floor(point);
	vec2 fraction = fract(point);
	vec2 blend = fraction * fraction * (3.0 - 2.0 * fraction);

	float bottom = mix(hash_2d(cell), hash_2d(cell + vec2(1.0, 0.0)), blend.x);
	float top = mix(hash_2d(cell + vec2(0.0, 1.0)), hash_2d(cell + vec2(1.0, 1.0)), blend.x);
	return mix(bottom, top, blend.y);
}

float fractal_noise(vec2 point, int octaves, float lacunarity, float gain) {
	float total = 0.0;
	float amplitude = 0.5;
	float frequency = 1.0;
	for (int octave = 0; octave < octaves; octave++) {
		total += amplitude * value_noise(point * frequency);
		frequency *= lacunarity;
		amplitude *= gain;
	}
	return total;
}

float voronoi_distance(vec2 point, float jitter) {
	vec2 cell = floor(point);
	vec2 fraction = fract(point);
	float closest = 8.0;
	for (int y = -1; y <= 1; y++) {
		for (int x = -1; x <= 1; x++) {
			vec2 neighbour = vec2(float(x), float(y));
			vec2 feature = neighbour + hash_2d_to_2d(cell + neighbour) * jitter;
			closest = min(closest, length(feature - fraction));
		}
	}
	return closest;
}
