// A shader that only exists to test comments.
shader_type canvas_item;

/**
   * Shown in the inspector.
     * Second line.
 */
uniform float speed = 1.0; // Units per second.
uniform float offset = 0.0;
// Applied last.
uniform float scale = 1.0;
void fragment() {
		// Leading comment in a block.
	COLOR.rgb = vec3(speed /* inline */ * scale);


	// Comment before the closing brace.
}
void light() {
	// Only a comment.
}
