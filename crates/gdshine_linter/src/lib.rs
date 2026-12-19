//! Finds likely bugs in Godot shaders.

mod rules;
mod syntax;

use std::collections::HashSet;

use gdshine_syntax::{GodotShaderLanguage, SyntaxKind, SyntaxNode, TextRange};
use rowan::{GreenNodeData, Language};

/// A check the linter runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
	DivisionByZero,
	InvalidMathArgument,
	SelfAssignment,
	SmoothstepEqualEdges,
	UnreachableCode,
	UnusedVariable,
}

impl Rule {
	pub const ALL: [Rule; 6] = [
		Rule::DivisionByZero,
		Rule::InvalidMathArgument,
		Rule::SelfAssignment,
		Rule::SmoothstepEqualEdges,
		Rule::UnreachableCode,
		Rule::UnusedVariable,
	];

	/// The name used in configuration, suppression comments and output.
	#[must_use]
	pub fn name(self) -> &'static str {
		match self {
			Rule::DivisionByZero => "division-by-zero",
			Rule::InvalidMathArgument => "invalid-math-argument",
			Rule::SelfAssignment => "self-assignment",
			Rule::SmoothstepEqualEdges => "smoothstep-equal-edges",
			Rule::UnreachableCode => "unreachable-code",
			Rule::UnusedVariable => "unused-variable",
		}
	}

	#[must_use]
	pub fn from_name(name: &str) -> Option<Rule> {
		Rule::ALL.into_iter().find(|rule| rule.name() == name)
	}
}

/// A problem the linter found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
	pub rule: Rule,
	pub message: String,
	pub range: TextRange,
}

impl Diagnostic {
	pub(crate) fn new(rule: Rule, message: impl Into<String>, range: TextRange) -> Self {
		Self {
			rule,
			message: message.into(),
			range,
		}
	}
}

/// Runs every rule over a parsed shader. Diagnostics are sorted by position.
#[must_use]
pub fn lint(root: &SyntaxNode) -> Vec<Diagnostic> {
	let mut diagnostics = Vec::new();
	let mut unused_variables = rules::unused_variable::UnusedVariables::default();

	for node in root.descendants() {
		unused_variables.visit(&node);
		match node.kind() {
			SyntaxKind::BinaryExpr => {
				rules::division_by_zero::check(&node, &mut diagnostics);
				rules::self_assignment::check(&node, &mut diagnostics);
			}
			SyntaxKind::CallExpr => {
				rules::invalid_math_argument::check(&node, &mut diagnostics);
				rules::smoothstep_equal_edges::check(&node, &mut diagnostics);
			}
			SyntaxKind::Block | SyntaxKind::CaseClause | SyntaxKind::DefaultClause => {
				rules::unreachable_code::check(&node, &mut diagnostics);
			}
			_ => {}
		}
	}

	let mut directive_words = HashSet::new();
	collect_directive_words(root.green(), &mut directive_words);
	unused_variables.finish(&directive_words, &mut diagnostics);

	diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start(), diagnostic.rule));
	diagnostics
}

/// Collects the identifiers in the tree's preprocessor directives, walking the green tree to avoid allocating.
fn collect_directive_words(node: &GreenNodeData, directive_words: &mut HashSet<String>) {
	let directive_kind = GodotShaderLanguage::kind_to_raw(SyntaxKind::PreprocessorDirective);
	for child in node.children() {
		match child {
			rowan::NodeOrToken::Node(child_node) => collect_directive_words(child_node, directive_words),
			rowan::NodeOrToken::Token(token) if token.kind() == directive_kind => {
				directive_words.extend(words(token.text()).map(str::to_owned));
			}
			rowan::NodeOrToken::Token(_) => {}
		}
	}
}

/// The identifiers in a piece of text.
fn words(text: &str) -> impl Iterator<Item = &str> {
	text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
		.filter(|word| !word.is_empty())
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
