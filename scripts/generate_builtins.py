#!/usr/bin/env python3
"""Generates gdshine's tables of Godot built-ins from the Godot engine source.

Usage: scripts/generate_builtins.py <godot-source-directory> <godot-version>

Reads servers/rendering/shader_types.cpp and servers/rendering/shader_language.cpp and writes
crates/gdshine_semantic/src/builtins/generated.rs. Run it again for each new Godot release.
"""

import re
import subprocess
import sys
from pathlib import Path

OUTPUT_PATH = Path(__file__).resolve().parent.parent / "crates/gdshine_semantic/src/builtins/generated.rs"

TYPE_NAME_BY_GODOT_TYPE = {
    "VOID": "Void",
    "BOOL": "Bool",
    "BVEC2": "Bvec2",
    "BVEC3": "Bvec3",
    "BVEC4": "Bvec4",
    "INT": "Int",
    "IVEC2": "Ivec2",
    "IVEC3": "Ivec3",
    "IVEC4": "Ivec4",
    "UINT": "Uint",
    "UVEC2": "Uvec2",
    "UVEC3": "Uvec3",
    "UVEC4": "Uvec4",
    "FLOAT": "Float",
    "VEC2": "Vec2",
    "VEC3": "Vec3",
    "VEC4": "Vec4",
    "MAT2": "Mat2",
    "MAT3": "Mat3",
    "MAT4": "Mat4",
    "SAMPLER2D": "Sampler2D",
    "ISAMPLER2D": "Isampler2D",
    "USAMPLER2D": "Usampler2D",
    "SAMPLER2DARRAY": "Sampler2DArray",
    "ISAMPLER2DARRAY": "Isampler2DArray",
    "USAMPLER2DARRAY": "Usampler2DArray",
    "SAMPLER3D": "Sampler3D",
    "ISAMPLER3D": "Isampler3D",
    "USAMPLER3D": "Usampler3D",
    "SAMPLERCUBE": "SamplerCube",
    "SAMPLERCUBEARRAY": "SamplerCubeArray",
    "SAMPLEREXT": "SamplerExternal",
}


def rust_type(godot_type):
    return "DataType::" + TYPE_NAME_BY_GODOT_TYPE[godot_type]


