# gdshine

**A fast linter and formatter for Godot's shading language.**

gdshine checks and formats Godot shader files (`.gdshader`, `.gdshaderinc`) from the command line. It's a single small binary written in Rust and doesn't need Godot installed.

> [!NOTE]
> gdshine is in early development. Expect new rules and changes to the formatting style.

## Installation

```bash
brew install nitodeco/tap/gdshine                                                      # macOS and Linux
curl -LsSf https://github.com/nitodeco/gdshine/releases/latest/download/install.sh | sh  # macOS and Linux
cargo install --locked gdshine                                                         # from source
```

On Windows:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/nitodeco/gdshine/releases/latest/download/install.ps1 | iex"
```

Binaries for macOS, Linux and Windows on x86-64 and ARM are on the [releases page](https://github.com/nitodeco/gdshine/releases).

### GitHub Actions

```yaml
- uses: nitodeco/gdshine@v0.2.0
  with:
    args: check # problems are annotated in pull requests; use `format --check` to check formatting
```

## Usage

```bash
gdshine check              # report errors and lint problems in every shader under the current directory
gdshine check --fix        # also fix problems that have a safe fix
gdshine check --output-format concise   # one line per problem; `github` annotates pull requests in GitHub Actions
gdshine format             # format shaders in place
gdshine format --check     # list shaders that aren't formatted, without changing them
gdshine format -           # format standard input to standard output, for editors
```

Pass files or directories to work on those instead. Directories are searched recursively, skipping hidden files and anything in `.gitignore`.

`check` and `format` cache per-file results in your user cache directory (override with `GDSHINE_CACHE_DIR`) and skip unchanged files whose includes haven't changed. Pass `--no-cache` to bypass the cache.

`check` exits with 1 when it finds problems, and `format --check` when a file would change. Both exit with 2 when gdshine itself can't run.

## Editors

The [VS Code extension](editors/vscode) bundles gdshine and adds syntax highlighting. The [Godot add-on](editors/godot) formats shaders in Godot's shader editor and lists problems in a bottom panel. Other editors can run the language server directly.

`gdshine server` runs a language server over standard input and output. It reports problems as you type, formats documents, and offers safe fixes as quick fixes and as a `source.fixAll.gdshine` action. Includes that are open in the editor are read with their unsaved changes.

## Compile checks

`check` runs the checks Godot's shader compiler runs, with the same messages, so you see what Godot would reject without opening the editor. Errors make `check` fail; warnings are reported like lint problems.

| Rule | Finds |
| --- | --- |
| `undefined-name` | Names and functions that aren't declared, or are used before their declaration |
| `type-mismatch` | Operands, initializers, conditions and return values of the wrong type |
| `invalid-call` | Calls that match no overload, and constants passed to `out` parameters |
| `invalid-assignment` | Writes to constants, uniforms and read-only built-ins, and swizzles with repeated components |
| `invalid-member` | Struct members and swizzles that don't exist |
| `invalid-index` | Non-integer indices and constant indices out of range |
| `redefinition` | Names declared twice, or reusing a built-in such as `TIME` or `PI` |
| `invalid-render-mode` | Unknown, repeated or conflicting render and stencil modes |
| `invalid-hint` | Uniform hints that don't fit the uniform's type |
| `invalid-declaration` | Constants without a value, integer varyings without `flat`, wrong stage function signatures |
| `invalid-statement` | `break`, `continue` and `discard` where Godot doesn't allow them |
| `missing-return` | Non-void functions without a `return` |
| `recursion` | Functions that call themselves |
| `invalid-shader-type` | A missing or unknown `shader_type` |
| `preprocessor-error` | Includes that can't be found, unmatched `#if`, `#error` and other directive problems |
| `float-comparison` (warning) | `==` and `!=` between floats |
| `magic-position-write` (warning) | `POSITION = vec4(VERTEX, ...)`, whose meaning changed in Godot 4.3 |
| `device-limit-exceeded` (warning) | More uniform data than a 64 KB uniform buffer holds |

Shaders are preprocessed first: `#include` is followed from the including file's directory, or from the directory holding `project.godot` for `res://` paths, and `#define`, `#if` and `#ifdef` are applied. Problems inside an included file are reported at its `#include`. Include files are also checked on their own, but names they may get from the shaders including them aren't reported there.

