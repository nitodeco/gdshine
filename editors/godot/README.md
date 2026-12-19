# gdshine for Godot

An editor plugin that formats shaders and lists their problems with [gdshine](https://github.com/nitodeco/gdshine).

- **Project > Tools > gdshine: Format Shader**, or <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd> in the shader editor, formats the shader being edited
- The **gdshine** bottom panel lists the errors and lint problems in the project's shaders; double-click one to open it
- Editor settings under **gdshine**: `format_on_save` (off by default), `check_on_save` (on), and `binary_path` to use another gdshine binary

## Installation

Download `gdshine-godot-addon.zip` from the [latest release](https://github.com/nitodeco/gdshine/releases/latest), import it in the **AssetLib** tab, and enable **gdshine** in **Project Settings > Plugins**. The add-on bundles gdshine for macOS, Linux and Windows.

## Development

This directory is a Godot project for working on the add-on. Put a gdshine binary in `addons/gdshine/bin/<platform>/`, such as `macos-arm64` or `linux-x86_64`, then run the tests:

```bash
godot --headless --path editors/godot --script test/test_gdshine.gd
```
