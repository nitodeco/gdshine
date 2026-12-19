use std::collections::HashSet;

use gdshine_semantic::builtins::ShaderTypeInfo;
use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use crate::{Diagnostic, Rule};

/// Top-level declarations out of the order Godot's shaders style guide suggests: `shader_type`, render modes,
/// uniforms, constants, varyings, other functions, then the stage functions in the order Godot runs them.
///
/// Only the first declaration out of place relative to a later kind is reported, so a misplaced section is reported
/// once. Structs may go anywhere, since they must come before their first use. Constants that uniforms or varyings use,
/// such as array sizes, belong with the uniforms.
pub(crate) fn check(root: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) {
	let maybe_shader_type = root
		.children()
		.find(|item| item.kind() == SyntaxKind::ShaderTypeDecl)
		.and_then(|declaration| first_ident(&declaration))
		.and_then(|name| ShaderTypeInfo::find(name.text()));
	let stage_names: Vec<&str> =
		maybe_shader_type.map_or_default(|shader_type| shader_type.main_stages().map(|stage| stage.name).collect());

	let names_used_by_uniforms: HashSet<String> = root
		.children()
		.filter(|item| matches!(item.kind(), SyntaxKind::UniformDecl | SyntaxKind::VaryingDecl))
		.flat_map(|item| item.descendants())
		.filter(|node| node.kind() == SyntaxKind::NameRef)
		.map(|name| name.text().to_string())
		.collect();

	let mut maybe_latest: Option<(usize, String)> = None;
	let mut reported_pairs: HashSet<(usize, usize)> = HashSet::new();
	for item in root.children() {
		let Some((rank, description)) = rank(&item, &stage_names, &names_used_by_uniforms) else {
			continue;
		};

		if let Some((latest_rank, latest_description)) = &maybe_latest
			&& rank < *latest_rank
		{
			if !reported_pairs.insert((rank, *latest_rank)) {
				continue;
			}
			diagnostics.push(Diagnostic::new(
				Rule::DeclarationOrder,
				format!("{description} should come before {latest_description}"),
				anchor(&item).map_or(item.text_range(), |token| token.text_range()),
			));
			continue;
		}

		if maybe_latest.as_ref().is_none_or(|(latest_rank, _)| rank > *latest_rank) {
			maybe_latest = Some((rank, description));
		}
	}
}

const SHADER_TYPE_RANK: usize = 0;
const MODE_RANK: usize = 1;
const UNIFORM_RANK: usize = 2;
const CONSTANT_RANK: usize = 3;
const VARYING_RANK: usize = 4;
const FUNCTION_RANK: usize = 5;
const FIRST_STAGE_RANK: usize = 6;

fn rank(item: &SyntaxNode, stage_names: &[&str], names_used_by_uniforms: &HashSet<String>) -> Option<(usize, String)> {
	let ranked = match item.kind() {
		SyntaxKind::ShaderTypeDecl => (SHADER_TYPE_RANK, "`shader_type`".to_owned()),
		SyntaxKind::RenderModeDecl | SyntaxKind::StencilModeDecl => (MODE_RANK, "render modes".to_owned()),
		SyntaxKind::UniformDecl | SyntaxKind::GroupUniformsDecl => (UNIFORM_RANK, "uniforms".to_owned()),
		SyntaxKind::VarDecl => {
			let is_used_by_uniforms = item
				.children()
				.filter(|child| child.kind() == SyntaxKind::Declarator)
				.filter_map(|declarator| first_ident(&declarator))
				.any(|name| names_used_by_uniforms.contains(name.text()));
			if is_used_by_uniforms {
				(UNIFORM_RANK, "constants that uniforms use".to_owned())
			} else {
				(CONSTANT_RANK, "constants".to_owned())
			}
		}
		SyntaxKind::VaryingDecl => (VARYING_RANK, "varyings".to_owned()),
		SyntaxKind::FnDef => {
			let name = first_ident(item)?;
			match stage_names.iter().position(|stage| *stage == name.text()) {
				Some(index) => (FIRST_STAGE_RANK + index, format!("`{}()`", name.text())),
				None => (FUNCTION_RANK, "functions".to_owned()),
			}
		}
		_ => return None,
	};

	Some(ranked)
}

fn anchor(item: &SyntaxNode) -> Option<SyntaxToken> {
	match item.kind() {
		SyntaxKind::FnDef | SyntaxKind::UniformDecl | SyntaxKind::VaryingDecl => first_ident(item),
		SyntaxKind::VarDecl => item
			.children()
			.find(|child| child.kind() == SyntaxKind::Declarator)
			.and_then(|declarator| first_ident(&declarator)),
		_ => item.first_token(),
	}
}

fn first_ident(node: &SyntaxNode) -> Option<SyntaxToken> {
	node.children_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.find(|token| token.kind() == SyntaxKind::Ident)
}
