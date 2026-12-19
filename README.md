# gdshine

**A fast linter and formatter for Godot's shading language.**

gdshine checks and formats Godot shader files (`.gdshader` and `.gdshaderinc`) from the command line, in a single binary that doesn't need Godot installed. It's written in Rust and aims to be fast enough to run on every save and every commit.

> [!NOTE]
> gdshine is in early development. The command-line skeleton exists, but linting and formatting are not implemented yet. The features below describe what is planned.

## Why

Godot reports shader errors only when the shader is compiled, which usually means running the project. Mistakes that compile fine but produce wrong pictures, such as math that returns NaN on the GPU, aren't reported at all. gdshine catches both before you run anything.

## Planned features

- **Validation:** parse errors, unknown identifiers, type errors and wrong built-ins for the shader's `shader_type` and stage. The built-in variables, functions, render modes and uniform hints are generated from Godot's own source for a given Godot version, so gdshine accepts and rejects the same shaders Godot does.
- **Linting:** rules for mistakes the compiler can't see, for example:
  - `smoothstep` with edges that can be equal (undefined, and NaN on most GPUs)
  - division by a value that can be zero
  - `pow`, `sqrt` or `log` of a value that can be negative
  - unused uniforms, varyings and functions
- **Formatting:** one consistent style based on Godot's [shaders style guide](https://docs.godotengine.org/en/stable/tutorials/shaders/shaders_style_guide.html), with very few options.
- **Speed:** files are checked in parallel; a whole project should take milliseconds.
- **Configurable file extensions** for engine forks that save shaders under different names.

Planned commands:

```bash
gdshine check     # validate and lint
gdshine format    # format in place
```

## Building from source

gdshine needs the Rust toolchain pinned in `rust-toolchain.toml`; [rustup](https://rustup.rs) installs it automatically.

```bash
git clone https://github.com/nitodeco/gdshine.git
cd gdshine
cargo build --release
./target/release/gdshine --version
```

## Contributing

Contributions are welcome. Please read the [contributors guidelines](CONTRIBUTING.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

gdshine is released under the [MIT License](LICENSE).

gdshine is an independent project. It is not affiliated with or endorsed by the Godot Foundation. Godot is a trademark of the Godot Foundation.
