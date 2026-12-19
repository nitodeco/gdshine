use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange};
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
/// A use counts for the innermost variable of that name it is in the scope of. A name that appears in a preprocessor
/// directive also counts as used, since a macro may refer to it.
#[derive(Default)]
pub(crate) struct UnusedVariables<'t> {
	name_refs: Vec<SyntaxToken<'t>>,
	declarations: Vec<Declaration<'t>>,
}

/// A local variable.
struct Declaration<'t> {
	name: SyntaxToken<'t>,
	/// Where the variable can be used: from the end of its declarator, so not in its own initializer, to the end of
	/// the scope it is declared in.
	scope: TextRange,
	/// The fix that removes the declaration.
	maybe_fix: Option<Fix>,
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
					self.declarations.push(Declaration {
						name,
						scope: TextRange::new(node.text_range().end(), scope.text_range().end()),
						maybe_fix,
					});
				}
			}
			_ => {}
		}
	}

	pub(crate) fn finish(&self, trivia: &Trivia, diagnostics: &mut Vec<Diagnostic>) {
		// Going through the uses in order, this holds the declarations of each name seen so far, innermost last.
		let mut declarations_by_name: FxHashMap<&str, Vec<usize>> = FxHashMap::default();
		let mut is_used = vec![false; self.declarations.len()];
		let mut next_declaration = 0;

		for name_ref in &self.name_refs {
			let position = name_ref.text_range().start();
			while let Some(declaration) = self.declarations.get(next_declaration)
				&& declaration.scope.start() <= position
			{
				declarations_by_name
					.entry(declaration.name.text())
					.or_default()
					.push(next_declaration);
				next_declaration += 1;
			}

			let Some(declarations) = declarations_by_name.get_mut(name_ref.text()) else {
				continue;
			};
			while declarations
				.last()
				.is_some_and(|&index| self.declarations[index].scope.end() <= position)
			{
				declarations.pop();
			}
			if let Some(&index) = declarations.last() {
				is_used[index] = true;
			}
		}

		for (Declaration { name, maybe_fix, .. }, is_used) in self.declarations.iter().zip(is_used) {
			if is_used || trivia.has_directive_word(name.text()) {
				continue;
			}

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