def rust_string(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def read_shader_types(source):
    """Shader types with their stages, built-in variables, stage functions and modes."""
    shader_types = {}
    stage_function_drafts = {}

    def shader_type(name):
        return shader_types.setdefault(
            name.lower(), {"stages": {}, "render_modes": [], "stencil_modes": []}
        )

    def stage(type_name, stage_name):
        return shader_type(type_name)["stages"].setdefault(
            stage_name,
            {"can_discard": False, "is_main": False, "variables": {}, "functions": {}},
        )

    for line in source.splitlines():
        if match := re.search(
            r'SHADER_(\w+)\]\.functions\["(\w+)"\]\.built_ins\["(\w+)"\] = (constv?t\()?ShaderLanguage::TYPE_(\w+)',
            line,
        ):
            type_name, stage_name, variable, constant, godot_type = match.groups()
            stage(type_name, stage_name)["variables"][variable] = (godot_type, constant is not None)
        elif match := re.search(r'SHADER_(\w+)\]\.functions\["(\w+)"\]\.(can_discard|main_function) = (true|false)', line):
            type_name, stage_name, flag, value = match.groups()
            key = "can_discard" if flag == "can_discard" else "is_main"
            stage(type_name, stage_name)[key] = value == "true"
        elif match := re.search(r'SHADER_(\w+)\]\.(modes|stencil_modes)\.push_back\(\{ PNAME\("(\w+)"\)(.*)\}\);', line):
            type_name, kind, name, rest = match.groups()
            options = re.findall(r'"(\w+)"', rest)
            key = "render_modes" if kind == "modes" else "stencil_modes"
            shader_type(type_name)[key].append((name, options))
        elif match := re.search(r"ShaderLanguage::StageFunctionInfo (\w+);", line):
            stage_function_drafts[match.group(1)] = {"arguments": [], "return_type": "VOID"}
        elif match := re.search(r'(\w+)\.arguments\.push_back\(.*Argument\("\w+", ShaderLanguage::TYPE_(\w+)\)\)', line):
            stage_function_drafts[match.group(1)]["arguments"].append(match.group(2))
        elif match := re.search(r"(\w+)\.return_type = ShaderLanguage::TYPE_(\w+)", line):
            stage_function_drafts[match.group(1)]["return_type"] = match.group(2)
        elif match := re.search(r'SHADER_(\w+)\]\.functions\["(\w+)"\]\.stage_functions\["(\w+)"\] = (\w+);', line):
            type_name, stage_name, function_name, draft_name = match.groups()
            draft = stage_function_drafts[draft_name]
            stage(type_name, stage_name)["functions"][function_name] = (
                list(draft["arguments"]),
                draft["return_type"],
            )

    return shader_types


def table_rows(source, table_name):
    start = source.index(table_name)
    end = source.index("};", start)
    return source[start:end]


def read_builtin_functions(source):
    rows = table_rows(source, "ShaderLanguage::builtin_func_defs[] = {")
    functions = []
    for match in re.finditer(
        r'\{ "(\w+)", TYPE_(\w+), \{ ([^}]*) \}, \{ [^}]* \}, TAG_(\w+), (true|false) \}',
        rows,
    ):
        name, return_type, arguments, tag, is_high_end = match.groups()
        argument_types = [argument.strip().removeprefix("TYPE_") for argument in arguments.split(",")]
        argument_types = [argument for argument in argument_types if argument and argument != "VOID"]
        functions.append((name, return_type, argument_types, tag, is_high_end == "true"))
    return functions


def read_out_arguments(source):
    rows = table_rows(source, "ShaderLanguage::builtin_func_out_args[] = {")
    out_arguments = []
    for match in re.finditer(r'\{ "(\w+)", \{ (-?\d+), (-?\d+) \} \}', rows):
        name, first, second = match.groups()
        out_arguments.append((name, [int(index) for index in (first, second) if int(index) >= 0]))
    return out_arguments


def read_fragment_only_functions(source):
    rows = table_rows(source, "ShaderLanguage::frag_only_func_defs[] = {")
    return re.findall(r'\{ "(\w+)" \}', rows)


def read_keywords(source):
    keywords = re.findall(r'^\s*\{ TK_(\w+), "(\w+)", ([A-Z_ |]+),', source, re.MULTILINE)
    hints = [text for token, text, _ in keywords if token.startswith(("HINT_", "FILTER_", "REPEAT_"))]
    reserved = sorted({text for _, text, _ in keywords})
    return hints, reserved


def render(godot_version, shader_types, builtin_functions, out_arguments, fragment_only, hints, reserved):
    lines = [
        "//! Godot's shader built-ins. Generated by `scripts/generate_builtins.py`; don't edit by hand.",
        "//!",
        "//! Derived from the Godot Engine source, Copyright (c) 2014-present Godot Engine contributors,",
        "//! Copyright (c) 2007-2014 Juan Linietsky, Ariel Manzur, released under the MIT License.",
        "",
        "use super::{",
        "\tBuiltinFunction, BuiltinVariable, FunctionTag, Mode, ShaderTypeInfo, StageFunction, StageInfo,",
        "};",
        "use crate::types::DataType;",
        "",
        "/// The Godot release these tables come from.",
        f"pub const GODOT_VERSION: &str = {rust_string(godot_version)};",
        "",
        "pub static SHADER_TYPES: &[ShaderTypeInfo] = &[",
    ]
    for type_name, info in shader_types.items():
        lines.append("\tShaderTypeInfo {")
        lines.append(f"\t\tname: {rust_string(type_name)},")
        lines.append("\t\tstages: &[")
        for stage_name, stage in info["stages"].items():
            lines.append("\t\t\tStageInfo {")
            lines.append(f"\t\t\t\tname: {rust_string(stage_name)},")
            lines.append(f"\t\t\t\tis_main: {str(stage['is_main']).lower()},")
            lines.append(f"\t\t\t\tcan_discard: {str(stage['can_discard']).lower()},")
            lines.append("\t\t\t\tvariables: &[")
            for variable, (godot_type, is_constant) in sorted(stage["variables"].items()):
                lines.append(
                    f"\t\t\t\t\tBuiltinVariable {{ name: {rust_string(variable)}, data_type: {rust_type(godot_type)}, "
                    f"is_constant: {str(is_constant).lower()} }},"
                )
            lines.append("\t\t\t\t],")
            lines.append("\t\t\t\tfunctions: &[")
            for function_name, (arguments, return_type) in sorted(stage["functions"].items()):
                argument_list = ", ".join(rust_type(argument) for argument in arguments)
                lines.append(
                    f"\t\t\t\t\tStageFunction {{ name: {rust_string(function_name)}, "
                    f"return_type: {rust_type(return_type)}, arguments: &[{argument_list}] }},"
                )
            lines.append("\t\t\t\t],")
            lines.append("\t\t\t},")
        lines.append("\t\t],")
        for key in ("render_modes", "stencil_modes"):
            lines.append(f"\t\t{key}: &[")
            for name, options in info[key]:
                option_list = ", ".join(rust_string(option) for option in options)
                lines.append(f"\t\t\tMode {{ name: {rust_string(name)}, options: &[{option_list}] }},")
            lines.append("\t\t],")
        lines.append("\t},")
    lines.append("];")
    lines.append("")

    lines.append("pub static BUILTIN_FUNCTIONS: &[BuiltinFunction] = &[")
    for name, return_type, arguments, tag, is_high_end in builtin_functions:
        argument_list = ", ".join(rust_type(argument) for argument in arguments)
        tag_name = "Array" if tag == "ARRAY" else "Global"
        lines.append(
            f"\tBuiltinFunction {{ name: {rust_string(name)}, return_type: {rust_type(return_type)}, "
            f"arguments: &[{argument_list}], tag: FunctionTag::{tag_name}, is_high_end: {str(is_high_end).lower()} }},"
        )
    lines.append("];")
    lines.append("")

    lines.append("/// Built-in functions whose arguments at these indices are `out` parameters.")
    lines.append("pub const OUT_ARGUMENTS: &[(&str, &[usize])] = &[")
    for name, indices in out_arguments:
        lines.append(f"\t({rust_string(name)}, &[{', '.join(str(index) for index in indices)}]),")
    lines.append("];")
    lines.append("")

    lines.append("/// Built-in functions only available in the fragment stage.")
    lines.append(f"pub const FRAGMENT_ONLY_FUNCTIONS: &[&str] = &[{', '.join(rust_string(name) for name in fragment_only)}];")
    lines.append("")
    lines.append("/// Uniform hints, including texture filter and repeat hints.")
    lines.append(f"pub const HINTS: &[&str] = &[{', '.join(rust_string(hint) for hint in hints)}];")
    lines.append("")
    lines.append("/// Words reserved by the language, which can't be used as names.")
    lines.append(f"pub const RESERVED_WORDS: &[&str] = &[{', '.join(rust_string(word) for word in reserved)}];")
    lines.append("")
    return "\n".join(lines)


def main():
    if len(sys.argv) != 3:
        print(__doc__.strip(), file=sys.stderr)
        sys.exit(2)

    godot_directory = Path(sys.argv[1])
    godot_version = sys.argv[2]
    shader_types_source = (godot_directory / "servers/rendering/shader_types.cpp").read_text()
    shader_language_source = (godot_directory / "servers/rendering/shader_language.cpp").read_text()

    hints, reserved = read_keywords(shader_language_source)
    output = render(
        godot_version,
        read_shader_types(shader_types_source),
        read_builtin_functions(shader_language_source),
        read_out_arguments(shader_language_source),
        read_fragment_only_functions(shader_language_source),
        hints,
        reserved,
    )
    OUTPUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT_PATH.write_text(output)
    subprocess.run(["rustfmt", "--edition", "2024", str(OUTPUT_PATH)], check=True)
    print(f"Wrote {OUTPUT_PATH}")


if __name__ == "__main__":
    main()
