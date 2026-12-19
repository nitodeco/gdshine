#!/usr/bin/env bash
# Benchmarks gdshine check and format --check with hyperfine.
#
# Usage: benchmarks/run.sh [directory...]
#
# Without arguments it measures a generated set of shaders: COPIES copies (default 100) of benchmarks/shaders.
# Pass directories to measure those instead, for example a Godot project.
set -euo pipefail

if ! command -v hyperfine > /dev/null; then
	echo "error: hyperfine is required: https://github.com/sharkdp/hyperfine" >&2
	exit 2
fi

repository_root="$(cd "$(dirname "$0")/.." && pwd)"
cargo build --release --quiet --manifest-path "$repository_root/Cargo.toml"
gdshine="$repository_root/target/release/gdshine"

cache_dir="$(mktemp -d)"
export GDSHINE_CACHE_DIR="$cache_dir"

directories=("$@")
if [ ${#directories[@]} -eq 0 ]; then
	generated="$(mktemp -d)"
	trap 'rm -rf "$generated" "$cache_dir"' EXIT
	for copy in $(seq 1 "${COPIES:-100}"); do
		cp -R "$repository_root/benchmarks/shaders" "$generated/copy_$copy"
	done
	directories=("$generated")
else
	trap 'rm -rf "$cache_dir"' EXIT
fi

peak_memory_in_kb() {
	if /usr/bin/time -l true > /dev/null 2>&1; then
		/usr/bin/time -l "$@" 2>&1 > /dev/null | awk '/maximum resident set size/ { print int($1 / 1024) }'
	else
		/usr/bin/time -v "$@" 2>&1 > /dev/null | awk -F': ' '/Maximum resident set size/ { print $2 }'
	fi
}

echo "gdshine $("$gdshine" --version | cut -d' ' -f2), binary $(($(wc -c < "$gdshine") / 1024)) KB"

for directory in "${directories[@]}"; do
	file_count="$(find "$directory" -type f \( -name '*.gdshader' -o -name '*.gdshaderinc' \) | wc -l | tr -d ' ')"
	line_count="$(find "$directory" -type f \( -name '*.gdshader' -o -name '*.gdshaderinc' \) -exec cat {} + | wc -l | tr -d ' ')"
	echo
	echo "$directory: $file_count files, $line_count lines"
	echo "Peak memory (cold): check $(peak_memory_in_kb "$gdshine" check --no-cache "$directory") KB, format --check $(peak_memory_in_kb "$gdshine" format --check --no-cache "$directory") KB"

	hyperfine --warmup 3 --ignore-failure --style basic \
		--command-name "check (cold)" "$gdshine check --no-cache '$directory'" \
		--command-name "check (cached)" "$gdshine check '$directory'" \
		--command-name "format --check (cold)" "$gdshine format --check --no-cache '$directory'" \
		--command-name "format --check (cached)" "$gdshine format --check '$directory'"
done
