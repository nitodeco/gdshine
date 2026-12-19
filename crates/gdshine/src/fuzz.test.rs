//! Feeds randomly mutated shaders through every stage, checking that nothing panics, parsing keeps every character,
//! and formatting is stable. Set `GDSHINE_FUZZ_ROUNDS` to run longer, and `GDSHINE_FUZZ_SEED` to vary the inputs.

use std::fs;
use std::path::Path;

use gdshine_linter::{NoIncludes, Source};

const DEFAULT_ROUNDS: usize = 300;
const DEFAULT_SEED: u64 = 0x5EED_CAFE;
/// Pieces of shader code spliced into inputs, chosen to reach unusual parser and analyzer paths.
const FRAGMENTS: &[&str] = &[
	"{",
	"}",
	"(",
	")",
	"[",
	"]",
	";",
	",",
	".",
	"?",
	":",
	"=",
	"==",
	"+=",
	"<<=",
	"++",
	"--",
	"!",
	"~",
	"#",
	"#define A(x) x\n",
	"#if 1\n",
	"#else\n",
	"#endif\n",
	"#include \"missing.gdshaderinc\"\n",
	"/*",
	"*/",
	"//",
	"\n",
	"\"",
	"1.0",
	"1",
	"0x1Fu",
	"1e5",
	".5",
	"true",
	"float",
	"vec3",
	"mat4",
	"sampler2D",
	"int[2]",
	"struct",
	"uniform",
	"varying",
	"const",
	"return",
	"discard",
	"break",
	"switch",
	"case 1:",
	"default:",
	"for",
	"while",
	"if",
	"else",
	"do",
	"in",
	"out",
	"inout",
	"flat",
	"highp",
	"shader_type",
	"render_mode",
	"stencil_mode",
	"UV",
	"TIME",
	"texture",
	"length()",
	".xyzw",
	"[0]",
	"f(",
	"S(",
	"\u{e9}",
	"\t",
	" ",
	"\r\n",
];

/// A small, seedable random number generator, so failures can be reproduced.
struct Random(u64);

impl Random {
	fn next(&mut self) -> u64 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		self.0
	}

	fn below(&mut self, limit: usize) -> usize {
		usize::try_from(self.next() % u64::try_from(limit.max(1)).unwrap_or(1)).unwrap_or(0)
	}
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
	(0..=index.min(text.len()))
		.rev()
		.find(|candidate| text.is_char_boundary(*candidate))
		.unwrap_or(0)
}

fn mutate(text: &str, random: &mut Random) -> String {
	let mut mutated = text.to_owned();
	for _ in 0..=random.below(4) {
		let start = floor_char_boundary(&mutated, random.below(mutated.len() + 1));
		let end = floor_char_boundary(&mutated, start + random.below(12));
		let end = end.max(start);
		match random.below(3) {
			0 => mutated.replace_range(start..end, ""),
			1 => mutated.insert_str(start, FRAGMENTS[random.below(FRAGMENTS.len())]),
			_ => mutated.replace_range(start..end, FRAGMENTS[random.below(FRAGMENTS.len())]),
		}
	}
	mutated
}

fn seed_shaders() -> Vec<String> {
	let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
	let directories = [
		"benchmarks/shaders",
		"crates/gdshine_linter/src/__test__/linter",
		"crates/gdshine_formatter/src/__test__/formatter",
		"crates/gdshine_semantic/src/analysis/__test__/shaders",
	];
	directories
		.iter()
		.flat_map(|directory| fs::read_dir(workspace.join(directory)).into_iter().flatten().flatten())
		.filter_map(|entry| fs::read_to_string(entry.path()).ok())
		.collect()
}

