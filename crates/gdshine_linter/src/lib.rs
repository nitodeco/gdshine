//! Finds likely bugs in Godot shaders.

mod fix;
mod rules;
mod semantic;
mod syntax;
mod trivia;

pub use fix::{Fix, apply_fixes};
pub use gdshine_semantic::preprocessor::{IncludeResolver, NoIncludes};

use gdshine_syntax::{SyntaxError, SyntaxKind, SyntaxNode, TextRange};
use trivia::Trivia;

/// A check the linter runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
	DeclarationOrder,
	DeviceLimitExceeded,
	DivisionByZero,
	FloatComparison,
	InvalidAssignment,
	InvalidCall,
	InvalidDeclaration,
	InvalidHint,
	InvalidIndex,
	InvalidMathArgument,
	InvalidMember,
	InvalidRenderMode,
	InvalidShaderType,
	InvalidStatement,
	MagicPositionWrite,
	MissingReturn,
	NamingConvention,
	PreprocessorError,
	Recursion,
	Redefinition,
	SelfAssignment,
	SmoothstepEqualEdges,
	TypeMismatch,
	UndefinedName,
	UnreachableCode,
	UnusedConstant,
	UnusedFunction,
	UnusedStruct,
	UnusedUniform,
	UnusedVariable,
	UnusedVarying,
}

/// Every rule with its name, used in configuration, suppression comments and output.
const NAME_BY_RULE: [(Rule, &str); 31] = [
	(Rule::DeclarationOrder, "declaration-order"),
	(Rule::DeviceLimitExceeded, "device-limit-exceeded"),
	(Rule::DivisionByZero, "division-by-zero"),
	(Rule::FloatComparison, "float-comparison"),
	(Rule::InvalidAssignment, "invalid-assignment"),
	(Rule::InvalidCall, "invalid-call"),
	(Rule::InvalidDeclaration, "invalid-declaration"),
	(Rule::InvalidHint, "invalid-hint"),
	(Rule::InvalidIndex, "invalid-index"),
	(Rule::InvalidMathArgument, "invalid-math-argument"),
	(Rule::InvalidMember, "invalid-member"),
	(Rule::InvalidRenderMode, "invalid-render-mode"),
	(Rule::InvalidShaderType, "invalid-shader-type"),
	(Rule::InvalidStatement, "invalid-statement"),
	(Rule::MagicPositionWrite, "magic-position-write"),
	(Rule::MissingReturn, "missing-return"),
	(Rule::NamingConvention, "naming-convention"),
	(Rule::PreprocessorError, "preprocessor-error"),
	(Rule::Recursion, "recursion"),
	(Rule::Redefinition, "redefinition"),
	(Rule::SelfAssignment, "self-assignment"),
	(Rule::SmoothstepEqualEdges, "smoothstep-equal-edges"),
	(Rule::TypeMismatch, "type-mismatch"),
	(Rule::UndefinedName, "undefined-name"),
	(Rule::UnreachableCode, "unreachable-code"),
	(Rule::UnusedConstant, "unused-constant"),
	(Rule::UnusedFunction, "unused-function"),
	(Rule::UnusedStruct, "unused-struct"),
	(Rule::UnusedUniform, "unused-uniform"),
	(Rule::UnusedVariable, "unused-variable"),
	(Rule::UnusedVarying, "unused-varying"),
];

impl Rule {
	/// Every rule, sorted by name.
	pub fn all() -> impl Iterator<Item = Rule> {
		NAME_BY_RULE.iter().map(|(rule, _)| *rule)
	}

	/// The name used in configuration, suppression comments and output.
	#[must_use]
	pub fn name(self) -> &'static str {
		NAME_BY_RULE
			.iter()
			.find(|(rule, _)| *rule == self)
			.map_or("", |(_, name)| name)
	}

	#[must_use]
	pub fn from_name(name: &str) -> Option<Rule> {
		NAME_BY_RULE
			.iter()
			.find(|(_, rule_name)| *rule_name == name)
			.map(|(rule, _)| *rule)
	}

	/// Whether Godot would refuse to compile a shader with this problem.
	#[must_use]
	pub fn is_error(self) -> bool {
		matches!(
			self,
			Rule::InvalidAssignment
				| Rule::InvalidCall
				| Rule::InvalidDeclaration
				| Rule::InvalidHint
				| Rule::InvalidIndex
				| Rule::InvalidMember
				| Rule::InvalidRenderMode
				| Rule::InvalidShaderType
				| Rule::InvalidStatement
				| Rule::MissingReturn
				| Rule::PreprocessorError
				| Rule::Recursion
				| Rule::Redefinition
				| Rule::TypeMismatch
				| Rule::UndefinedName
		)
	}
}

