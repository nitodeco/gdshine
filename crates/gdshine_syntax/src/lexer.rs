use rowan::{TextRange, TextSize};

use crate::{SyntaxError, SyntaxKind};

/// One token of the input. Tokens cover the whole input without gaps, trivia included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
	pub kind: SyntaxKind,
	pub len: TextSize,
}

/// The tokens of a shader and the problems found while splitting it into tokens.
#[derive(Debug, Default)]
pub struct Tokenized {
	pub tokens: Vec<Token>,
	pub errors: Vec<SyntaxError>,
}

const PUNCTUATION_BY_TEXT: &[(&str, SyntaxKind)] = &[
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

/// Splits a shader into tokens. Never fails: text it doesn't recognise becomes error tokens.
#[must_use]
pub fn tokenize(text: &str) -> Tokenized {
	let mut lexer = Lexer {
		text,
		position: 0,
		is_at_line_start: true,
		tokenized: Tokenized::default(),
	};

	while lexer.position < text.len() {
		lexer.next_token();
	}

	lexer.tokenized
}

struct Lexer<'a> {
	text: &'a str,
	position: usize,
	is_at_line_start: bool,
	tokenized: Tokenized,
}

impl Lexer<'_> {
	fn rest(&self) -> &str {
		&self.text[self.position..]
	}

	fn next_token(&mut self) {
		let start = self.position;
		let rest = self.rest();
		let mut characters = rest.chars();
		let first_character = characters
			.next()
			.expect("next_token is only called before the end of the input");
		let second_character = characters.next();

		let kind = if first_character.is_whitespace() {
			self.eat_while(char::is_whitespace);
			SyntaxKind::Whitespace
		} else if rest.starts_with("//") {
			self.eat_while(|character| character != '\n');
			SyntaxKind::LineComment
		} else if rest.starts_with("/*") {
			self.block_comment(start)
		} else if first_character == '#' && self.is_at_line_start {
			self.preprocessor_directive();
			SyntaxKind::PreprocessorDirective
		} else if first_character == '"' {
			self.string(start)
		} else if first_character.is_ascii_digit()
			|| (first_character == '.' && second_character.is_some_and(|character| character.is_ascii_digit()))
		{
			self.number(start)
		} else if first_character.is_ascii_alphabetic() || first_character == '_' {
			self.eat_while(|character| character.is_ascii_alphanumeric() || character == '_');
			SyntaxKind::from_keyword(&self.text[start..self.position]).unwrap_or(SyntaxKind::Ident)
		} else if let Some((punctuation, kind)) = PUNCTUATION_BY_TEXT
			.iter()
			.find(|(punctuation, _)| rest.starts_with(punctuation))
		{
			self.position += punctuation.len();
			*kind
		} else {
			self.position += first_character.len_utf8();
			let message = if first_character == '#' {
				"preprocessor directives must start on their own line".to_owned()
			} else {
				format!("unexpected character `{first_character}`")
			};
			self.error(message, start);
			SyntaxKind::ErrorToken
		};

		let token_text = &self.text[start..self.position];
		self.is_at_line_start = match kind {
			SyntaxKind::Whitespace => self.is_at_line_start || token_text.contains('\n'),
			_ => false,
		};
		self.tokenized.tokens.push(Token {
			kind,
			len: text_size(token_text.len()),
		});
	}

	fn eat_while(&mut self, predicate: impl Fn(char) -> bool) {
		let length = self
			.rest()
			.char_indices()
			.find(|&(_, character)| !predicate(character))
			.map_or(self.rest().len(), |(index, _)| index);
		self.position += length;
	}

	fn block_comment(&mut self, start: usize) -> SyntaxKind {
		if let Some(end) = self.rest()[2..].find("*/") {
			self.position += end + 4;
		} else {
			self.position = self.text.len();
			self.error("unterminated block comment", start);
		}

		SyntaxKind::BlockComment
	}

	fn preprocessor_directive(&mut self) {
		loop {
			self.eat_while(|character| character != '\n');
			let is_continued = self.text[..self.position].trim_end_matches('\r').ends_with('\\');
			if !is_continued || self.position >= self.text.len() {
				break;
			}

			self.position += 1;
		}
	}

	fn string(&mut self, start: usize) -> SyntaxKind {
		self.position += 1;
		let mut is_escaped = false;
		let maybe_end = self.rest().char_indices().find_map(|(index, character)| {
			if character == '\n' {
				return Some(None);
			}

			let is_closing_quote = character == '"' && !is_escaped;
			is_escaped = character == '\\' && !is_escaped;

			is_closing_quote.then_some(Some(index))
		});

		if let Some(index) = maybe_end.flatten() {
			self.position += index + 1;
		} else {
			self.eat_while(|character| character != '\n');
			self.error("unterminated string", start);
		}

		SyntaxKind::String
	}

	fn number(&mut self, start: usize) -> SyntaxKind {
		let rest = self.rest();
		let is_hex = rest.starts_with("0x") || rest.starts_with("0X");
		let mut is_float = false;

		if is_hex {
			self.position += 2;
			self.eat_while(|character| character.is_ascii_hexdigit());
		} else {
			self.eat_while(|character| character.is_ascii_digit());
			if self.rest().starts_with('.') {
				is_float = true;
				self.position += 1;
				self.eat_while(|character| character.is_ascii_digit());
			}

			let mut exponent = self.rest().chars();
			let has_exponent = matches!(exponent.next(), Some('e' | 'E'))
				&& match exponent.next() {
					Some('+' | '-') => exponent.next().is_some_and(|character| character.is_ascii_digit()),
					Some(character) => character.is_ascii_digit(),
					None => false,
				};
			if has_exponent {
				is_float = true;
				self.position += 1;
				if self.rest().starts_with(['+', '-']) {
					self.position += 1;
				}
				self.eat_while(|character| character.is_ascii_digit());
			}
		}

		let suffixes: &[char] = if is_float { &['f', 'F'] } else { &['u', 'U'] };
		if self.rest().starts_with(suffixes) {
			self.position += 1;
		}

		if self
			.rest()
			.starts_with(|character: char| character.is_ascii_alphanumeric() || character == '_')
		{
			self.eat_while(|character| character.is_ascii_alphanumeric() || character == '_');
			self.error("invalid number", start);
		}

		if is_float {
			SyntaxKind::FloatNumber
		} else {
			SyntaxKind::IntNumber
		}
	}

	fn error(&mut self, message: impl Into<String>, start: usize) {
		let range = TextRange::new(text_size(start), text_size(self.position));
		self.tokenized.errors.push(SyntaxError::new(message, range));
	}
}

pub(crate) fn text_size(length: usize) -> TextSize {
	TextSize::try_from(length).expect("shader files are smaller than 4 GiB")
}

#[cfg(test)]
#[path = "lexer.test.rs"]
mod tests;
