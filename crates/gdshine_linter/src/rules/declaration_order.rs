use std::borrow::Cow;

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
	let names_used_by_uniforms: Vec<&str> = root
		.children()
		.filter(|item| matches!(item.kind(), SyntaxKind::UniformDecl | SyntaxKind::VaryingDecl))
		.flat_map(SyntaxNode::descendants)
		.filter(|node| node.kind() == SyntaxKind::NameRef)
		.map(SyntaxNode::text)
		.collect();

	let mut maybe_latest: Option<(usize, Cow<'static, str>)> = None;
	let mut reported_pairs: Vec<(usize, usize)> = Vec::new();
	for item in root.children() {
		let Some((rank, description)) = rank(&item, maybe_shader_type, &names_used_by_uniforms) else {
			continue;
		};

		if let Some((latest_rank, latest_description)) = &maybe_latest
			&& rank < *latest_rank
		{
			if reported_pairs.contains(&(rank, *latest_rank)) {
				continue;
			}
			reported_pairs.push((rank, *latest_rank));
			diagnostics.push(Diagnostic::new(
				Rule::DeclarationOrder,
				format!("{description} should come before {latest_description}"),
				anchor(&item).map_or(item.text_range(), SyntaxToken::text_range),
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

fn rank(
	item: &SyntaxNode,
	maybe_shader_type: Option<&ShaderTypeInfo>,
	names_used_by_uniforms: &[&str],
) -> Option<(usize, Cow<'static, str>)> {
	let ranked = match item.kind() {
		SyntaxKind::ShaderTypeDecl => (SHADER_TYPE_RANK, Cow::Borrowed("`shader_type`")),
		SyntaxKind::RenderModeDecl | SyntaxKind::StencilModeDecl => (MODE_RANK, Cow::Borrowed("render modes")),
		SyntaxKind::UniformDecl | SyntaxKind::GroupUniformsDecl => (UNIFORM_RANK, Cow::Borrowed("uniforms")),
		SyntaxKind::VarDecl => {
			let is_used_by_uniforms = item
				.children()
				.filter(|child| child.kind() == SyntaxKind::Declarator)
				.filter_map(|declarator| first_ident(&declarator))
				.any(|name| names_used_by_uniforms.contains(&name.text()));
			if is_used_by_uniforms {
				(UNIFORM_RANK, Cow::Borrowed("constants that uniforms use"))
			} else {
				(CONSTANT_RANK, Cow::Borrowed("constants"))
			}
		}
		SyntaxKind::VaryingDecl => (VARYING_RANK, Cow::Borrowed("varyings")),
		SyntaxKind::FnDef => {
			let name = first_ident(item)?;
			let maybe_stage_index = maybe_shader_type
				.and_then(|shader_type| shader_type.main_stages().position(|stage| stage.name == name.text()));
			match maybe_stage_index {
				Some(index) => (FIRST_STAGE_RANK + index, Cow::Owned(format!("`{}()`", name.text()))),
				None => (FUNCTION_RANK, Cow::Borrowed("functions")),
			}
		}
		_ => return None,
	};

	Some(ranked)
}

fn anchor<'t>(item: &SyntaxNode<'t>) -> Option<SyntaxToken<'t>> {
	match item.kind() {
		SyntaxKind::FnDef | SyntaxKind::UniformDecl | SyntaxKind::VaryingDecl => first_ident(item),
		SyntaxKind::VarDecl => item
			.children()
			.find(|child| child.kind() == SyntaxKind::Declarator)
			.and_then(|declarator| first_ident(&declarator)),
		_ => item.first_token(),
	}
}

fn first_ident<'t>(node: &SyntaxNode<'t>) -> Option<SyntaxToken<'t>> {
	node.child_tokens().find(|token| token.kind() == SyntaxKind::Ident)
}
