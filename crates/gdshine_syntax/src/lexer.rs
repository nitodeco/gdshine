use text_size::{TextRange, TextSize};

use crate::{SyntaxError, SyntaxKind};

const BYTE_ORDER_MARK: char = '\u{feff}';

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

fn is_identifier_byte(byte: u8) -> bool {
	byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Splits a shader into tokens. Never fails: text it doesn't recognise becomes error tokens.
#[must_use]
pub fn tokenize(text: &str) -> Tokenized {
	let mut lexer = Lexer {
		text,
		bytes: text.as_bytes(),
		position: 0,
		is_at_line_start: true,
		tokenized: Tokenized {
			tokens: Vec::with_capacity(text.len() / 3 + 1),
			errors: Vec::new(),
		},
	};

	// Godot skips a byte order mark, which some editors put at the start of a file.
	if text.starts_with(BYTE_ORDER_MARK) {
		lexer.position = BYTE_ORDER_MARK.len_utf8();
		lexer.tokenized.tokens.push(Token {
			kind: SyntaxKind::Whitespace,
			len: text_size(lexer.position),
		});
	}

	while lexer.position < text.len() {
		lexer.next_token();
	}

	lexer.tokenized
}

struct Lexer<'a> {
	text: &'a str,
	bytes: &'a [u8],
	position: usize,
	is_at_line_start: bool,
	tokenized: Tokenized,
}

