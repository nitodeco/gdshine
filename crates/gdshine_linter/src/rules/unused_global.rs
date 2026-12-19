use std::collections::HashSet;

use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use crate::trivia::Trivia;
use crate::{Diagnostic, Rule};

/// Functions Godot calls itself, which are used without being referenced.
const ENTRY_POINTS: &[&str] = &["vertex", "fragment", "light", "start", "process", "sky", "fog", "blit"];

/// Uniforms, varyings, constants, functions and structs that a shader declares but never uses, as Godot warns about.
///
/// Only standalone shaders are checked: files with a `shader_type` and no `#include`. Declarations in include files
/// are meant for the shaders that include them, and an included file may use what the shader declares.
#[derive(Default)]
pub(crate) struct UnusedGlobals {
	has_shader_type: bool,
	used_names: Vec<SyntaxToken>,
	declarations: Vec<(Rule, SyntaxToken)>,
}

impl UnusedGlobals {
	pub(crate) fn visit(&mut self, node: &SyntaxNode) {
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

	pub(crate) fn finish(&self, trivia: &Trivia, diagnostics: &mut Vec<Diagnostic>) {
		if !self.has_shader_type || trivia.has_include {
			return;
		}

		let used_names: HashSet<&str> = self.used_names.iter().map(SyntaxToken::text).collect();
		for (rule, name) in &self.declarations {
			let name_text = name.text();
			let is_used = used_names.contains(name_text)
				|| trivia.directive_words.contains(name_text)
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
fn first_ident(node: &SyntaxNode) -> Option<SyntaxToken> {
	node.children_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.find(|token| token.kind() == SyntaxKind::Ident)
}
