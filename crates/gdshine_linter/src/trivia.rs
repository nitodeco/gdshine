//! Facts about a shader's comments and directives, gathered in one walk over its tokens.

use gdshine_syntax::{SyntaxKind, SyntaxNode, TextRange, TextSize};

use crate::{Diagnostic, Rule};

/// The comment prefix that suppresses diagnostics.
const SUPPRESSION_PREFIX: &str = "gdshine-ignore";

/// A `// gdshine-ignore` comment.
struct Suppression {
	/// Where the comment starts.
	offset: TextSize,
	/// Whether the comment is on a line of its own, so it applies to the next line rather than its own.
	is_own_line: bool,
	rules: SuppressedRules,
}

enum SuppressedRules {
	All,
	Only(Vec<Rule>),
}

#[derive(Default)]
pub(crate) struct Trivia<'t> {
	/// The preprocessor directives.
	directives: Vec<&'t str>,
	/// Whether the shader includes another file.
	pub(crate) has_include: bool,
	/// The names `#define` directives define, with where they are.
	pub(crate) macro_names: Vec<(&'t str, TextRange)>,
	suppressions: Vec<Suppression>,
}

/// The name a `#define` directive at `offset` defines, and where the name is.
fn defined_macro(directive: &str, offset: TextSize) -> Option<(&str, TextRange)> {
	let after_hash = directive.strip_prefix('#')?;
	let after_keyword = after_hash.trim_start().strip_prefix("define")?;
	let name_start = directive.len() - after_keyword.trim_start().len();
	let rest = &directive[name_start..];
	let name = &rest[..rest.bytes().take_while(|&byte| is_word_byte(byte)).count()];
	if name.is_empty() {
		return None;
	}

	let start = offset + TextSize::try_from(name_start).ok()?;
	let range = TextRange::at(start, TextSize::try_from(name.len()).ok()?);
	Some((name, range))
}

impl<'t> Trivia<'t> {
	pub(crate) fn scan(root: &SyntaxNode<'t>) -> Self {
		let mut trivia = Trivia::default();
		let mut is_at_line_start = true;
		for token in root.tokens() {
			let kind = token.kind();
			match kind {
				SyntaxKind::PreprocessorDirective => {
					let text = token.text();
					let offset = token.text_range().start();
					trivia.has_include |= text.trim_start_matches('#').trim_start().starts_with("include");
					if let Some((name, range)) = defined_macro(text, offset) {
						trivia.macro_names.push((name, range));
					}
					trivia.directives.push(text);
				}
				SyntaxKind::LineComment => {
					if let Some(rules) = parse_suppression(token.text()) {
						trivia.suppressions.push(Suppression {
							offset: token.text_range().start(),
							is_own_line: is_at_line_start,
							rules,
						});
					}
				}
				_ => {}
			}

			is_at_line_start = kind == SyntaxKind::Whitespace && (is_at_line_start || token.text().contains('\n'));
		}
		trivia
	}

	/// Whether a preprocessor directive mentions `word`, such as a macro that may expand to code using it.
	pub(crate) fn has_directive_word(&self, word: &str) -> bool {
		self.directives.iter().any(|directive| contains_word(directive, word))
	}

	/// Removes the diagnostics that `// gdshine-ignore` comments suppress.
	pub(crate) fn remove_suppressed(&self, root: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
		if self.suppressions.is_empty() || diagnostics.is_empty() {
			return;
		}

		let text = root.text();
		let line_of = |offset: TextSize| text[..usize::from(offset)].matches('\n').count();
		let suppressed_lines: Vec<(usize, &SuppressedRules)> = self
			.suppressions
			.iter()
			.map(|suppression| {
				let line = line_of(suppression.offset) + usize::from(suppression.is_own_line);
				(line, &suppression.rules)
			})
			.collect();

		diagnostics.retain(|diagnostic| {
			let line = line_of(diagnostic.range.start());
			!suppressed_lines.iter().any(|(suppressed_line, rules)| {
				*suppressed_line == line
					&& match rules {
						SuppressedRules::All => true,
						SuppressedRules::Only(rules) => rules.contains(&diagnostic.rule),
					}
			})
		});
	}
}

/// Reads `// gdshine-ignore` (all rules) or `// gdshine-ignore: rule-a, rule-b`.
fn parse_suppression(comment: &str) -> Option<SuppressedRules> {
	let rest = comment
		.trim_start_matches('/')
		.trim()
		.strip_prefix(SUPPRESSION_PREFIX)?;
	if rest.is_empty() {
		return Some(SuppressedRules::All);
	}

	let names = rest.strip_prefix(':')?;
	let rules = names
		.split(',')
		.filter_map(|name| Rule::from_name(name.trim()))
		.collect();
	Some(SuppressedRules::Only(rules))
}

fn is_word_byte(byte: u8) -> bool {
	byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether `text` has `word` in it as a whole identifier.
pub(crate) fn contains_word(text: &str, word: &str) -> bool {
	let bytes = text.as_bytes();
	text.match_indices(word).any(|(start, _)| {
		let is_word_start = start.checked_sub(1).is_none_or(|before| !is_word_byte(bytes[before]));
		let is_word_end = bytes.get(start + word.len()).is_none_or(|&after| !is_word_byte(after));
		is_word_start && is_word_end
	})
}
