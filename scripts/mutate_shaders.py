#!/usr/bin/env python3
"""Writes mutated copies of shaders, each with one small change, to test gdshine against Godot on broken code.

Usage: scripts/mutate_shaders.py [--seed N] [--per-file N] <output dir> <shader dirs...>

Each shader directory's nearest `project.godot` is copied along, so `compare_with_godot.py` can compile the mutants:

    scripts/mutate_shaders.py /tmp/mutants ~/projects/game
    scripts/compare_with_godot.py --godot godot /tmp/mutants
"""

import argparse
import random
import re
import shutil
from pathlib import Path

TYPES = ["float", "int", "uint", "bool", "vec2", "vec3", "vec4", "ivec2", "mat3", "mat4"]
TYPE_PATTERN = re.compile(r"\b(float|int|uint|bool|vec[234]|ivec[234]|uvec[234]|mat[234])\b")
FLOAT_PATTERN = re.compile(r"\b\d+\.\d+\b")
INT_PATTERN = re.compile(r"(?<![\w.])\d+(?![\w.])")
SWIZZLE_PATTERN = re.compile(r"\.([xyzw]{1,4}|[rgba]{1,4})\b")
IDENTIFIER_PATTERN = re.compile(r"\b[a-z_][a-z0-9_]{2,}\b")
OPERATOR_PATTERN = re.compile(r"(?<=\s)(\+|-|\*|/|<|>|==|&&)(?=\s)")
RETURN_PATTERN = re.compile(r"\breturn\b[^;]*;")
OPERATORS = ["+", "-", "*", "/", "<", "==", "&&", "%", "<<"]


def replace_random_match(text, pattern, rng, replacement):
    matches = list(pattern.finditer(text))
    if not matches:
        return None

    match = rng.choice(matches)
    new_text = replacement(match)
    if new_text is None:
        return None
    return text[: match.start()] + new_text + text[match.end() :]


def change_type(text, rng):
    return replace_random_match(text, TYPE_PATTERN, rng, lambda match: rng.choice([t for t in TYPES if t != match.group(0)]))


def float_to_int(text, rng):
    return replace_random_match(text, FLOAT_PATTERN, rng, lambda match: match.group(0).split(".")[0])


def int_to_float(text, rng):
    return replace_random_match(text, INT_PATTERN, rng, lambda match: match.group(0) + ".0")


def change_swizzle(text, rng):
    def swizzle(match):
        components = match.group(1)
        pool = "xyzwq" if components[0] in "xyzw" else "rgbaq"
        return "." + "".join(rng.choice(pool) for _ in range(rng.randint(1, 4)))

    return replace_random_match(text, SWIZZLE_PATTERN, rng, swizzle)


def rename_identifier(text, rng):
    return replace_random_match(text, IDENTIFIER_PATTERN, rng, lambda match: match.group(0) + "_x")


def change_operator(text, rng):
    return replace_random_match(
        text, OPERATOR_PATTERN, rng, lambda match: rng.choice([o for o in OPERATORS if o != match.group(0)])
    )


def drop_return(text, rng):
    return replace_random_match(text, RETURN_PATTERN, rng, lambda match: ";")


MUTATIONS = [change_type, float_to_int, int_to_float, change_swizzle, rename_identifier, change_operator, drop_return]


def project_root(path):
    for directory in path.parents:
        if (directory / "project.godot").is_file():
            return directory
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--per-file", type=int, default=3)
    parser.add_argument("output", type=Path)
    parser.add_argument("directories", type=Path, nargs="+")
    arguments = parser.parse_args()

    rng = random.Random(arguments.seed)
    count = 0
    for directory in arguments.directories:
        for shader in sorted(directory.rglob("*.gdshader")):
            root = project_root(shader)
            if root is None:
                continue

            text = shader.read_text(errors="replace")
            project_output = arguments.output / root.name
            project_output.mkdir(parents=True, exist_ok=True)
            shutil.copy(root / "project.godot", project_output / "project.godot")
            for index in range(arguments.per_file):
                mutated = rng.choice(MUTATIONS)(text, rng)
                if mutated is None or mutated == text:
                    continue

                name = f"{shader.relative_to(root).as_posix().replace('/', '__')[:-9]}__{index}.gdshader"
                (project_output / name).write_text(mutated)
                count += 1

    print(f"wrote {count} mutants to {arguments.output}")


if __name__ == "__main__":
    main()
