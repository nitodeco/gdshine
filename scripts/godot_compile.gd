# Compiles shaders with Godot and prints one result line per shader, for comparing gdshine with Godot.
#
# Usage: godot --headless --path <project> --script godot_compile.gd -- <res:// shader paths...>
#
# Godot reports shader errors on stderr. Each shader is wrapped in marker lines on stderr too, so the errors can be
# attributed to the shader that caused them.
extends SceneTree


func _init() -> void:
	for path in OS.get_cmdline_user_args():
		printerr("@@gdshine-begin " + path)
		var shader: Shader = ResourceLoader.load(path, "Shader", ResourceLoader.CACHE_MODE_IGNORE)
		if shader != null:
			RenderingServer.get_shader_parameter_list(shader.get_rid())
		printerr("@@gdshine-end " + path)
	quit()
