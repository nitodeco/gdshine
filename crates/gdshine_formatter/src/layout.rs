//! Decides which tokens start a new line, and at which indentation.

use gdshine_syntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use crate::is_statement;

/// A token that starts a new line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LineStart {
	pub indent: usize,
	pub role: LineRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineRole {
	/// A top-level declaration. Functions are surrounded by blank lines.
	TopLevel { is_function: bool },
	/// A statement, struct member, case clause or the body of a control statement.
	Nested,
	/// The `}` that closes a block, struct or switch.
	ClosingBrace,
}

/// How many braces enclose `node`, which is its indentation.
pub(crate) fn depth(node: &SyntaxNode) -> usize {
	node.ancestors()
		.skip(1)
		.filter(|ancestor| {
			matches!(
				ancestor.kind(),
				SyntaxKind::Block
					| SyntaxKind::StructDef
					| SyntaxKind::SwitchStmt
					| SyntaxKind::CaseClause
					| SyntaxKind::DefaultClause
			)
		})
		.count()
}

/// Whether the `{` token opens a block, struct or switch, as opposed to an initializer list.
pub(crate) fn is_structural_brace(token: &SyntaxToken) -> bool {
	token.parent().is_some_and(|parent| {
		matches!(
			parent.kind(),
			SyntaxKind::Block | SyntaxKind::StructDef | SyntaxKind::SwitchStmt
		)
	})
}

/// Whether a block, struct or switch has nothing between its braces, not even comments.
pub(crate) fn is_empty_braced(node: &SyntaxNode) -> bool {
	let mut tokens = node
		.descendants_with_tokens()
		.filter_map(rowan::NodeOrToken::into_token)
		.skip_while(|token| token.kind() != SyntaxKind::LBrace)
		.skip(1);

	tokens
		.find(|token| token.kind() != SyntaxKind::Whitespace)
		.is_none_or(|token| token.kind() == SyntaxKind::RBrace)
}

fn previous_significant_token(token: &SyntaxToken) -> Option<SyntaxToken> {
	std::iter::successors(token.prev_token(), SyntaxToken::prev_token).find(|candidate| !candidate.kind().is_trivia())
}

fn previous_significant_sibling(node: &SyntaxNode) -> Option<SyntaxKind> {
	std::iter::successors(
		node.prev_sibling_or_token(),
		|element: &gdshine_syntax::SyntaxElement| element.prev_sibling_or_token(),
	)
	.map(|element| element.kind())
	.find(|kind| !kind.is_trivia())
}

/// Where `token` goes: on a new line (and at which indentation), or after the previous token on the same line.
/// `has_source_line_break` says whether the input had a line break before the token.
pub(crate) fn line_start(token: &SyntaxToken, has_source_line_break: bool) -> Option<LineStart> {
	let parent = token.parent()?;

	match token.kind() {
		SyntaxKind::RBrace
			if matches!(
				parent.kind(),
				SyntaxKind::Block | SyntaxKind::StructDef | SyntaxKind::SwitchStmt
			) =>
		{
			return (!is_empty_braced(&parent)).then(|| LineStart {
				indent: depth(&parent),
				role: LineRole::ClosingBrace,
			});
		}
		SyntaxKind::ElseKw | SyntaxKind::WhileKw
			if matches!(parent.kind(), SyntaxKind::ElseBranch | SyntaxKind::DoWhileStmt) =>
		{
			let follows_block =
				previous_significant_token(token).is_some_and(|previous| previous.kind() == SyntaxKind::RBrace);
			return (!follows_block).then(|| LineStart {
				indent: depth(&parent),
				role: LineRole::Nested,
			});
		}
		_ => {}
	}

	let starting_nodes: Vec<SyntaxNode> = token
		.parent_ancestors()
		.take_while(|node| node.first_token().as_ref() == Some(token))
		.collect();

	if let Some(line_node) = starting_nodes.iter().rev().find(|node| is_line_node(node)) {
		let is_top_level = line_node
			.parent()
			.is_some_and(|parent| parent.kind() == SyntaxKind::Root);
		let role = if is_top_level {
			LineRole::TopLevel {
				is_function: line_node.kind() == SyntaxKind::FnDef,
			}
		} else {
			LineRole::Nested
		};

		return Some(LineStart {
			indent: depth(line_node),
			role,
		});
	}

	let body = starting_nodes.iter().rev().find(|node| is_body(node))?;
	let is_else_if = body.kind() == SyntaxKind::IfStmt
		&& body
			.parent()
			.is_some_and(|parent| parent.kind() == SyntaxKind::ElseBranch);
	let is_braced = body.kind() == SyntaxKind::Block;
	if is_braced || !has_source_line_break {
		return None;
	}

	let owner = body.parent()?;
	let indent = if is_else_if { depth(&owner) } else { depth(&owner) + 1 };

	Some(LineStart {
		indent,
		role: LineRole::Nested,
	})
}

fn is_line_node(node: &SyntaxNode) -> bool {
	let Some(parent) = node.parent() else {
		return false;
	};

	match parent.kind() {
		SyntaxKind::Root => true,
		SyntaxKind::Block | SyntaxKind::CaseClause | SyntaxKind::DefaultClause => is_statement(node.kind()),
		SyntaxKind::StructDef => node.kind() == SyntaxKind::StructField,
		SyntaxKind::SwitchStmt => matches!(node.kind(), SyntaxKind::CaseClause | SyntaxKind::DefaultClause),
		_ => false,
	}
}

/// Whether `node` is the statement controlled by an `if`, `else`, `for`, `while` or `do`.
fn is_body(node: &SyntaxNode) -> bool {
	if !is_statement(node.kind()) {
		return false;
	}

	let Some(parent) = node.parent() else {
		return false;
	};
	let previous = previous_significant_sibling(node);

	match parent.kind() {
		SyntaxKind::IfStmt | SyntaxKind::ForStmt | SyntaxKind::WhileStmt => previous == Some(SyntaxKind::RParen),
		SyntaxKind::DoWhileStmt => previous == Some(SyntaxKind::DoKw),
		SyntaxKind::ElseBranch => previous == Some(SyntaxKind::ElseKw),
		_ => false,
	}
}
