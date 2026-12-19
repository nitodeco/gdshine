use super::*;

fn kinds_and_texts(text: &str) -> Vec<(SyntaxKind, &str)> {
	let mut offset = 0;

	tokenize(text)
		.tokens
		.iter()
		.map(|token| {
			let length = usize::from(token.len);
			let token_text = &text[offset..offset + length];
			offset += length;
			(token.kind, token_text)
		})
		.filter(|(kind, _)| *kind != SyntaxKind::Whitespace)
		.collect()
}

#[test]
fn covers_the_whole_input() {
	let text = "shader_type spatial;\n// comment\nvoid fragment() { ALBEDO = vec3(1.0); } @";
	let total_length: usize = tokenize(text).tokens.iter().map(|token| usize::from(token.len)).sum();

	assert_eq!(total_length, text.len());
}

#[test]
fn lexes_keywords_identifiers_and_punctuation() {
	assert_eq!(
		kinds_and_texts("uniform vec4 color : source_color;"),
		[
			(SyntaxKind::UniformKw, "uniform"),
			(SyntaxKind::Ident, "vec4"),
			(SyntaxKind::Ident, "color"),
			(SyntaxKind::Colon, ":"),
			(SyntaxKind::Ident, "source_color"),
			(SyntaxKind::Semicolon, ";"),
		]
	);
}

#[test]
fn prefers_the_longest_operator() {
	assert_eq!(
		kinds_and_texts("a <<= b >> c++ != d"),
		[
			(SyntaxKind::Ident, "a"),
			(SyntaxKind::ShlEq, "<<="),
			(SyntaxKind::Ident, "b"),
			(SyntaxKind::Shr, ">>"),
			(SyntaxKind::Ident, "c"),
			(SyntaxKind::PlusPlus, "++"),
			(SyntaxKind::BangEq, "!="),
			(SyntaxKind::Ident, "d"),
		]
	);
}

#[test]
fn lexes_numbers() {
	assert_eq!(
		kinds_and_texts("1 2u 0xFF 0x1Fu 1.0 1. .5 1e5 1.5e-3 2.0f"),
		[
			(SyntaxKind::IntNumber, "1"),
			(SyntaxKind::IntNumber, "2u"),
			(SyntaxKind::IntNumber, "0xFF"),
			(SyntaxKind::IntNumber, "0x1Fu"),
			(SyntaxKind::FloatNumber, "1.0"),
			(SyntaxKind::FloatNumber, "1."),
			(SyntaxKind::FloatNumber, ".5"),
			(SyntaxKind::FloatNumber, "1e5"),
			(SyntaxKind::FloatNumber, "1.5e-3"),
			(SyntaxKind::FloatNumber, "2.0f"),
		]
	);
}

#[test]
fn reports_invalid_numbers() {
	let tokenized = tokenize("12abc");

	assert_eq!(tokenized.tokens.len(), 1);
	assert_eq!(tokenized.errors.len(), 1);
}

#[test]
fn lexes_comments() {
	assert_eq!(
		kinds_and_texts("a // line\n/* block\nstill */ b"),
		[
			(SyntaxKind::Ident, "a"),
			(SyntaxKind::LineComment, "// line"),
			(SyntaxKind::BlockComment, "/* block\nstill */"),
			(SyntaxKind::Ident, "b"),
		]
	);
}

#[test]
fn reports_unterminated_block_comments() {
	let tokenized = tokenize("a /* never closed");

	assert_eq!(tokenized.errors.len(), 1);
	assert_eq!(
		tokenized.tokens.last().map(|token| token.kind),
		Some(SyntaxKind::BlockComment)
	);
}

#[test]
fn lexes_preprocessor_directives_with_continuations() {
	assert_eq!(
		kinds_and_texts("#define TWICE(x) \\\n\t((x) * 2.0)\n  #include \"res://a.gdshaderinc\"\nfloat"),
		[
			(SyntaxKind::PreprocessorDirective, "#define TWICE(x) \\\n\t((x) * 2.0)"),
			(SyntaxKind::PreprocessorDirective, "#include \"res://a.gdshaderinc\""),
			(SyntaxKind::Ident, "float"),
		]
	);
}

