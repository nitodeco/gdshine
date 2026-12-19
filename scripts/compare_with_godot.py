#!/usr/bin/env python3
"""Compares gdshine's errors with Godot's shader compiler on every shader under a directory.

Usage: scripts/compare_with_godot.py --godot <godot binary> [--gdshine <gdshine binary>] <directory>...

Each shader is compiled by Godot headless, inside the Godot project that contains it (the nearest directory with a
project.godot), so `res://` includes resolve. Include files (.gdshaderinc) aren't compiled on their own, as in Godot.
A shader agrees when both tools accept it, or both reject it; the line of the first error is compared too.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

REPOSITORY_ROOT = Path(__file__).resolve().parent.parent
COMPILE_SCRIPT = REPOSITORY_ROOT / "scripts/godot_compile.gd"
BATCH_SIZE = 200


def project_root(path):
    for directory in path.parents:
        if (directory / "project.godot").is_file():
            return directory
    return None


def godot_results(godot, shaders):
    """The first Godot error for each shader as (line, message), or None when it compiles."""
    results = {}
    shaders_by_project = {}
    for shader in shaders:
        root = project_root(shader)
        if root is None:
            print(f"skipping {shader}: not inside a Godot project", file=sys.stderr)
            continue
        shaders_by_project.setdefault(root, []).append(shader)

    for root, project_shaders in shaders_by_project.items():
        for start in range(0, len(project_shaders), BATCH_SIZE):
            batch = project_shaders[start : start + BATCH_SIZE]
            resource_paths = ["res://" + shader.relative_to(root).as_posix() for shader in batch]
            completed = subprocess.run(
                [godot, "--headless", "--path", str(root), "--script", str(COMPILE_SCRIPT), "--", *resource_paths],
                capture_output=True,
                text=True,
                check=False,
            )
            results.update(parse_godot_output(completed.stderr, root))
    return results


def parse_godot_output(output, root):
    results = {}
    current = None
    for line in output.splitlines():
        if line.startswith("@@gdshine-begin "):
            current = root / line.removeprefix("@@gdshine-begin res://")
            results[current] = None
        elif line.startswith("@@gdshine-end "):
            current = None
        elif current is not None and results[current] is None:
            if match := re.match(r"SHADER ERROR: (.*)", line):
                results[current] = [None, match.group(1)]
        elif current is not None and results[current] is not None and results[current][0] is None:
            if match := re.search(r"at: .*\(.*:(\d+)\)", line):
                results[current][0] = int(match.group(1))
    return {path: (tuple(result) if result else None) for path, result in results.items()}


def gdshine_results(gdshine, shaders):
    """The first gdshine error for each shader as (line, message), or None when it has no errors."""
    completed = subprocess.run(
        [gdshine, "check", *map(str, shaders)],
        capture_output=True,
        text=True,
        check=False,
        env={"NO_COLOR": "1", "PATH": ""},
    )
    results = {shader: None for shader in shaders}
    pending_message = None
    for line in completed.stdout.splitlines():
        if match := re.match(r"error(?:\[[\w-]+\])?: (.*)", line):
            pending_message = match.group(1)
        elif pending_message is not None and (match := re.match(r"\s*--> (.*):(\d+):\d+$", line)):
            path = Path(match.group(1)).resolve()
            if results.get(path) is None and path in results:
                results[path] = (int(match.group(2)), pending_message)
            pending_message = None
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__.strip().splitlines()[0])
    parser.add_argument("--godot", required=True)
    parser.add_argument("--gdshine", default=str(REPOSITORY_ROOT / "target/release/gdshine"))
    parser.add_argument("--verbose", action="store_true", help="list every disagreement")
    parser.add_argument("--lines", action="store_true", help="also list errors both report on different lines")
    parser.add_argument("directories", nargs="+", type=Path)
    arguments = parser.parse_args()

    shaders = sorted(
        path.resolve() for directory in arguments.directories for path in directory.rglob("*.gdshader") if path.is_file()
    )
    godot = godot_results(arguments.godot, shaders)
    gdshine = gdshine_results(arguments.gdshine, list(godot))

    agreements = 0
    same_line = 0
    disagreements = []
    line_mismatches = []
    for shader, godot_error in godot.items():
        gdshine_error = gdshine.get(shader)
        if (godot_error is None) == (gdshine_error is None):
            agreements += 1
            if godot_error is None or godot_error[0] == gdshine_error[0]:
                same_line += 1
            else:
                line_mismatches.append((shader, godot_error, gdshine_error))
        else:
            disagreements.append((shader, godot_error, gdshine_error))

    rejected = sum(1 for error in godot.values() if error is not None)
    print(f"{len(godot)} shaders, {rejected} rejected by Godot")
    print(f"agree on {agreements} ({agreements * 100 // max(len(godot), 1)}%), same first error line on {same_line}")
    for shader, godot_error, gdshine_error in disagreements if arguments.verbose else disagreements[:20]:
        print(f"\n{shader}\n  godot:   {godot_error}\n  gdshine: {gdshine_error}")
    for shader, godot_error, gdshine_error in line_mismatches if arguments.lines else []:
        print(f"\n{shader} (different line)\n  godot:   {godot_error}\n  gdshine: {gdshine_error}")

    sys.exit(1 if disagreements else 0)


if __name__ == "__main__":
    main()
