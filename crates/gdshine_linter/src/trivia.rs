//! Facts about a shader's comments and directives, gathered in one walk over the green tree.

use std::collections::HashSet;

use gdshine_syntax::{GodotShaderLanguage, SyntaxKind, TextSize};
use rowan::{GreenNodeData, Language};

use crate::{Diagnostic, Rule};

/// The comment prefix that suppresses diagnostics.
const SUPPRESSION_PREFIX: &str = "gdshine-ignore";

/// A `// gdshine-ignore` comment.
struct Suppression {
	/// The zero-based line it applies to.
	line: usize,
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
	/// The offset each line starts at.
	line_starts: Vec<TextSize>,
	suppressions: Vec<Suppression>,
}

impl Trivia {
	pub(crate) fn scan(root: &GreenNodeData) -> Self {
		let mut trivia = Trivia {
			line_starts: vec![TextSize::new(0)],
			..Trivia::default()
		};
		let mut offset = TextSize::new(0);
		let mut is_at_line_start = true;
		trivia.visit(root, &mut offset, &mut is_at_line_start);
		trivia
	}

	fn visit(&mut self, node: &GreenNodeData, offset: &mut TextSize, is_at_line_start: &mut bool) {
		for child in node.children() {
			let token = match child {
				rowan::NodeOrToken::Node(child_node) => {
					self.visit(child_node, offset, is_at_line_start);
					continue;
				}
				rowan::NodeOrToken::Token(token) => token,
			};
			let kind = GodotShaderLanguage::kind_from_raw(token.kind());
			let text = token.text();

			match kind {
				SyntaxKind::PreprocessorDirective => {
					self.has_include |= text.trim_start_matches('#').trim_start().starts_with("include");
					self.directive_words.extend(words(text).map(str::to_owned));
				}
				SyntaxKind::LineComment => {
					if let Some(rules) = parse_suppression(text) {
						let comment_line = self.line_starts.len() - 1;
						let line = if *is_at_line_start {
							comment_line + 1
						} else {
							comment_line
						};
						self.suppressions.push(Suppression { line, rules });
					}
				}
				_ => {}
			}

			let line_break_offsets = text
				.match_indices('\n')
				.map(|(index, _)| *offset + text_size(index + 1));
			self.line_starts.extend(line_break_offsets);
			*is_at_line_start = kind == SyntaxKind::Whitespace && (*is_at_line_start || text.contains('\n'));
			*offset += token.text_len();
		}
	}

	pub(crate) fn is_suppressed(&self, diagnostic: &Diagnostic) -> bool {
		let line = self
			.line_starts
			.partition_point(|start| *start <= diagnostic.range.start())
			.saturating_sub(1);

		self.suppressions.iter().any(|suppression| {
			suppression.line == line
				&& match &suppression.rules {
					SuppressedRules::All => true,
					SuppressedRules::Only(rules) => rules.contains(&diagnostic.rule),
				}
		})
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

fn text_size(length: usize) -> TextSize {
	TextSize::try_from(length).expect("shader files are smaller than 4 GiB")
}
