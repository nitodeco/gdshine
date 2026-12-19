# gdshine for VS Code

Checks and formats Godot shaders (`.gdshader`, `.gdshaderinc`) as you type, with [gdshine](https://github.com/nitodeco/gdshine).

- Errors Godot's shader compiler would report, with the same messages, and lint warnings
- Formatting with **Format Document**, or on save with `editor.formatOnSave`
- Quick fixes for unused variables, unreachable code and self-assignments, and **Fix all** as `source.fixAll.gdshine`
- Syntax highlighting

The extension bundles gdshine. To use another binary, set `gdshine.path`.

Settings in `gdshine.toml` apply, as on the command line. See the [gdshine README](https://github.com/nitodeco/gdshine#readme).
