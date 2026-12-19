//! The lossless syntax tree: every node and token of a shader in one flat list, in the order they appear.
//!
//! A node's descendants directly follow it, so walking a subtree is a walk over a slice, and nodes and tokens are
//! plain indices into the list.

use std::fmt;

use text_size::{TextRange, TextSize};

use crate::SyntaxKind;

/// How much of a long token's text the debug output shows.
const DEBUG_TEXT_LIMIT: usize = 25;

/// A node or token of the tree.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Element {
	pub(crate) kind: SyntaxKind,
	/// The index of the node this is in. The root is its own parent.
	pub(crate) parent: u32,
	pub(crate) start: u32,
	pub(crate) end: u32,
	/// The index after the last element inside this one: the next sibling, if there is one.
	pub(crate) subtree_end: u32,
}

/// A parsed shader: its text and the nodes and tokens that cover it.
#[derive(Debug, Clone)]
pub struct Tree {
	pub(crate) text: Box<str>,
	pub(crate) elements: Vec<Element>,
}

impl Tree {
	#[must_use]
	pub fn root(&self) -> SyntaxNode<'_> {
		SyntaxNode { tree: self, index: 0 }
	}

	#[must_use]
	pub fn text(&self) -> &str {
		&self.text
	}

	/// How many nodes and tokens the tree has.
	#[must_use]
	pub fn len(&self) -> usize {
		self.elements.len()
	}

	#[must_use]
	pub fn is_empty(&self) -> bool {
		self.elements.is_empty()
	}

	/// Every node and token in the order they appear, with the nodes entered and left around their contents.
	#[must_use]
	pub fn walk(&self) -> Walk<'_> {
		Walk {
			tree: self,
			index: 0,
			open: Vec::new(),
		}
	}

	fn element(&self, index: u32) -> &Element {
		&self.elements[index as usize]
	}

	fn element_at(&self, index: u32) -> SyntaxElement<'_> {
		if self.element(index).kind.is_token() {
			SyntaxElement::Token(SyntaxToken { tree: self, index })
		} else {
			SyntaxElement::Node(SyntaxNode { tree: self, index })
		}
	}

	fn text_range(&self, index: u32) -> TextRange {
		let element = self.element(index);
		TextRange::new(TextSize::new(element.start), TextSize::new(element.end))
	}

	fn element_text(&self, index: u32) -> &str {
		let element = self.element(index);
		&self.text[element.start as usize..element.end as usize]
	}

	fn parent(&self, index: u32) -> Option<SyntaxNode<'_>> {
		(index != 0).then(|| SyntaxNode {
			tree: self,
			index: self.element(index).parent,
		})
	}
}

/// A step of [`Tree::walk`].
#[derive(Debug, Clone, Copy)]
pub enum WalkEvent<'t> {
	Enter(SyntaxKind),
	Token(SyntaxKind, &'t str),
	Leave,
}

/// See [`Tree::walk`].
pub struct Walk<'t> {
	tree: &'t Tree,
	index: u32,
	/// Where each node the walk is inside ends.
	open: Vec<u32>,
}

impl<'t> Iterator for Walk<'t> {
	type Item = WalkEvent<'t>;

	fn next(&mut self) -> Option<WalkEvent<'t>> {
		if self.open.last().is_some_and(|&end| end == self.index) {
			self.open.pop();
			return Some(WalkEvent::Leave);
		}

		let element = self.tree.elements.get(self.index as usize)?;
		let index = self.index;
		self.index += 1;
		if element.kind.is_token() {
			return Some(WalkEvent::Token(element.kind, self.tree.element_text(index)));
		}

		self.open.push(element.subtree_end);
		Some(WalkEvent::Enter(element.kind))
	}
}

/// A node of a syntax tree: a piece of syntax made of tokens and other nodes.
#[derive(Clone, Copy)]
pub struct SyntaxNode<'t> {
	tree: &'t Tree,
	index: u32,
}

/// A token of a syntax tree: a piece of text the lexer produced.
#[derive(Clone, Copy)]
pub struct SyntaxToken<'t> {
	tree: &'t Tree,
	index: u32,
}

