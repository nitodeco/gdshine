shader_type spatial;

void fragment() {
	float value = 1.0 + 2.0 * 3.0 - 4.0 / 5.0 % 6.0;
	bool flag = a < b && c >= d || !e == f != g;
	int bits = 1 << 2 | 3 & ~4 ^ 5 >> 1;
	value = other = 2.0;
	value += -value * +value;
	float picked = flag ? 1.0 : other > 0.0 ? 2.0 : 3.0;
	vec3 color = texture(albedo_texture, UV).rgb * base_color.rgb;
	color.xy = items[index++].position.zx;
	--counter;
	float length_of_array = values.length();
	uint mask = 0xFFu + 3u;
	float precise = 1.5e-3 + .5 + 2.;
}
