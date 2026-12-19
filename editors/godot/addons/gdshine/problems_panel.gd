@tool
extends VBoxContainer
## Lists the problems gdshine found in the project's shaders.

signal check_requested
signal problem_activated(path: String, line: int, column: int)

var _summary: Label
var _tree: Tree


func _init() -> void:
	name = "gdshine"
	custom_minimum_size = Vector2(0, 160)

	var toolbar := HBoxContainer.new()
	add_child(toolbar)

	var check_button := Button.new()
	check_button.text = "Check Shaders"
	check_button.pressed.connect(func() -> void: check_requested.emit())
	toolbar.add_child(check_button)

	_summary = Label.new()
	_summary.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_summary.text = "Check the project's shaders for errors and lint problems."
	toolbar.add_child(_summary)

	_tree = Tree.new()
	_tree.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_tree.hide_root = true
	_tree.columns = 3
	_tree.column_titles_visible = true
	_tree.set_column_title(0, "Location")
	_tree.set_column_title(1, "Rule")
	_tree.set_column_title(2, "Message")
	_tree.set_column_expand(0, false)
	_tree.set_column_custom_minimum_width(0, 260)
	_tree.set_column_expand(1, false)
	_tree.set_column_custom_minimum_width(1, 160)
	_tree.item_activated.connect(_on_item_activated)
	add_child(_tree)


func show_message(message: String) -> void:
	_summary.text = message


func show_problems(problems: Array[Dictionary]) -> void:
	_tree.clear()
	var root := _tree.create_item()

	if problems.size() == 1 and problems[0].has("error"):
		show_message("gdshine could not run: %s" % problems[0].error)
		return

	var error_count := 0
	for problem in problems:
		var is_error: bool = problem.severity == "error"
		if is_error:
			error_count += 1

		var item := _tree.create_item(root)
		var resource_path := ProjectSettings.localize_path(problem.path)
		item.set_text(0, "%s:%d" % [resource_path, problem.line])
		item.set_text(1, problem.rule if not problem.rule.is_empty() else "syntax")
		item.set_text(2, problem.message)
		item.set_tooltip_text(2, problem.message)
		var icon_name := "StatusError" if is_error else "StatusWarning"
		item.set_icon(0, EditorInterface.get_editor_theme().get_icon(icon_name, "EditorIcons"))
		item.set_metadata(0, problem)

	var warning_count := problems.size() - error_count
	if problems.is_empty():
		show_message("No problems.")
	else:
		show_message("%d %s, %d %s." % [
			error_count, "error" if error_count == 1 else "errors",
			warning_count, "warning" if warning_count == 1 else "warnings",
		])


func _on_item_activated() -> void:
	var item := _tree.get_selected()
	if item == null:
		return

	var problem: Dictionary = item.get_metadata(0)
	problem_activated.emit(problem.path, problem.line, problem.column)
