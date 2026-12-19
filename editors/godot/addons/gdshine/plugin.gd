@tool
extends EditorPlugin
## Formats the shader being edited, optionally on save, and lists the project's shader problems in a bottom panel.

const Gdshine := preload("res://addons/gdshine/gdshine.gd")
const ProblemsPanel := preload("res://addons/gdshine/problems_panel.gd")

const FORMAT_ON_SAVE_SETTING := "gdshine/format_on_save"
const CHECK_ON_SAVE_SETTING := "gdshine/check_on_save"
const FORMAT_MENU_ITEM := "gdshine: Format Shader"
const CHECK_MENU_ITEM := "gdshine: Check Shaders"
## The shader editor's class, which Godot renamed from `TextShaderEditor` to `ShaderTextEditor`.
const SHADER_EDITOR_CLASSES: Array[String] = ["ShaderTextEditor", "TextShaderEditor"]

var _panel: ProblemsPanel
var _panel_button: Button
var _format_shortcut := Shortcut.new()
var _last_shader_code_edit: CodeEdit
var _is_saving := false


func _enter_tree() -> void:
	_add_settings()
	Gdshine.ensure_executable(Gdshine.get_binary_path())

	var format_key := InputEventKey.new()
	format_key.keycode = KEY_F
	format_key.shift_pressed = true
	format_key.alt_pressed = true
	_format_shortcut.events = [format_key]

	_panel = ProblemsPanel.new()
	_panel.check_requested.connect(check_project)
	_panel.problem_activated.connect(_open_problem)
	_panel_button = add_control_to_bottom_panel(_panel, "gdshine")

	add_tool_menu_item(FORMAT_MENU_ITEM, format_current_shader)
	add_tool_menu_item(CHECK_MENU_ITEM, check_project)
	resource_saved.connect(_on_resource_saved)
	get_viewport().gui_focus_changed.connect(_on_focus_changed)


func _exit_tree() -> void:
	get_viewport().gui_focus_changed.disconnect(_on_focus_changed)
	resource_saved.disconnect(_on_resource_saved)
	remove_tool_menu_item(CHECK_MENU_ITEM)
	remove_tool_menu_item(FORMAT_MENU_ITEM)
	remove_control_from_bottom_panel(_panel)
	_panel.queue_free()


func _shortcut_input(event: InputEvent) -> void:
	if event.is_pressed() and not event.is_echo() and _format_shortcut.matches_event(event):
		if _find_shader_code_edit() != null:
			format_current_shader()
			get_viewport().set_input_as_handled()


func _add_settings() -> void:
	var settings := EditorInterface.get_editor_settings()
	var defaults := {
		FORMAT_ON_SAVE_SETTING: false,
		CHECK_ON_SAVE_SETTING: true,
	}
	for setting in defaults:
		if not settings.has_setting(setting):
			settings.set_setting(setting, defaults[setting])
		settings.set_initial_value(setting, defaults[setting], false)
		settings.add_property_info({ "name": setting, "type": TYPE_BOOL })

	if not settings.has_setting(Gdshine.BINARY_PATH_SETTING):
		settings.set_setting(Gdshine.BINARY_PATH_SETTING, "")
	settings.set_initial_value(Gdshine.BINARY_PATH_SETTING, "", false)
	settings.add_property_info({
		"name": Gdshine.BINARY_PATH_SETTING,
		"type": TYPE_STRING,
		"hint": PROPERTY_HINT_GLOBAL_FILE,
	})


## Formats the shader in the focused shader editor.
func format_current_shader() -> void:
	var code_edit := _find_shader_code_edit()
	if code_edit == null:
		_panel.show_message("Open a shader in the shader editor to format it.")
		return

	var result := Gdshine.format_text(code_edit.text)
	if result.has("error"):
		_panel.show_message("Could not format the shader: %s" % result.error)
		make_bottom_panel_item_visible(_panel)
		return

	_replace_text(code_edit, result.text)


## Checks every shader in the project and lists the problems.
func check_project() -> void:
	var problems := Gdshine.check(ProjectSettings.globalize_path("res://"))
	_panel.show_problems(problems)


func _on_resource_saved(resource: Resource) -> void:
	var is_shader := resource is Shader or resource is ShaderInclude
	if _is_saving or not is_shader:
		return

	var settings := EditorInterface.get_editor_settings()
	if settings.get_setting(FORMAT_ON_SAVE_SETTING):
		_format_saved(resource)
	if settings.get_setting(CHECK_ON_SAVE_SETTING):
		check_project()


func _format_saved(resource: Resource) -> void:
	var code: String = resource.code
	var result := Gdshine.format_text(code)
	if result.has("error") or result.text == code:
		return

	var code_edit := _find_code_edit_showing(code)
	if code_edit != null:
		_replace_text(code_edit, result.text)
	resource.code = result.text

	_is_saving = true
	ResourceSaver.save(resource)
	_is_saving = false


## Replaces a code editor's text as one undoable edit, keeping the caret and scroll position.
func _replace_text(code_edit: CodeEdit, text: String) -> void:
	if code_edit.text == text:
		return

	var caret_line := code_edit.get_caret_line()
	var caret_column := code_edit.get_caret_column()
	var scroll := code_edit.scroll_vertical

	code_edit.begin_complex_operation()
	code_edit.select_all()
	code_edit.insert_text_at_caret(text)
	code_edit.end_complex_operation()

	code_edit.set_caret_line(mini(caret_line, code_edit.get_line_count() - 1))
	code_edit.set_caret_column(caret_column)
	code_edit.scroll_vertical = scroll


func _on_focus_changed(control: Control) -> void:
	if control is CodeEdit and _is_in_shader_editor(control):
		_last_shader_code_edit = control


func _find_shader_code_edit() -> CodeEdit:
	var focused := get_viewport().gui_get_focus_owner()
	if focused is CodeEdit and _is_in_shader_editor(focused):
		return focused
	if is_instance_valid(_last_shader_code_edit) and _last_shader_code_edit.is_visible_in_tree():
		return _last_shader_code_edit
	return null


func _find_code_edit_showing(code: String) -> CodeEdit:
	for node in EditorInterface.get_base_control().find_children("*", "CodeEdit", true, false):
		if _is_in_shader_editor(node) and node.text == code:
			return node
	return null


func _find_visible_shader_code_edit() -> CodeEdit:
	for node in EditorInterface.get_base_control().find_children("*", "CodeEdit", true, false):
		if _is_in_shader_editor(node) and node.is_visible_in_tree():
			return node
	return null


func _is_in_shader_editor(node: Node) -> bool:
	var ancestor := node.get_parent()
	while ancestor != null:
		if ancestor.get_class() in SHADER_EDITOR_CLASSES:
			return true
		ancestor = ancestor.get_parent()
	return false


func _open_problem(path: String, line: int, column: int) -> void:
	var resource_path := ProjectSettings.localize_path(path)
	if not ResourceLoader.exists(resource_path):
		return

	EditorInterface.edit_resource(load(resource_path))
	_go_to.call_deferred(FileAccess.get_file_as_string(resource_path), line, column)


func _go_to(code: String, line: int, column: int) -> void:
	var code_edit := _find_code_edit_showing(code)
	if code_edit == null:
		code_edit = _find_visible_shader_code_edit()
	if code_edit == null:
		return

	code_edit.grab_focus()
	code_edit.set_caret_line(line - 1)
	code_edit.set_caret_column(column - 1)
	code_edit.center_viewport_to_caret()
