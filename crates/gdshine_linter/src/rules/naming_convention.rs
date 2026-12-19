use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange};

use crate::{Diagnostic, Rule};

/// The uniform names Godot itself suggests for the screen textures it replaced with hints.
const REMOVED_TEXTURE_NAMES: [&str; 3] = ["SCREEN_TEXTURE", "DEPTH_TEXTURE", "NORMAL_ROUGHNESS_TEXTURE"];

/// Names that don't follow Godot's shaders style guide: `snake_case` for functions and variables, `CONSTANT_CASE` for
/// constants and macros.
pub(crate) fn check(node: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	match node.kind() {
		SyntaxKind::FnDef => {
			if let Some(name) = direct_ident(node) {
				check_name(&name, "function", Case::Snake, diagnostics);
			}
		}
		SyntaxKind::Param => {
			if let Some(name) = direct_ident(node) {
				check_name(&name, "parameter", Case::Snake, diagnostics);
			}
		}
		SyntaxKind::UniformDecl => {
			if let Some(name) = direct_ident(node).filter(|name| !REMOVED_TEXTURE_NAMES.contains(&name.text())) {
				check_name(&name, "uniform", Case::Snake, diagnostics);
			}
		}
		SyntaxKind::VaryingDecl => {
			if let Some(name) = direct_ident(node) {
				check_name(&name, "varying", Case::Snake, diagnostics);
			}
		}
		SyntaxKind::Declarator => check_declarator(node, diagnostics),
		_ => {}
	}
}

fn check_declarator(declarator: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let (Some(name), Some(declaration)) = (direct_ident(declarator), declarator.parent()) else {
		return;
	};

	match declaration.kind() {
		SyntaxKind::StructField => check_name(&name, "struct member", Case::Snake, diagnostics),
		SyntaxKind::VarDecl => {
			let is_constant = declaration
				.children_with_tokens()
				.any(|element| element.kind() == SyntaxKind::ConstKw);
			if is_constant {
				check_name(&name, "constant", Case::Constant, diagnostics);
			} else {
				check_name(&name, "variable", Case::Snake, diagnostics);
			}
		}
		_ => {}
	}
}

/// Reports `#define` names that aren't in `CONSTANT_CASE`.
pub(crate) fn check_macros(macro_names: &[(String, TextRange)], diagnostics: &mut Vec<Diagnostic>) {
	for (name, range) in macro_names {
		if !Case::Constant.matches(name) {
			diagnostics.push(Diagnostic::new(
				Rule::NamingConvention,
				format!(
					"macro `{name}` should be written in CONSTANT_CASE, like `{}`",
					Case::Constant.convert(name)
				),
				*range,
			));
		}
	}
}

#[derive(Clone, Copy)]
enum Case {
	Snake,
	Constant,
}

impl Case {
	fn name(self) -> &'static str {
		match self {
			Case::Snake => "snake_case",
			Case::Constant => "CONSTANT_CASE",
		}
	}

	fn matches(self, name: &str) -> bool {
		name.bytes().all(|byte| {
			byte == b'_'
				|| byte.is_ascii_digit()
				|| match self {
					Case::Snake => byte.is_ascii_lowercase(),
					Case::Constant => byte.is_ascii_uppercase(),
				}
		})
	}

	/// The name in this case, splitting words at underscores and where lower case changes to upper case.
	fn convert(self, name: &str) -> String {
		let characters: Vec<char> = name.chars().collect();
		let mut snake = String::with_capacity(name.len() + 4);
		for (index, character) in characters.iter().enumerate() {
			let maybe_previous = index.checked_sub(1).and_then(|previous| characters.get(previous));
			let maybe_next = characters.get(index + 1);
			let follows_lower =
				maybe_previous.is_some_and(|previous| previous.is_ascii_lowercase() || previous.is_ascii_digit());
			let ends_acronym = maybe_previous.is_some_and(char::is_ascii_uppercase)
				&& maybe_next.is_some_and(char::is_ascii_lowercase);
			if character.is_ascii_uppercase() && (follows_lower || ends_acronym) {
				snake.push('_');
			}
			snake.push(character.to_ascii_lowercase());
		}

		match self {
			Case::Snake => snake,
			Case::Constant => snake.to_ascii_uppercase(),
		}
	}
}

fn check_name(name: &SyntaxToken, kind: &str, case: Case, diagnostics: &mut Vec<Diagnostic>) {
	let text = name.text();
	if case.matches(text) {
		return;
	}

	diagnostics.push(Diagnostic::new(
		Rule::NamingConvention,
		format!(
			"{kind} `{text}` should be written in {}, like `{}`",
			case.name(),
			case.convert(text)
		),
		name.text_range(),
	));
}

fn direct_ident(node: &SyntaxNode) -> Option<SyntaxToken> {
	node.children_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.find(|token| token.kind() == SyntaxKind::Ident)
}