The built-in variables, functions, render modes and hints come from Godot 4.8's source, generated by [`scripts/generate_builtins.py`](scripts/generate_builtins.py).

## Lint rules

| Rule | Finds |
| --- | --- |
| `division-by-zero` | Division or remainder by a constant zero |
| `invalid-math-argument` | Constant arguments outside a function's domain, such as `sqrt(-1.0)` or `log(0.0)` |
| `self-assignment` | A variable assigned to itself, such as `color = color` |
| `smoothstep-equal-edges` | `smoothstep` with equal edges, which is undefined |
| `unreachable-code` | Statements after `return`, `discard`, `break` or `continue` |
| `unused-variable` | Local variables that are never used; names starting with `_` are allowed |
| `naming-convention` | Names that break Godot's [shaders style guide](https://docs.godotengine.org/en/stable/tutorials/shaders/shaders_style_guide.html#naming-conventions): snake_case for functions, variables, uniforms and varyings, CONSTANT_CASE for constants and `#define` names |
| `declaration-order` | Top-level declarations out of the style guide's [code order](https://docs.godotengine.org/en/stable/tutorials/shaders/shaders_style_guide.html#code-order): `shader_type`, render modes, uniforms, constants, varyings, functions, then `vertex()`, `fragment()` and `light()` |
| `unused-uniform`, `unused-varying`, `unused-constant`, `unused-function`, `unused-struct` | Declarations that are never used, in shaders with a `shader_type` whose includes can all be read |

Lint rules and compile checks only run on shaders without syntax errors. To silence a rule for one line, put a comment above it or at its end:

```glsl
// gdshine-ignore: unused-variable
float debug_value = 0.0;
float ratio = 1.0 / 0.0; // gdshine-ignore
```

`gdshine-ignore` without rule names silences every rule.

`check --fix` removes unused local variables whose initializers have no side effects, unreachable statements, and statements that assign a variable to itself. It repeats until nothing more can be fixed, then reports what's left.

## Formatting

The formatter follows Godot's [shaders style guide](https://docs.godotengine.org/en/stable/tutorials/shaders/shaders_style_guide.html): tab indentation, braces on the same line, one space around operators and after commas, one blank line around functions, preprocessor directives at the start of the line, and floats written with digits on both sides of the point (`0.5`, not `.5`).

Line breaks you put inside a statement are kept, with continuation lines indented two levels. Shaders with syntax errors are reported and left unchanged.

## Configuration

gdshine reads `gdshine.toml` from the first path it's given, or the current directory, or the nearest parent directory.

```toml
# File extensions to treat as shaders. Defaults to ["gdshader", "gdshaderinc"].
extensions = ["gdshader", "gdshaderinc"]

[lint]
# Rules to skip.
ignore = ["unused-variable"]
```

## Performance

On an Apple M1 Pro, gdshine compile checks and lints 600 shaders (51,600 lines) in about 30 ms cold (9 ms cached) and verifies their formatting in about 17 ms cold (8 ms cached), using about 9 MB of memory cold (4.5 MB cached). The release binary is about 2.6 MB.

Reproduce with [`benchmarks/run.sh`](benchmarks/run.sh), which needs [hyperfine](https://github.com/sharkdp/hyperfine). It measures copies of the original shaders in `benchmarks/shaders`, or any directories you pass.

On open source Godot projects (mean wall time):

| Project | Shaders | check | format --check |
| --- | --- | --- | --- |
| [godot-demo-projects](https://github.com/godotengine/godot-demo-projects) | 50 | 12.6 ms | 9.9 ms |
| [GDQuest godot-shaders](https://github.com/GDQuest/godot-shaders) | 58 | 7.8 ms | 5.7 ms |
| [godot_heightmap_plugin](https://github.com/Zylann/godot_heightmap_plugin) | 36 | 11.4 ms | 7.3 ms |

## Building from source

```bash
cargo build --release
```

The Rust toolchain is pinned in `rust-toolchain.toml`; [rustup](https://rustup.rs) installs it automatically.

## Contributing

Please read the [contributors guidelines](CONTRIBUTING.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

gdshine is released under the [MIT License](LICENSE). It is an independent project, not affiliated with or endorsed by the Godot Foundation.
