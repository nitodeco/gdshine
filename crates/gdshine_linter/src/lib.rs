//! Finds likely bugs in Godot shaders.

mod rules;
mod syntax;
mod trivia;

use gdshine_syntax::{SyntaxKind, SyntaxNode, TextRange};
use trivia::Trivia;

/// A check the linter runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
	DivisionByZero,
	InvalidMathArgument,
	SelfAssignment,
	SmoothstepEqualEdges,
	UnreachableCode,
	UnusedConstant,
	UnusedFunction,
	UnusedStruct,
	UnusedUniform,
	UnusedVariable,
	UnusedVarying,
}

impl Rule {
	pub const ALL: [Rule; 11] = [
		Rule::DivisionByZero,
		Rule::InvalidMathArgument,
		Rule::SelfAssignment,
		Rule::SmoothstepEqualEdges,
		Rule::UnreachableCode,
		Rule::UnusedConstant,
		Rule::UnusedFunction,
		Rule::UnusedStruct,
		Rule::UnusedUniform,
		Rule::UnusedVariable,
		Rule::UnusedVarying,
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
			Rule::UnusedConstant => "unused-constant",
			Rule::UnusedFunction => "unused-function",
			Rule::UnusedStruct => "unused-struct",
			Rule::UnusedUniform => "unused-uniform",
			Rule::UnusedVariable => "unused-variable",
			Rule::UnusedVarying => "unused-varying",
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
///
/// A `// gdshine-ignore` comment suppresses diagnostics on the next line, or on its own line when it follows code.
/// `// gdshine-ignore: rule-a, rule-b` suppresses only those rules.
#[must_use]
pub fn lint(root: &SyntaxNode) -> Vec<Diagnostic> {
	let mut diagnostics = Vec::new();
	let mut unused_variables = rules::unused_variable::UnusedVariables::default();
	let mut unused_globals = rules::unused_global::UnusedGlobals::default();

	for node in root.descendants() {
		unused_variables.visit(&node);
		unused_globals.visit(&node);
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

	let trivia = Trivia::scan(root.green());
	unused_variables.finish(&trivia.directive_words, &mut diagnostics);
	unused_globals.finish(&trivia, &mut diagnostics);

	diagnostics.retain(|diagnostic| !trivia.is_suppressed(diagnostic));
	diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start(), diagnostic.rule));
	diagnostics
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