/// A node or a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxElement<'t> {
	Node(SyntaxNode<'t>),
	Token(SyntaxToken<'t>),
}

impl<'t> SyntaxNode<'t> {
	#[must_use]
	pub fn kind(self) -> SyntaxKind {
		self.tree.element(self.index).kind
	}

	#[must_use]
	pub fn text_range(self) -> TextRange {
		self.tree.text_range(self.index)
	}

	/// The text the node covers, comments and whitespace inside it included.
	#[must_use]
	pub fn text(self) -> &'t str {
		self.tree.element_text(self.index)
	}

	#[must_use]
	pub fn tree(self) -> &'t Tree {
		self.tree
	}

	/// The position of the node among the nodes and tokens of its tree, which identifies it.
	#[must_use]
	pub fn index(self) -> usize {
		self.index as usize
	}

	#[must_use]
	pub fn parent(self) -> Option<SyntaxNode<'t>> {
		self.tree.parent(self.index)
	}

	/// The node and the nodes it is in, innermost first.
	pub fn ancestors(self) -> impl Iterator<Item = SyntaxNode<'t>> {
		std::iter::successors(Some(self), |node| node.parent())
	}

	/// The nodes directly inside this one.
	#[must_use]
	pub fn children(self) -> Children<'t> {
		Children {
			elements: self.children_with_tokens(),
		}
	}

	/// The nodes and tokens directly inside this one.
	#[must_use]
	pub fn children_with_tokens(self) -> ChildElements<'t> {
		ChildElements {
			tree: self.tree,
			index: self.index + 1,
			end: self.tree.element(self.index).subtree_end,
		}
	}

	/// The tokens directly inside this one.
	pub fn child_tokens(self) -> impl Iterator<Item = SyntaxToken<'t>> {
		self.children_with_tokens().filter_map(SyntaxElement::into_token)
	}

	#[must_use]
	pub fn first_child(self) -> Option<SyntaxNode<'t>> {
		self.children().next()
	}

	/// The node and every node inside it, in the order they appear.
	pub fn descendants(self) -> impl Iterator<Item = SyntaxNode<'t>> {
		self.descendants_with_tokens().filter_map(SyntaxElement::into_node)
	}

	/// The node and every node and token inside it, in the order they appear.
	pub fn descendants_with_tokens(self) -> impl Iterator<Item = SyntaxElement<'t>> {
		let tree = self.tree;
		(self.index..tree.element(self.index).subtree_end).map(|index| tree.element_at(index))
	}

	/// Every token inside the node, in the order they appear.
	pub fn tokens(self) -> impl DoubleEndedIterator<Item = SyntaxToken<'t>> {
		let tree = self.tree;
		(self.index + 1..tree.element(self.index).subtree_end)
			.filter(|&index| tree.element(index).kind.is_token())
			.map(|index| SyntaxToken { tree, index })
	}

	#[must_use]
	pub fn first_token(self) -> Option<SyntaxToken<'t>> {
		self.tokens().next()
	}

	#[must_use]
	pub fn last_token(self) -> Option<SyntaxToken<'t>> {
		self.tokens().next_back()
	}
}

impl<'t> SyntaxToken<'t> {
	#[must_use]
	pub fn kind(self) -> SyntaxKind {
		self.tree.element(self.index).kind
	}

	#[must_use]
	pub fn text_range(self) -> TextRange {
		self.tree.text_range(self.index)
	}

	#[must_use]
	pub fn text(self) -> &'t str {
		self.tree.element_text(self.index)
	}

	/// The node the token is directly in.
	#[must_use]
	pub fn parent(self) -> SyntaxNode<'t> {
		SyntaxNode {
			tree: self.tree,
			index: self.tree.element(self.index).parent,
		}
	}

	/// The token after this one in the text, wherever it is in the tree.
	#[must_use]
	pub fn next_token(self) -> Option<SyntaxToken<'t>> {
		let tree = self.tree;
		let end = u32::try_from(tree.elements.len()).unwrap_or(u32::MAX);
		(self.index + 1..end)
			.find(|&index| tree.element(index).kind.is_token())
			.map(|index| SyntaxToken { tree, index })
	}

	/// The token before this one in the text, wherever it is in the tree.
	#[must_use]
	pub fn prev_token(self) -> Option<SyntaxToken<'t>> {
		let tree = self.tree;
		(0..self.index)
			.rev()
			.find(|&index| tree.element(index).kind.is_token())
			.map(|index| SyntaxToken { tree, index })
	}
}