fn check_input(text: &str) {
	let parsed = gdshine_syntax::parse(text);
	assert_eq!(
		parsed.syntax().text().to_string(),
		text,
		"parsing keeps every character"
	);

	let source = Source {
		name: "fuzz.gdshader",
		text,
		resolver: &NoIncludes,
		is_include: false,
	};
	let diagnostics = gdshine_linter::check(&source).diagnostics;
	for diagnostic in &diagnostics {
		assert!(
			usize::from(diagnostic.range.end()) <= text.len(),
			"diagnostics point inside the text"
		);
	}
	if let Some(fixed) = gdshine_linter::apply_fixes(text, &diagnostics)
		&& parsed.errors().is_empty()
	{
		assert_eq!(
			gdshine_syntax::parse(&fixed).errors(),
			[],
			"fixes keep shaders valid: {text:?}"
		);
	}

	match gdshine_formatter::format(text) {
		Ok(formatted) => {
			let reformatted = gdshine_formatter::format(&formatted).expect("formatted shaders format again");
			assert_eq!(reformatted, formatted, "formatting is stable: {text:?}");
		}
		Err(error) => assert_ne!(
			error,
			gdshine_formatter::FormatError::ChangedMeaning,
			"formatting keeps every token: {text:?}"
		),
	}
}

#[test]
fn survives_mutated_shaders() {
	let rounds = std::env::var("GDSHINE_FUZZ_ROUNDS")
		.ok()
		.and_then(|rounds| rounds.parse().ok())
		.unwrap_or(DEFAULT_ROUNDS);
	let seed = std::env::var("GDSHINE_FUZZ_SEED")
		.ok()
		.and_then(|seed| seed.parse().ok())
		.unwrap_or(DEFAULT_SEED);
	let mut random = Random(seed | 1);
	let shaders = seed_shaders();
	assert!(!shaders.is_empty(), "seed shaders are found");

	for _ in 0..rounds {
		for shader in &shaders {
			check_input(&mutate(shader, &mut random));
		}
	}
}

/// Shaders that nest `depth` levels deep in every way the grammar allows, complete and cut off.
fn nested_shaders(depth: usize) -> Vec<String> {
	let in_function = |body: &str| format!("shader_type spatial;\nvoid fragment() {{\n{body}\n}}\n");
	let expressions = [
		format!("{}1.0{}", "(".repeat(depth), ")".repeat(depth)),
		format!("{}1.0{}", "sin(".repeat(depth), ")".repeat(depth)),
		format!("{}1.0", "-".repeat(depth)),
		format!("{}1.0", "true ? 1.0 : ".repeat(depth)),
		format!("1.0{}", " + 1.0".repeat(depth)),
		format!("vec4(1.0){}", ".xyzw".repeat(depth)),
		format!("1.0{}", " + (1.0".repeat(depth)),
		"sin(".repeat(depth),
		"(".repeat(depth),
		"vec4(1.0)[".repeat(depth),
	];
	let statements = [
		format!("{}{}", "{".repeat(depth), "}".repeat(depth)),
		"{".repeat(depth),
		format!("{}ALBEDO = vec3(0.0);", "if (true) ".repeat(depth)),
		format!("if (true) {{}}{}", " else if (true) {}".repeat(depth)),
		format!("{}ALBEDO = vec3(0.0);", "while (true) for (;;) ".repeat(depth / 2)),
	];

	expressions
		.iter()
		.map(|expression| in_function(&format!("\tfloat value = {expression};\n\tALBEDO = vec3(value);")))
		.chain(statements.iter().map(|statement| in_function(statement)))
		.collect()
}

#[test]
fn survives_deep_nesting() {
	for depth in [200, 300, 20_000] {
		for shader in nested_shaders(depth) {
			check_input(&shader);
		}
	}
}

#[test]
fn accepts_reasonably_deep_nesting() {
	let shaders = nested_shaders(200);
	let complete = [0, 1, 2, 3, 4, 5, 10, 12, 13, 14].map(|index| &shaders[index]);

	for shader in complete {
		assert_eq!(gdshine_syntax::parse(shader).errors(), [], "{shader}");
	}
}
