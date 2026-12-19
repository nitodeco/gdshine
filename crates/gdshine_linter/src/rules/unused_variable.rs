use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextSize};
use rustc_hash::FxHashMap;

use crate::fix::{Fix, has_no_side_effects, remove_statements};
use crate::trivia::Trivia;
use crate::{Diagnostic, Rule};

/// The fix that removes a declaration statement of one variable whose initializer has no side effects.
fn removal(declaration: &SyntaxNode) -> Option<Fix> {
	let is_statement = declaration.parent().is_some_and(|parent| {
		matches!(
			parent.kind(),
			SyntaxKind::Block | SyntaxKind::CaseClause | SyntaxKind::DefaultClause
		)
	});
	let mut declarators = declaration
		.children()
		.filter(|child| child.kind() == SyntaxKind::Declarator);
	let declarator = declarators.next()?;
	let is_removable = is_statement && declarators.next().is_none() && has_no_side_effects(&declarator);

	is_removable.then(|| remove_statements(declaration, declaration))
}

/// Local variables that are declared but never used. Names starting with `_` are allowed to be unused.
///
/// Any use of the name after the declaration and inside its scope counts, even one that refers to a different variable
/// with the same name. A name that appears in a preprocessor directive also counts as used, since a macro may refer
/// to it.
#[derive(Default)]
pub(crate) struct UnusedVariables<'t> {
	name_refs: Vec<SyntaxToken<'t>>,
	/// Local variable names, with the end of the scope they're declared in and the fix that removes the declaration.
	declarations: Vec<(SyntaxToken<'t>, TextSize, Option<Fix>)>,
}

impl<'t> UnusedVariables<'t> {
	pub(crate) fn visit(&mut self, node: &SyntaxNode<'t>) {
		match node.kind() {
			SyntaxKind::NameRef => self.name_refs.extend(node.first_token()),
			SyntaxKind::Declarator => {
				let Some(scope) = node
					.parent()
					.filter(|declaration| declaration.kind() == SyntaxKind::VarDecl)
					.and_then(SyntaxNode::parent)
					.filter(|scope| scope.kind() != SyntaxKind::Root)
				else {
					return;
				};
				let maybe_name = node.child_tokens().find(|token| token.kind() == SyntaxKind::Ident);
				if let Some(name) = maybe_name.filter(|name| !name.text().starts_with('_')) {
					let maybe_fix = node.parent().and_then(|declaration| removal(&declaration));
					self.declarations.push((name, scope.text_range().end(), maybe_fix));
				}
			}
			_ => {}
		}
	}

	pub(crate) fn finish(&self, trivia: &Trivia, diagnostics: &mut Vec<Diagnostic>) {
		// Going through the declarations from the last to the first, this holds where each name is next used after
		// the declaration being looked at.
		let mut next_use_by_name: FxHashMap<&str, TextSize> = FxHashMap::default();
		let mut later_name_refs = self.name_refs.iter().rev().peekable();

		for (name, scope_end, maybe_fix) in self.declarations.iter().rev() {
			let declaration_end = name.text_range().end();
			while let Some(name_ref) =
				later_name_refs.next_if(|name_ref| name_ref.text_range().start() > declaration_end)
			{
				next_use_by_name.insert(name_ref.text(), name_ref.text_range().start());
			}
			let is_used = next_use_by_name
				.get(name.text())
				.is_some_and(|next_use| next_use < scope_end);

			if !is_used && !trivia.has_directive_word(name.text()) {
				let diagnostic = Diagnostic::new(
					Rule::UnusedVariable,
					format!("`{}` is never used", name.text()),
					name.text_range(),
				);
				diagnostics.push(match maybe_fix {
					Some(fix) => diagnostic.with_fix(fix.clone()),
					None => diagnostic,
				});
			}
		}
	}
}
