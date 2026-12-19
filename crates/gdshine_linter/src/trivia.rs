//! Facts about a shader's comments and directives, gathered in one walk over the green tree.

use std::collections::HashSet;

use gdshine_syntax::{GodotShaderLanguage, SyntaxKind, SyntaxNode, TextRange, TextSize};
use rowan::{GreenNodeData, Language};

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
pub(crate) struct Trivia {
	/// The identifiers in preprocessor directives.
	pub(crate) directive_words: HashSet<String>,
	/// Whether the shader includes another file.
	pub(crate) has_include: bool,
	/// The names `#define` directives define, with where they are.
	pub(crate) macro_names: Vec<(String, TextRange)>,
	suppressions: Vec<Suppression>,
}

/// The raw kinds the scan looks for, converted once.
struct RawKinds {
	whitespace: rowan::SyntaxKind,
	line_comment: rowan::SyntaxKind,
	preprocessor_directive: rowan::SyntaxKind,
}

impl RawKinds {
	fn new() -> Self {
		Self {
			whitespace: GodotShaderLanguage::kind_to_raw(SyntaxKind::Whitespace),
			line_comment: GodotShaderLanguage::kind_to_raw(SyntaxKind::LineComment),
			preprocessor_directive: GodotShaderLanguage::kind_to_raw(SyntaxKind::PreprocessorDirective),
		}
	}
}

/// Where the scan is in the text.
struct Cursor {
	offset: TextSize,
	is_at_line_start: bool,
}

/// The name a `#define` directive at `offset` defines, and where the name is.
fn defined_macro(directive: &str, offset: TextSize) -> Option<(String, TextRange)> {
	let after_hash = directive.strip_prefix('#')?;
	let after_keyword = after_hash.trim_start().strip_prefix("define")?;
	let name_start = directive.len() - after_keyword.trim_start().len();
	let name: String = directive[name_start..]
		.chars()
		.take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
		.collect();
	if name.is_empty() {
		return None;
	}

	let start = offset + TextSize::try_from(name_start).ok()?;
	let range = TextRange::at(start, TextSize::try_from(name.len()).ok()?);
	Some((name, range))
}

impl Trivia {
	pub(crate) fn scan(root: &GreenNodeData) -> Self {
		let mut trivia = Trivia::default();
		let mut cursor = Cursor {
			offset: TextSize::new(0),
			is_at_line_start: true,
		};
		trivia.visit(root, &RawKinds::new(), &mut cursor);
		trivia
	}

	fn visit(&mut self, node: &GreenNodeData, raw_kinds: &RawKinds, cursor: &mut Cursor) {
		for child in node.children() {
			let token = match child {
				rowan::NodeOrToken::Node(child_node) => {
					self.visit(child_node, raw_kinds, cursor);
					continue;
				}
				rowan::NodeOrToken::Token(token) => token,
			};
			let kind = token.kind();
			let text = token.text();

			if kind == raw_kinds.preprocessor_directive {
				self.has_include |= text.trim_start_matches('#').trim_start().starts_with("include");
				if let Some((name, range)) = defined_macro(text, cursor.offset) {
					self.macro_names.push((name, range));
				}
				self.directive_words.extend(words(text).map(str::to_owned));
			} else if kind == raw_kinds.line_comment
				&& let Some(rules) = parse_suppression(text)
			{
				self.suppressions.push(Suppression {
					offset: cursor.offset,
					is_own_line: cursor.is_at_line_start,
					rules,
				});
			}

			cursor.is_at_line_start = kind == raw_kinds.whitespace && (cursor.is_at_line_start || text.contains('\n'));
			cursor.offset += token.text_len();
		}
	}

	/// Removes the diagnostics that `// gdshine-ignore` comments suppress.
	pub(crate) fn remove_suppressed(&self, root: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
		if self.suppressions.is_empty() || diagnostics.is_empty() {
			return;
		}

		let text = root.text().to_string();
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

/// The identifiers in a piece of text.
fn words(text: &str) -> impl Iterator<Item = &str> {
	text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
		.filter(|word| !word.is_empty())
}
