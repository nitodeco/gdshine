shader_type spatial;

uniform bool enabled;
const float STEPS[3] = {
	0.25,
	0.5,
	1.0
};

void vertex() {
}

void light()
{
}

float quantize(float value)
{
	if (value < 0.0)
	{
	}
	else if (value > 1.0)
	{
		return 1.0;
	}
	else
	{
		value *= 0.5;
	}
	do
	{
		value += 0.1;
	}
	while (value < 0.2);
	if (enabled) // only when asked
	{
		value = floor(value * 4.0) / 4.0;
	}
	return value;
}

void fragment() {
	float total = 0.0;
	for (int row = 0; row < 3; row++)
		for (int column = 0; column < 3; column++)
			if (row == column)
				continue;
			else
				total += STEPS[row];
	if (enabled)
		if (total > 1.0)
			discard;
		else
			total = 1.0;
	while (total > 4.0)
		for (int index = 0; index < 2; index++) {
			total -= 1.0;
		}
	if (enabled) for (int index = 0; index < 2; index++) {
		total += quantize(total);
	}
	if (total > 2.0) total = 2.0;
	else
	{
		total = 0.0;
	}
	ALBEDO = vec3(total);
}
