use std::collections::{HashMap, HashSet};

use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextSize};

use crate::{Diagnostic, Rule};

/// Local variables that are declared but never used. Names starting with `_` are allowed to be unused.
///
/// Any use of the name after the declaration and inside its scope counts, even one that refers to a different variable
/// with the same name. A name that appears in a preprocessor directive also counts as used, since a macro may refer
/// to it.
#[derive(Default)]
pub(crate) struct UnusedVariables {
	name_refs: Vec<SyntaxToken>,
	/// Local variable names, with the end of the scope they're declared in.
	declarations: Vec<(SyntaxToken, TextSize)>,
}

impl UnusedVariables {
	pub(crate) fn visit(&mut self, node: &SyntaxNode) {
		match node.kind() {
			SyntaxKind::NameRef => self.name_refs.extend(node.first_token()),
			SyntaxKind::Declarator => {
				let Some(scope) = node
					.parent()
					.filter(|declaration| declaration.kind() == SyntaxKind::VarDecl)
					.and_then(|declaration| declaration.parent())
					.filter(|scope| scope.kind() != SyntaxKind::Root)
				else {
					return;
				};
				let maybe_name = node
					.children_with_tokens()
					.filter_map(rowan::NodeOrToken::into_token)
					.find(|token| token.kind() == SyntaxKind::Ident);
				if let Some(name) = maybe_name.filter(|name| !name.text().starts_with('_')) {
					self.declarations.push((name, scope.text_range().end()));
				}
			}
			_ => {}
		}
	}

	pub(crate) fn finish(&self, directive_words: &HashSet<String>, diagnostics: &mut Vec<Diagnostic>) {
		let mut use_starts_by_name: HashMap<&str, Vec<TextSize>> = HashMap::new();
		for name_ref in &self.name_refs {
			use_starts_by_name
				.entry(name_ref.text())
				.or_default()
				.push(name_ref.text_range().start());
		}

		for (name, scope_end) in &self.declarations {
			let declaration_end = name.text_range().end();
			let is_used = use_starts_by_name
				.get(name.text())
				.is_some_and(|starts| starts.iter().any(|start| *start > declaration_end && start < scope_end));

			if !is_used && !directive_words.contains(name.text()) {
				diagnostics.push(Diagnostic::new(
					Rule::UnusedVariable,
					format!("`{}` is never used", name.text()),
					name.text_range(),
				));
			}
		}
	}
}
