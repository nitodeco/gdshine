shader_type canvas_item;

void fragment() {
	float a = sqrt(-1.0);
	float b = log(0.0);
	float c = inversesqrt(0.0);
	float d = pow(-2.0, 0.5);
	float e = acos(1.5);
	float f = asin(-2.0);
	float g = log2(-4.0);
	float h = acosh(0.5);
	float i = atanh(1.0);
	float fine = sqrt(4.0) + log(1.0) + acos(1.0) + pow(2.0, 0.5);
	COLOR = vec4(a + b + c + d, e + f + g, h + i, fine);
}
