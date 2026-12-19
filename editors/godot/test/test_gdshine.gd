extends SceneTree
## Tests the add-on's gdshine runner. Run with `godot --headless --path editors/godot --script test/test_gdshine.gd`
## after putting a gdshine binary in `addons/gdshine/bin/<platform>/` or on the PATH.

const Gdshine := preload("res://addons/gdshine/gdshine.gd")

var _failures := 0


func _init() -> void:
	_test_formats_code()
	_test_reports_syntax_errors_when_formatting()
	_test_checks_shaders()
	_test_parses_windows_paths()
	quit(1 if _failures > 0 else 0)


func _expect(is_true: bool, description: String) -> void:
	if is_true:
		print("ok: ", description)
	else:
		_failures += 1
		printerr("FAILED: ", description)


func _test_formats_code() -> void:
	var result := Gdshine.format_text("shader_type spatial;\nvoid fragment(){ALBEDO=vec3(1.0);}\n")
	_expect(result.get("text") == "shader_type spatial;\n\nvoid fragment() {\n\tALBEDO = vec3(1.0);\n}\n", "formats code")


func _test_reports_syntax_errors_when_formatting() -> void:
	var result := Gdshine.format_text("shader_type spatial;\nvoid fragment( {\n")
	_expect(result.has("error") and not result.has("text"), "reports syntax errors when formatting")


func _test_checks_shaders() -> void:
	var problems := Gdshine.check(ProjectSettings.globalize_path("res://test/__test__"))
	var summaries := problems.map(func(problem: Dictionary) -> String:
		return "%s:%d:%d %s %s" % [problem.path.get_file(), problem.line, problem.column, problem.severity, problem.rule])
	_expect(summaries == [
		"broken.gdshader:3:6 warning unused-variable",
		"broken.gdshader:4:16 error undefined-name",
	], "checks shaders: %s" % [summaries])


func _test_parses_windows_paths() -> void:
	var problems := Gdshine.parse_problems("C:\\game\\water.gdshader:12:3: error: Expected ';'\n")
	_expect(problems.size() == 1 and problems[0].path == "C:\\game\\water.gdshader" and problems[0].rule == "", "parses Windows paths and syntax errors")