/// A problem the linter found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
	pub rule: Rule,
	pub message: String,
	pub range: TextRange,
	/// An edit that safely resolves the problem, applied by `gdshine check --fix`.
	pub maybe_fix: Option<Fix>,
}

impl Diagnostic {
	pub(crate) fn new(rule: Rule, message: impl Into<String>, range: TextRange) -> Self {
		Self {
			rule,
			message: message.into(),
			range,
			maybe_fix: None,
		}
	}

	pub(crate) fn with_fix(self, fix: Fix) -> Self {
		Self {
			maybe_fix: Some(fix),
			..self
		}
	}
}

/// A shader to check, and what it takes to run Godot's compile-time checks on it.
pub struct Source<'a> {
	/// Identifies the shader to the include resolver, such as its canonical path.
	pub name: &'a str,
	pub text: &'a str,
	pub resolver: &'a dyn IncludeResolver,
	/// Whether the shader is an include file, which has no `shader_type` of its own.
	pub is_include: bool,
}

/// What [`check`] found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
	/// Why the shader could not be parsed. Its diagnostics are then only those of the preprocessor.
	pub syntax_errors: Vec<SyntaxError>,
	/// Sorted by position.
	pub diagnostics: Vec<Diagnostic>,
}

/// Runs the lint rules over a parsed shader. Diagnostics are sorted by position.
///
/// A `// gdshine-ignore` comment suppresses diagnostics on the next line, or on its own line when it follows code.
/// `// gdshine-ignore: rule-a, rule-b` suppresses only those rules.
#[must_use]
pub fn lint(root: &SyntaxNode) -> Vec<Diagnostic> {
	let trivia = Trivia::scan(root);
	let mut diagnostics = lint_rules(root, &trivia, None);
	finish(root, &trivia, &mut diagnostics);
	diagnostics
}

/// Parses a shader and runs the lint rules and Godot's compile-time checks over it. Diagnostics are suppressed like
/// [`lint`]'s.
///
/// Syntax errors are those of the shader after preprocessing, so code that is never compiled can hold anything, and
/// macros can stand for any part of a statement. The lint rules need the shader to parse as written, and are skipped
/// when it doesn't.
#[must_use]
pub fn check(source: &Source<'_>) -> Report {
	let tokenized = gdshine_syntax::tokenize(source.text);
	let parsed = gdshine_syntax::parse_token_slice(source.text, &tokenized.tokens, tokenized.errors);
	let root = parsed.syntax();
	let semantic::Analysis {
		maybe_syntax_errors,
		diagnostics: semantic_diagnostics,
		maybe_included_texts,
	} = semantic::analyze(
		&parsed,
		&tokenized.tokens,
		source.name,
		source.text,
		source.resolver,
		source.is_include,
	);
	let syntax_errors = maybe_syntax_errors.unwrap_or_else(|| parsed.errors().to_vec());

	let trivia = Trivia::scan(&root);
	let mut diagnostics = if parsed.errors().is_empty() && syntax_errors.is_empty() {
		let maybe_included_texts: Option<Vec<&str>> = maybe_included_texts
			.as_ref()
			.map(|texts| texts.iter().map(AsRef::as_ref).collect());
		lint_rules(&root, &trivia, maybe_included_texts.as_deref())
	} else {
		Vec::new()
	};
	diagnostics.extend(semantic_diagnostics);
	finish(&root, &trivia, &mut diagnostics);

	Report {
		syntax_errors,
		diagnostics,
	}
}

fn finish(root: &SyntaxNode, trivia: &Trivia, diagnostics: &mut Vec<Diagnostic>) {
	trivia.remove_suppressed(root, diagnostics);
	diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start(), diagnostic.rule));
}

/// Runs the lint rules. `maybe_included_texts` holds the text of the files the shader includes, when they could all
/// be read.
fn lint_rules(root: &SyntaxNode, trivia: &Trivia, maybe_included_texts: Option<&[&str]>) -> Vec<Diagnostic> {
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
		rules::naming_convention::check(&node, &mut diagnostics);
	}

	rules::declaration_order::check(root, &mut diagnostics);
	rules::naming_convention::check_macros(&trivia.macro_names, &mut diagnostics);

	unused_variables.finish(trivia, &mut diagnostics);
	unused_globals.finish(trivia, maybe_included_texts, &mut diagnostics);
	diagnostics
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