impl Lexer<'_> {
	/// The byte `offset` bytes after the current position, or 0 past the end of the input.
	fn peek(&self, offset: usize) -> u8 {
		self.bytes.get(self.position + offset).copied().unwrap_or(0)
	}

	fn next_token(&mut self) {
		use SyntaxKind as Kind;

		let start = self.position;
		let first = self.bytes[start];
		let second = self.peek(1);
		let with_equals = |single: Kind, with_equals: Kind| {
			if second == b'=' { (2, with_equals) } else { (1, single) }
		};

		let (length, kind) = match first {
			b' ' | b'\t'..=b'\r' => {
				self.whitespace();
				return;
			}
			b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
				let length = self.bytes[start..]
					.iter()
					.position(|&byte| !is_identifier_byte(byte))
					.unwrap_or(self.bytes.len() - start);
				let kind = Kind::from_keyword(&self.text[start..start + length]).unwrap_or(Kind::Ident);
				(length, kind)
			}
			b'0'..=b'9' => (0, self.number(start)),
			b'.' if second.is_ascii_digit() => (0, self.number(start)),
			b'/' if second == b'/' => {
				let length = self.bytes[start..]
					.iter()
					.position(|&byte| byte == b'\n')
					.unwrap_or(self.bytes.len() - start);
				(length, Kind::LineComment)
			}
			b'/' if second == b'*' => (0, self.block_comment(start)),
			b'#' if self.is_at_line_start => {
				self.preprocessor_directive();
				(0, Kind::PreprocessorDirective)
			}
			b'"' => (0, self.string(start)),
			b'(' => (1, Kind::LParen),
			b')' => (1, Kind::RParen),
			b'[' => (1, Kind::LBracket),
			b']' => (1, Kind::RBracket),
			b'{' => (1, Kind::LBrace),
			b'}' => (1, Kind::RBrace),
			b';' => (1, Kind::Semicolon),
			b',' => (1, Kind::Comma),
			b'.' => (1, Kind::Dot),
			b':' => (1, Kind::Colon),
			b'?' => (1, Kind::Question),
			b'~' => (1, Kind::Tilde),
			b'+' if second == b'+' => (2, Kind::PlusPlus),
			b'+' => with_equals(Kind::Plus, Kind::PlusEq),
			b'-' if second == b'-' => (2, Kind::MinusMinus),
			b'-' => with_equals(Kind::Minus, Kind::MinusEq),
			b'*' => with_equals(Kind::Star, Kind::StarEq),
			b'/' => with_equals(Kind::Slash, Kind::SlashEq),
			b'%' => with_equals(Kind::Percent, Kind::PercentEq),
			b'^' => with_equals(Kind::Caret, Kind::CaretEq),
			b'!' => with_equals(Kind::Bang, Kind::BangEq),
			b'=' => with_equals(Kind::Eq, Kind::EqEq),
			b'&' if second == b'&' => (2, Kind::AmpAmp),
			b'&' => with_equals(Kind::Amp, Kind::AmpEq),
			b'|' if second == b'|' => (2, Kind::PipePipe),
			b'|' => with_equals(Kind::Pipe, Kind::PipeEq),
			b'<' if second == b'<' && self.peek(2) == b'=' => (3, Kind::ShlEq),
			b'<' if second == b'<' => (2, Kind::Shl),
			b'<' => with_equals(Kind::Lt, Kind::LtEq),
			b'>' if second == b'>' && self.peek(2) == b'=' => (3, Kind::ShrEq),
			b'>' if second == b'>' => (2, Kind::Shr),
			b'>' => with_equals(Kind::Gt, Kind::GtEq),
			_ => {
				let character = self.text[start..]
					.chars()
					.next()
					.expect("next_token is only called before the end of the input");
				if character.is_whitespace() {
					self.whitespace();
					return;
				}

				self.position += character.len_utf8();
				let message = if character == '#' {
					"preprocessor directives must start on their own line".to_owned()
				} else {
					format!("unexpected character `{character}`")
				};
				self.error(message, start);
				(0, Kind::ErrorToken)
			}
		};

		self.position += length;
		self.is_at_line_start = false;
		self.tokenized.tokens.push(Token {
			kind,
			len: text_size(self.position - start),
		});
	}

	/// Reads whitespace up to the next token. A line break in it puts the next token at the start of a line.
	fn whitespace(&mut self) {
		let start = self.position;
		let mut has_line_break = false;
		while let Some(&byte) = self.bytes.get(self.position) {
			match byte {
				b'\n' => {
					has_line_break = true;
					self.position += 1;
				}
				b' ' | b'\t'..=b'\r' => self.position += 1,
				0x80.. => {
					let maybe_whitespace = self.text[self.position..]
						.chars()
						.next()
						.filter(|character| character.is_whitespace());
					let Some(character) = maybe_whitespace else {
						break;
					};
					self.position += character.len_utf8();
				}
				_ => break,
			}
		}

		self.is_at_line_start |= has_line_break;
		self.tokenized.tokens.push(Token {
			kind: SyntaxKind::Whitespace,
			len: text_size(self.position - start),
		});
	}

	fn eat_while(&mut self, predicate: impl Fn(u8) -> bool) {
		let rest = &self.bytes[self.position..];
		self.position += rest.iter().position(|&byte| !predicate(byte)).unwrap_or(rest.len());
	}

	fn block_comment(&mut self, start: usize) -> SyntaxKind {
		if let Some(end) = self.text[start + 2..].find("*/") {
			self.position += end + 4;
		} else {
			self.position = self.text.len();
			self.error("unterminated block comment", start);
		}

		SyntaxKind::BlockComment
	}

	fn preprocessor_directive(&mut self) {
		loop {
			self.eat_while(|byte| byte != b'\n');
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
		let maybe_end = self.bytes[self.position..].iter().position(|&byte| {
			let ends_string = byte == b'\n' || (byte == b'"' && !is_escaped);
			is_escaped = byte == b'\\' && !is_escaped;
			ends_string
		});

		match maybe_end {
			Some(end) if self.bytes[self.position + end] == b'"' => self.position += end + 1,
			Some(end) => {
				self.position += end;
				self.error("unterminated string", start);
			}
			None => {
				self.position = self.bytes.len();
				self.error("unterminated string", start);
			}
		}

		SyntaxKind::String
	}

	fn number(&mut self, start: usize) -> SyntaxKind {
		let is_hex = self.peek(0) == b'0' && matches!(self.peek(1), b'x' | b'X');
		let mut is_float = false;

		if is_hex {
			self.position += 2;
			self.eat_while(|byte| byte.is_ascii_hexdigit());
		} else {
			self.eat_while(|byte| byte.is_ascii_digit());
			if self.peek(0) == b'.' {
				is_float = true;
				self.position += 1;
				self.eat_while(|byte| byte.is_ascii_digit());
			}

			let has_exponent = matches!(self.peek(0), b'e' | b'E')
				&& match self.peek(1) {
					b'+' | b'-' => self.peek(2).is_ascii_digit(),
					byte => byte.is_ascii_digit(),
				};
			if has_exponent {
				is_float = true;
				self.position += 2;
				self.eat_while(|byte| byte.is_ascii_digit());
			}
		}

		let has_suffix = if is_float {
			matches!(self.peek(0), b'f' | b'F')
		} else {
			matches!(self.peek(0), b'u' | b'U')
		};
		if has_suffix {
			self.position += 1;
		}

		if is_identifier_byte(self.peek(0)) {
			self.eat_while(is_identifier_byte);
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
