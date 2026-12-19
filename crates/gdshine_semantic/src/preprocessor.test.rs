use std::collections::HashMap;

use super::{IncludeResolver, NoIncludes, preprocess};

struct FakeFiles(HashMap<&'static str, &'static str>);

impl IncludeResolver for FakeFiles {
	fn resolve(&self, _from_file: &str, include: &str) -> Option<(String, String)> {
		self.0.get(include).map(|text| (include.to_owned(), (*text).to_owned()))
	}
}

fn squeeze(text: &str) -> String {
	text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn expands_object_and_function_macros() {
	let source = "#define SCALE 2.0\n#define DOUBLE(x) ((x) * SCALE)\nfloat a = DOUBLE(1.0 + 2.0);\n";
	let preprocessed = preprocess("main", source, &NoIncludes);

	assert_eq!(preprocessed.errors, []);
	assert_eq!(squeeze(&preprocessed.text), "float a = ( ( 1.0 + 2.0 ) * 2.0 );");
}

#[test]
fn evaluates_conditionals() {
	let source = "#define FAST\n#ifdef FAST\nint a;\n#else\nint b;\n#endif\n#if defined(SLOW) || CURRENT_RENDERER == RENDERER_FORWARD_PLUS\nint c;\n#elif 1\nint d;\n#endif\n#ifndef FAST\nint e;\n#endif\n";
	let preprocessed = preprocess("main", source, &NoIncludes);

	assert_eq!(preprocessed.errors, []);
	assert_eq!(squeeze(&preprocessed.text), "int a; int c;");
}

#[test]
fn pastes_tokens() {
	let source = "#define FIELD(name) value_##name\nfloat FIELD(x);\n";
	let preprocessed = preprocess("main", source, &NoIncludes);

	assert_eq!(squeeze(&preprocessed.text), "float value_x;");
}

#[test]
fn includes_files_once() {
	let files = FakeFiles(HashMap::from([(
		"common.gdshaderinc",
		"float shared() { return 1.0; }\n",
	)]));
	let source = "#include \"common.gdshaderinc\"\n#include \"common.gdshaderinc\"\nvoid f() {}\n";
	let preprocessed = preprocess("main", source, &files);

	assert_eq!(preprocessed.errors, []);
	assert_eq!(preprocessed.files.len(), 2);
	assert_eq!(
		squeeze(&preprocessed.text),
		"float shared() { return 1.0; } void f() {}"
	);
}

#[test]
fn reports_problems() {
	let source =
		"#include \"missing.gdshaderinc\"\n#define A 1\n#define A 2\n#if\n#endif\n#endif\n#bogus\n#ifdef OPEN\n";
	let messages: Vec<String> = preprocess("main", source, &NoIncludes)
		.errors
		.into_iter()
		.map(|error| error.message)
		.collect();

	assert_eq!(
		messages,
		[
			"Shader include file does not exist: missing.gdshaderinc",
			"Macro redefinition.",
			"Missing condition.",
			"Unmatched 'endif' directive.",
			"Unknown directive.",
			"Unmatched conditional statement.",
		]
	);
}

#[test]
fn maps_output_back_to_source() {
	let source = "#define SIZE 4\nint values[SIZE];\n";
	let preprocessed = preprocess("main", source, &NoIncludes);
	let values_start = preprocessed.text.find("values").expect("values is in the output");
	let size_start = preprocessed.text.find('4').expect("the expansion is in the output");

	let values_location = preprocessed.source_location(values_start..values_start + 6);
	assert_eq!(&source[values_location.range], "values");
	let size_location = preprocessed.source_location(size_start..size_start + 1);
	assert_eq!(&source[size_location.range], "SIZE");
}

#[test]
fn expands_macro_called_in_its_own_arguments() {
	let source = "#define ADD(a, b) ((a) + (b))\nfloat a = ADD(ADD(1.0, 2.0), ADD(3.0, 4.0));\n";
	let preprocessed = preprocess("main", source, &NoIncludes);

	assert_eq!(preprocessed.errors, []);
	assert_eq!(
		squeeze(&preprocessed.text),
		"float a = ( ( ( ( 1.0 ) + ( 2.0 ) ) ) + ( ( ( 3.0 ) + ( 4.0 ) ) ) );"
	);
}

#[test]
fn ignores_comments_after_directives() {
	let files = FakeFiles(HashMap::from([("res://noise.gdshaderinc", "float noise;\n")]));
	let source = "#include \"res://noise.gdshaderinc\" // shared\n#define FAST /* for now */\n#ifdef FAST // always\nint a;\n#endif /* FAST */\n";
	let preprocessed = preprocess("main", source, &files);

	assert_eq!(preprocessed.errors, []);
	assert_eq!(squeeze(&preprocessed.text), "float noise; int a;");
}

#[test]
fn stops_expanding_macros_that_grow_without_end() {
	let defines = (1..40)
		.map(|level| format!("#define GROW{level} GROW{} + GROW{}\n", level - 1, level - 1))
		.collect::<Vec<String>>()
		.concat();
	let source = format!("#define GROW0 1.0\n{defines}float a = GROW39;\n");
	let preprocessed = preprocess("main", &source, &NoIncludes);

	let messages: Vec<&str> = preprocessed.errors.iter().map(|error| error.message.as_str()).collect();
	assert_eq!(messages, ["Macro expansion limit exceeded."]);
}

#[test]
fn validates_directive_arguments_and_pasting() {
	let cases = [
		("#if 0\n#else\n#elif 1\n#endif\n", "Unmatched 'elif' directive."),
		("#if 0\n#else extra\n#endif\n", "Invalid 'else' directive."),
		("#if 0\n#endif extra\n", "Invalid 'endif' directive."),
		("#ifdef\n#endif\n", "Invalid 'ifdef' directive."),
		("#ifdef A B\n#endif\n", "Invalid 'ifdef' directive."),
		("#undef\n", "Invalid 'undef' directive."),
		("#define A 1\n#undef A B\n", "Invalid 'undef' directive."),
		("#pragma bogus\n", "Invalid 'pragma' directive."),
		("#define F(123) 1\n", "Invalid argument name."),
		("#define F(a b) (a)\n", "Expected a comma in the macro argument list."),
		(
			"#define BAD ##foo\n",
			"'##' must not appear at beginning of macro expansion.",
		),
		("#define BAD foo##\n", "'##' must not appear at end of macro expansion."),
	];
	for (source, expected) in cases {
		let messages: Vec<String> = preprocess("main", source, &NoIncludes)
			.errors
			.into_iter()
			.map(|error| error.message)
			.collect();
		assert!(
			messages.iter().any(|message| message == expected),
			"expected {expected:?} for {source:?}, got {messages:?}"
		);
	}

	assert_eq!(
		preprocess("main", "#pragma disable_preprocessor\n", &NoIncludes).errors,
		[]
	);
}

#[test]
fn detects_cyclic_includes_while_allowing_diamond_includes() {
	let cyclic = FakeFiles(HashMap::from([
		("a.gdshaderinc", "#include \"b.gdshaderinc\"\n"),
		("b.gdshaderinc", "#include \"a.gdshaderinc\"\n"),
	]));
	let cyclic_errors: Vec<String> = preprocess("main", "#include \"a.gdshaderinc\"\n", &cyclic)
		.errors
		.into_iter()
		.map(|error| error.message)
		.collect();
	assert!(
		cyclic_errors
			.iter()
			.any(|message| message.contains("Cyclic include found")),
		"got {cyclic_errors:?}"
	);

	let diamond = FakeFiles(HashMap::from([
		("common.gdshaderinc", "float shared() { return 1.0; }\n"),
		("left.gdshaderinc", "#include \"common.gdshaderinc\"\n"),
		("right.gdshaderinc", "#include \"common.gdshaderinc\"\n"),
	]));
	let diamond_out = preprocess(
		"main",
		"#include \"left.gdshaderinc\"\n#include \"right.gdshaderinc\"\n",
		&diamond,
	);
	assert_eq!(diamond_out.errors, []);
}