#[test]
fn rejects_directives_in_the_middle_of_a_line() {
	let tokenized = tokenize("float a; #define B");

	assert!(
		tokenized
			.tokens
			.iter()
			.any(|token| token.kind == SyntaxKind::ErrorToken)
	);
	assert_eq!(tokenized.errors.len(), 1);
}

#[test]
fn lexes_strings() {
	assert_eq!(
		kinds_and_texts(r#"hint_enum("Fire", "Say \"hi\"")"#),
		[
			(SyntaxKind::Ident, "hint_enum"),
			(SyntaxKind::LParen, "("),
			(SyntaxKind::String, "\"Fire\""),
			(SyntaxKind::Comma, ","),
			(SyntaxKind::String, r#""Say \"hi\"""#),
			(SyntaxKind::RParen, ")"),
		]
	);
}

#[test]
fn reports_unterminated_strings() {
	let tokenized = tokenize("\"open\nnext");

	assert_eq!(tokenized.errors.len(), 1);
	assert_eq!(tokenized.tokens.first().map(|token| token.len), Some(TextSize::from(5)));
}

#[test]
fn reports_unknown_characters() {
	let tokenized = tokenize("a @ b");

	assert_eq!(tokenized.errors.len(), 1);
	assert!(
		tokenized
			.tokens
			.iter()
			.any(|token| token.kind == SyntaxKind::ErrorToken)
	);
}

#[test]
fn lexes_every_operator() {
	let operators = [
		("<<=", SyntaxKind::ShlEq),
		(">>=", SyntaxKind::ShrEq),
		("++", SyntaxKind::PlusPlus),
		("--", SyntaxKind::MinusMinus),
		("<<", SyntaxKind::Shl),
		(">>", SyntaxKind::Shr),
		("&&", SyntaxKind::AmpAmp),
		("||", SyntaxKind::PipePipe),
		("==", SyntaxKind::EqEq),
		("!=", SyntaxKind::BangEq),
		("<=", SyntaxKind::LtEq),
		(">=", SyntaxKind::GtEq),
		("+=", SyntaxKind::PlusEq),
		("-=", SyntaxKind::MinusEq),
		("*=", SyntaxKind::StarEq),
		("/=", SyntaxKind::SlashEq),
		("%=", SyntaxKind::PercentEq),
		("&=", SyntaxKind::AmpEq),
		("|=", SyntaxKind::PipeEq),
		("^=", SyntaxKind::CaretEq),
		("(", SyntaxKind::LParen),
		(")", SyntaxKind::RParen),
		("[", SyntaxKind::LBracket),
		("]", SyntaxKind::RBracket),
		("{", SyntaxKind::LBrace),
		("}", SyntaxKind::RBrace),
		(";", SyntaxKind::Semicolon),
		(",", SyntaxKind::Comma),
		(".", SyntaxKind::Dot),
		(":", SyntaxKind::Colon),
		("?", SyntaxKind::Question),
		("+", SyntaxKind::Plus),
		("-", SyntaxKind::Minus),
		("*", SyntaxKind::Star),
		("/", SyntaxKind::Slash),
		("%", SyntaxKind::Percent),
		("&", SyntaxKind::Amp),
		("|", SyntaxKind::Pipe),
		("^", SyntaxKind::Caret),
		("~", SyntaxKind::Tilde),
		("!", SyntaxKind::Bang),
		("<", SyntaxKind::Lt),
		(">", SyntaxKind::Gt),
		("=", SyntaxKind::Eq),
	];

	for (text, kind) in operators {
		assert_eq!(kinds_and_texts(text), [(kind, text)], "{text}");
	}
}

#[test]
fn skips_byte_order_mark() {
	let text = "\u{feff}shader_type spatial;";
	let tokenized = tokenize(text);

	assert_eq!(tokenized.errors, []);
	assert_eq!(
		kinds_and_texts(text),
		[
			(SyntaxKind::ShaderTypeKw, "shader_type"),
			(SyntaxKind::Ident, "spatial"),
			(SyntaxKind::Semicolon, ";"),
		]
	);
}
