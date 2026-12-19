use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken};
use rustc_hash::FxHashSet;

use crate::trivia::{Trivia, contains_word};
use crate::{Diagnostic, Rule};

/// Functions Godot calls itself, which are used without being referenced.
const ENTRY_POINTS: &[&str] = &["vertex", "fragment", "light", "start", "process", "sky", "fog", "blit"];

/// Uniforms, varyings, constants, functions and structs that a shader declares but never uses, as Godot warns about.
///
/// Only shaders with a `shader_type` are checked: declarations in include files are meant for the shaders that include
/// them. A shader with `#include` is checked only when every included file could be read, and any word in those files
/// counts as a use.
#[derive(Default)]
pub(crate) struct UnusedGlobals<'t> {
	has_shader_type: bool,
	used_names: Vec<SyntaxToken<'t>>,
	declarations: Vec<(Rule, SyntaxToken<'t>)>,
}

impl<'t> UnusedGlobals<'t> {
	pub(crate) fn visit(&mut self, node: &SyntaxNode<'t>) {
		let rule = match node.kind() {
			SyntaxKind::ShaderTypeDecl => {
				self.has_shader_type = true;
				return;
			}
			SyntaxKind::NameRef | SyntaxKind::TypeRef => {
				self.used_names.extend(node.first_token());
				return;
			}
			SyntaxKind::UniformDecl => Rule::UnusedUniform,
			SyntaxKind::VaryingDecl => Rule::UnusedVarying,
			SyntaxKind::FnDef => Rule::UnusedFunction,
			SyntaxKind::StructDef => Rule::UnusedStruct,
			SyntaxKind::Declarator => Rule::UnusedConstant,
			_ => return,
		};

		let is_declaration = match node.parent() {
			Some(declaration) if node.kind() == SyntaxKind::Declarator => is_top_level_variable(&declaration),
			Some(parent) => parent.kind() == SyntaxKind::Root,
			None => false,
		};
		if is_declaration && let Some(name) = first_ident(node) {
			self.declarations.push((rule, name));
		}
	}

	pub(crate) fn finish(
		&self,
		trivia: &Trivia,
		maybe_included_texts: Option<&[&str]>,
		diagnostics: &mut Vec<Diagnostic>,
	) {
		let is_checkable = !trivia.has_include || maybe_included_texts.is_some();
		if !self.has_shader_type || !is_checkable || self.declarations.is_empty() {
			return;
		}

		let used_names: FxHashSet<&str> = self.used_names.iter().map(|name| name.text()).collect();
		for (rule, name) in &self.declarations {
			let name_text = name.text();
			let is_used = used_names.contains(name_text)
				|| trivia.has_directive_word(name_text)
				|| maybe_included_texts.is_some_and(|texts| texts.iter().any(|text| contains_word(text, name_text)))
				|| (*rule == Rule::UnusedFunction && ENTRY_POINTS.contains(&name_text));
			if is_used {
				continue;
			}

			let kind = match rule {
				Rule::UnusedUniform => "uniform",
				Rule::UnusedVarying => "varying",
				Rule::UnusedFunction => "function",
				Rule::UnusedStruct => "struct",
				_ => "constant",
			};
			diagnostics.push(Diagnostic::new(
				*rule,
				format!("{kind} `{name_text}` is never used"),
				name.text_range(),
			));
		}
	}
}

fn is_top_level_variable(declaration: &SyntaxNode) -> bool {
	declaration.kind() == SyntaxKind::VarDecl
		&& declaration
			.parent()
			.is_some_and(|parent| parent.kind() == SyntaxKind::Root)
}

/// The first identifier token directly inside a node: the name of a declaration.
fn first_ident<'t>(node: &SyntaxNode<'t>) -> Option<SyntaxToken<'t>> {
	node.child_tokens().find(|token| token.kind() == SyntaxKind::Ident)
}