impl<'t> SyntaxElement<'t> {
	#[must_use]
	pub fn kind(self) -> SyntaxKind {
		match self {
			SyntaxElement::Node(node) => node.kind(),
			SyntaxElement::Token(token) => token.kind(),
		}
	}

	#[must_use]
	pub fn text_range(self) -> TextRange {
		match self {
			SyntaxElement::Node(node) => node.text_range(),
			SyntaxElement::Token(token) => token.text_range(),
		}
	}

	#[must_use]
	pub fn into_node(self) -> Option<SyntaxNode<'t>> {
		match self {
			SyntaxElement::Node(node) => Some(node),
			SyntaxElement::Token(_) => None,
		}
	}

	#[must_use]
	pub fn into_token(self) -> Option<SyntaxToken<'t>> {
		match self {
			SyntaxElement::Node(_) => None,
			SyntaxElement::Token(token) => Some(token),
		}
	}
}

/// See [`SyntaxNode::children_with_tokens`].
#[derive(Clone)]
pub struct ChildElements<'t> {
	tree: &'t Tree,
	index: u32,
	end: u32,
}

impl<'t> Iterator for ChildElements<'t> {
	type Item = SyntaxElement<'t>;

	fn next(&mut self) -> Option<SyntaxElement<'t>> {
		if self.index >= self.end {
			return None;
		}

		let index = self.index;
		self.index = self.tree.element(index).subtree_end;
		Some(self.tree.element_at(index))
	}
}

/// See [`SyntaxNode::children`].
#[derive(Clone)]
pub struct Children<'t> {
	elements: ChildElements<'t>,
}

impl<'t> Iterator for Children<'t> {
	type Item = SyntaxNode<'t>;

	fn next(&mut self) -> Option<SyntaxNode<'t>> {
		self.elements.find_map(SyntaxElement::into_node)
	}
}

impl PartialEq for SyntaxNode<'_> {
	fn eq(&self, other: &Self) -> bool {
		self.index == other.index && std::ptr::eq(self.tree, other.tree)
	}
}

impl Eq for SyntaxNode<'_> {}

impl PartialEq for SyntaxToken<'_> {
	fn eq(&self, other: &Self) -> bool {
		self.index == other.index && std::ptr::eq(self.tree, other.tree)
	}
}

impl Eq for SyntaxToken<'_> {}

impl fmt::Display for SyntaxNode<'_> {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(self.text())
	}
}

impl fmt::Display for SyntaxToken<'_> {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(self.text())
	}
}

impl fmt::Debug for SyntaxToken<'_> {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(formatter, "{:?}@{:?}", self.kind(), self.text_range())?;
		let text = self.text();
		if text.len() < DEBUG_TEXT_LIMIT {
			return write!(formatter, " {text:?}");
		}

		let shown_length = (DEBUG_TEXT_LIMIT - 4..DEBUG_TEXT_LIMIT)
			.find(|&length| text.is_char_boundary(length))
			.unwrap_or(0);
		write!(formatter, " {:?}", format!("{} ...", &text[..shown_length]))
	}
}

/// Prints the node as `Kind@start..end`, or with `{:#?}` the whole subtree, one element per line.
impl fmt::Debug for SyntaxNode<'_> {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		if !formatter.alternate() {
			return write!(formatter, "{:?}@{:?}", self.kind(), self.text_range());
		}

		let tree = self.tree;
		let end = tree.element(self.index).subtree_end;
		let mut open: Vec<u32> = Vec::new();
		for index in self.index..end {
			while open.last().is_some_and(|&open_end| open_end <= index) {
				open.pop();
			}
			for _ in 0..open.len() {
				formatter.write_str("  ")?;
			}
			match tree.element_at(index) {
				SyntaxElement::Node(node) => {
					writeln!(formatter, "{node:?}")?;
					open.push(tree.element(index).subtree_end);
				}
				SyntaxElement::Token(token) => writeln!(formatter, "{token:?}")?,
			}
		}

		Ok(())
	}
}
