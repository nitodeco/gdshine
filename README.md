# gdshine

**A fast linter and formatter for Godot's shading language.**

gdshine checks and formats Godot shader files (`.gdshader`, `.gdshaderinc`) from the command line. It's a single small binary written in Rust and doesn't need Godot installed.

> [!NOTE]
> gdshine is in early development. Expect new rules and changes to the formatting style.

## Installation

```bash
cargo install --locked --git https://github.com/nitodeco/gdshine gdshine
```

## Usage

```bash
gdshine check              # report syntax errors and lint problems in every shader under the current directory
gdshine format             # format shaders in place
gdshine format --check     # list shaders that aren't formatted, without changing them
gdshine format -           # format standard input to standard output, for editors
```

Pass files or directories to work on those instead. Directories are searched recursively, skipping hidden files and anything in `.gitignore`.

`check` exits with 1 when it finds problems, and `format --check` when a file would change. Both exit with 2 when gdshine itself can't run.

## Lint rules

| Rule | Finds |
| --- | --- |
| `division-by-zero` | Division or remainder by a constant zero |
| `invalid-math-argument` | Constant arguments outside a function's domain, such as `sqrt(-1.0)` or `log(0.0)` |
| `self-assignment` | A variable assigned to itself, such as `color = color` |
| `smoothstep-equal-edges` | `smoothstep` with equal edges, which is undefined |
| `unreachable-code` | Statements after `return`, `discard`, `break` or `continue` |
| `unused-variable` | Local variables that are never used; names starting with `_` are allowed |
| `unused-uniform`, `unused-varying`, `unused-constant`, `unused-function`, `unused-struct` | Declarations that are never used, in shaders with a `shader_type` and no `#include` |

Rules only run on shaders without syntax errors. To silence a rule for one line, put a comment above it or at its end:

```glsl
// gdshine-ignore: unused-variable
float debug_value = 0.0;
float ratio = 1.0 / 0.0; // gdshine-ignore
```

`gdshine-ignore` without rule names silences every rule.

## Formatting

The formatter follows Godot's [shaders style guide](https://docs.godotengine.org/en/stable/tutorials/shaders/shaders_style_guide.html): tab indentation, braces on the same line, one space around operators and after commas, one blank line around functions, preprocessor directives at the start of the line, and floats written with digits on both sides of the point (`0.5`, not `.5`).

Line breaks you put inside a statement are kept, with continuation lines indented two levels. Shaders with syntax errors are reported and left unchanged.

## Configuration

gdshine reads `gdshine.toml` from the current directory or the nearest parent directory.

```toml
# File extensions to treat as shaders. Defaults to ["gdshader", "gdshaderinc"].
extensions = ["gdshader", "gdshaderinc"]

[lint]
# Rules to skip.
ignore = ["unused-variable"]
```

## Performance

On an Apple M1 Pro, gdshine checks and lints 600 shaders (51,800 lines) in about 40 ms and verifies their formatting in about 33 ms, using under 9 MB of memory. The release binary is about 1.8 MB.

Reproduce with [`benchmarks/run.sh`](benchmarks/run.sh), which needs [hyperfine](https://github.com/sharkdp/hyperfine). It measures copies of the original shaders in `benchmarks/shaders`, or any directories you pass.

Compared with [gozen](https://github.com/ZeKAgg/gozen) 0.1.0 on open source Godot projects (mean wall time; `.gdshaderinc` files renamed to `.gdshader` so gozen reads them too):

| Project | Shaders | gdshine check | gozen lint | gdshine format --check | gozen format --check |
| --- | --- | --- | --- | --- | --- |
| [godot-demo-projects](https://github.com/godotengine/godot-demo-projects) | 50 | 6.5 ms | 30.8 ms | 5.9 ms | 11.9 ms |
| [GDQuest godot-shaders](https://github.com/GDQuest/godot-shaders) | 58 | 6.2 ms | 35.2 ms | 5.6 ms | 11.0 ms |
| [godot_heightmap_plugin](https://github.com/Zylann/godot_heightmap_plugin) | 36 | 5.9 ms | 48.3 ms | 5.2 ms | 11.5 ms |
| [godot_voxel](https://github.com/Zylann/godot_voxel) | 5 | 7.3 ms | 118.0 ms | 6.8 ms | 104.2 ms |

## Building from source

```bash
cargo build --release
```

The Rust toolchain is pinned in `rust-toolchain.toml`; [rustup](https://rustup.rs) installs it automatically.

## Contributing

Please read the [contributors guidelines](CONTRIBUTING.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

gdshine is released under the [MIT License](LICENSE). It is an independent project, not affiliated with or endorsed by the Godot Foundation.
