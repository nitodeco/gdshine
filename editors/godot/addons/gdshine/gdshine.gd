@tool
extends RefCounted
## Runs the gdshine binary to format shader code and to check shader files.

const BINARY_PATH_SETTING := "gdshine/binary_path"
const BUNDLED_BINARY_DIRECTORY := "res://addons/gdshine/bin"
const FORMAT_FILE_NAME := "gdshine_format.gdshader"

static var _problem_pattern: RegEx


## The binary to run: the one in the editor settings, the bundled one for this platform, or `gdshine` on the PATH.
static func get_binary_path() -> String:
	var settings := EditorInterface.get_editor_settings() if Engine.is_editor_hint() else null
	if settings != null and settings.has_setting(BINARY_PATH_SETTING):
		var configured_path := String(settings.get_setting(BINARY_PATH_SETTING)).strip_edges()
		if not configured_path.is_empty():
			return configured_path

	var platform := "%s-%s" % [OS.get_name().to_lower(), Engine.get_architecture_name()]
	var binary_name := "gdshine.exe" if OS.get_name() == "Windows" else "gdshine"
	var bundled_path := ProjectSettings.globalize_path("%s/%s/%s" % [BUNDLED_BINARY_DIRECTORY, platform, binary_name])
	if FileAccess.file_exists(bundled_path):
		return bundled_path

	return binary_name


## Makes the bundled binary executable, since extracting the add-on can lose the permission.
static func ensure_executable(binary_path: String) -> void:
	if OS.get_name() != "Windows" and FileAccess.file_exists(binary_path):
		OS.execute("chmod", ["+x", binary_path])


## Formats shader code. Returns `{ "text": formatted }`, or `{ "error": message }` if it can't be formatted.
static func format_text(code: String) -> Dictionary:
	var temporary_path := OS.get_cache_dir().path_join(FORMAT_FILE_NAME)
	var file := FileAccess.open(temporary_path, FileAccess.WRITE)
	if file == null:
		return { "error": "could not write %s" % temporary_path }
	file.store_string(code)
	file.close()

	var output := []
	var exit_code := OS.execute(get_binary_path(), ["format", temporary_path], output, true)
	var formatted := FileAccess.get_file_as_string(temporary_path)
	DirAccess.remove_absolute(temporary_path)

	if exit_code == -1:
		return { "error": "could not run %s; install gdshine or set %s in the editor settings" % [get_binary_path(), BINARY_PATH_SETTING] }
	if exit_code != 0:
		var message := "".join(output).replace(temporary_path, "shader").strip_edges()
		return { "error": message }

	return { "text": formatted }


## Checks the shaders under a directory. Returns the problems as dictionaries with `path`, `line`, `column`, `severity`,
## `rule` and `message`, or `{ "error": message }` as the only item if gdshine couldn't run.
static func check(directory: String) -> Array[Dictionary]:
	var output := []
	var exit_code := OS.execute(get_binary_path(), ["check", "--output-format", "concise", directory], output, true)
	if exit_code == -1:
		return [{ "error": "could not run %s; install gdshine or set %s in the editor settings" % [get_binary_path(), BINARY_PATH_SETTING] }]
	if exit_code > 1:
		return [{ "error": "".join(output).strip_edges() }]

	return parse_problems("".join(output))


## Parses `check --output-format concise` output.
static func parse_problems(output: String) -> Array[Dictionary]:
	if _problem_pattern == null:
		_problem_pattern = RegEx.create_from_string("^(.+):(\\d+):(\\d+): (error|warning)(?:\\[([a-z-]+)\\])?: (.*)$")

	var problems: Array[Dictionary] = []
	for line in output.split("\n", false):
		var found := _problem_pattern.search(line.strip_edges(false, true))
		if found == null:
			continue
		problems.append({
			"path": found.get_string(1),
			"line": found.get_string(2).to_int(),
			"column": found.get_string(3).to_int(),
			"severity": found.get_string(4),
			"rule": found.get_string(5),
			"message": found.get_string(6),
		})
	return problems
