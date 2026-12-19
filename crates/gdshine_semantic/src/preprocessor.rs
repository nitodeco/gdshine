//! Godot's shader preprocessor: includes, macros and conditional compilation.
//!
//! The output is the code Godot's compiler sees, with a map from every piece of it back to where it came from, so
//! problems found in the output can be reported in the original files.

use std::borrow::Cow;
use std::ops::Range;

use gdshine_syntax::{SyntaxKind, Token, tokenize};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

/// How deep includes may nest, as in Godot.
const MAX_INCLUDE_DEPTH: usize = 25;
/// How many macro expansions one token may go through before giving up, against runaway recursion.
const MAX_EXPANSION_DEPTH: usize = 64;
/// How many tokens one macro invocation may expand to. Macros that use other macros several times grow exponentially.
const MAX_EXPANSION_TOKENS: usize = 1 << 16;

const TOKEN_PASTE: &str = "##";

/// The predefined macros Godot adds, with the values of the Forward+ renderer.
const BUILTIN_DEFINES: &[(&str, &str)] = &[
	("CURRENT_RENDERER", "2"),
	("RENDERER_COMPATIBILITY", "0"),
	("RENDERER_MOBILE", "1"),
	("RENDERER_FORWARD_PLUS", "2"),
];

/// Finds the files that `#include` directives name.
pub trait IncludeResolver {
	/// Resolves `include` as written in a directive of `from_file`, returning a stable identity for the file (such as
	/// its canonical path) and its text, or `None` if it doesn't exist.
	fn resolve(&self, from_file: &str, include: &str) -> Option<(String, String)>;
}

/// An include resolver for shaders analyzed on their own, where every include fails to resolve.
pub struct NoIncludes;

impl IncludeResolver for NoIncludes {
	fn resolve(&self, _from_file: &str, _include: &str) -> Option<(String, String)> {
		None
	}
}

/// A file that contributed to the output: the shader itself (index 0) or an included file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile<'a> {
	pub name: Cow<'a, str>,
	pub text: Cow<'a, str>,
	/// The file and range of the `#include` that brought this file in, or `None` for the shader itself.
	pub maybe_included_at: Option<(usize, Range<usize>)>,
}

/// A piece of the output and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Segment {
	output: Range<usize>,
	file: usize,
	source: Range<usize>,
	/// Whether the output is a verbatim copy of the source, so offsets inside it map one to one.
	is_copy: bool,
}

/// A problem found while preprocessing, located in one of the source files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreprocessorError {
	pub message: String,
	pub file: usize,
	pub range: Range<usize>,
}

/// The preprocessed code and how to map it back.
#[derive(Debug, Default)]
pub struct Preprocessed<'a> {
	pub text: Cow<'a, str>,
	pub files: Vec<SourceFile<'a>>,
	pub errors: Vec<PreprocessorError>,
	/// The names of all macros defined anywhere, active or not.
	pub macro_names: HashSet<String>,
	/// Whether preprocessing changed nothing, so the output is the shader itself.
	pub is_unchanged: bool,
	segments: Vec<Segment>,
}

/// A location in one of the source files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
	pub file: usize,
	pub range: Range<usize>,
}

impl Preprocessed<'_> {
	/// The range in the shader itself that a location stands for: the location, or the `#include` that led to it.
	#[must_use]
	pub fn main_file_range(&self, location: &SourceLocation) -> Range<usize> {
		let mut file = location.file;
		let mut range = location.range.clone();
		while let Some((including_file, include_range)) =
			self.files.get(file).and_then(|source| source.maybe_included_at.clone())
		{
			file = including_file;
			range = include_range;
		}
		range
	}

	/// Where a range of the output came from. A range that spans pieces from several places maps to where it starts.
	#[must_use]
	pub fn source_location(&self, output: Range<usize>) -> SourceLocation {
		let index = self
			.segments
			.partition_point(|segment| segment.output.end <= output.start)
			.min(self.segments.len().saturating_sub(1));
		let Some(segment) = self.segments.get(index) else {
			return SourceLocation { file: 0, range: 0..0 };
		};

		if !segment.is_copy {
			return SourceLocation {
				file: segment.file,
				range: segment.source.clone(),
			};
		}

		let start = segment.source.start + output.start.saturating_sub(segment.output.start);
		let end_in_segment = output.end.min(segment.output.end).max(output.start);
		let end = segment.source.start + end_in_segment.saturating_sub(segment.output.start);
		SourceLocation {
			file: segment.file,
			range: start.min(segment.source.end)..end.min(segment.source.end),
		}
	}
}

/// Preprocesses a shader as Godot does.
#[must_use]
pub fn preprocess<'a>(name: &'a str, text: &'a str, resolver: &dyn IncludeResolver) -> Preprocessed<'a> {
	preprocess_tokens(name, text, &tokenize(text).tokens, resolver)
}

/// Whether a shader with these tokens has nothing to preprocess: no directives and no predefined macros.
fn has_nothing_to_preprocess(text: &str, tokens: &[Token]) -> bool {
	let shortest_define = BUILTIN_DEFINES.iter().map(|(name, _)| name.len()).min().unwrap_or(0);
	let mut offset = 0;
	tokens.iter().all(|token| {
		let start = offset;
		offset += usize::from(token.len);
		match token.kind {
			SyntaxKind::PreprocessorDirective => false,
			SyntaxKind::Ident if offset - start >= shortest_define => {
				let word = &text[start..offset];
				!BUILTIN_DEFINES.iter().any(|(name, _)| *name == word)
			}
			_ => true,
		}
	})
}

/// Preprocesses a shader that is already split into `tokens`, as [`tokenize`] does.
#[must_use]
pub fn preprocess_tokens<'a>(
	name: &'a str,
	text: &'a str,
	tokens: &[Token],
	resolver: &dyn IncludeResolver,
) -> Preprocessed<'a> {
	let main_file = SourceFile {
		name: Cow::Borrowed(name),
		text: Cow::Borrowed(text),
		maybe_included_at: None,
	};
	if has_nothing_to_preprocess(text, tokens) {
		let segment = Segment {
			output: 0..text.len(),
			file: 0,
			source: 0..text.len(),
			is_copy: true,
		};
		return Preprocessed {
			text: Cow::Borrowed(text),
			files: vec![main_file],
			is_unchanged: true,
			segments: if text.is_empty() { Vec::new() } else { vec![segment] },
			..Preprocessed::default()
		};
	}

	let mut preprocessor = Preprocessor {
		resolver,
		text: String::with_capacity(text.len()),
		output: Preprocessed::default(),
		macros: BUILTIN_DEFINES
			.iter()
			.map(|(name, value)| {
				let body = vec![(SyntaxKind::IntNumber, (*value).to_owned())];
				((*name).to_owned(), Macro { parameters: None, body })
			})
			.collect(),
		included: HashSet::default(),
		include_stack: vec![name.to_owned()],
		include_depth: 0,
	};
	preprocessor.included.insert(name.to_owned());
	preprocessor.output.files.push(main_file);
	preprocessor.file(0, text, &source_tokens(text, tokens));

	let mut output = preprocessor.output;
	output.is_unchanged = preprocessor.text == text;
	output.text = Cow::Owned(preprocessor.text);
	output
}

#[derive(Debug, Clone)]
struct Macro {
	parameters: Option<Vec<String>>,
	body: Vec<(SyntaxKind, String)>,
}

/// One level of `#if` nesting. The flags are independent facts about the conditional.
#[allow(clippy::struct_excessive_bools)]
struct Condition {
	/// Whether the code in the current branch is compiled.
	is_active: bool,
	/// Whether an earlier branch of this conditional was taken.
	was_taken: bool,
	/// Whether the enclosing code is compiled.
	is_parent_active: bool,
	has_else: bool,
	range: Range<usize>,
}

/// Whether `text` is a single valid shader identifier (`[A-Za-z_][A-Za-z0-9_]*`).
fn is_valid_identifier(text: &str) -> bool {
	let mut chars = text.chars();
	chars
		.next()
		.is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
		&& chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

struct Preprocessor<'a, 'r> {
	resolver: &'r dyn IncludeResolver,
	/// The preprocessed code so far.
	text: String,
	output: Preprocessed<'a>,
	macros: HashMap<String, Macro>,
	included: HashSet<String>,
	include_stack: Vec<String>,
	include_depth: usize,
}

/// A token of a source file, with its position.
struct SourceToken<'a> {
	kind: SyntaxKind,
	text: &'a str,
	range: Range<usize>,
}

fn source_tokens<'t>(text: &'t str, tokens: &[Token]) -> Vec<SourceToken<'t>> {
	let mut offset = 0;
	tokens
		.iter()
		.map(|token| {
			let length = usize::from(token.len);
			let range = offset..offset + length;
			offset += length;
			SourceToken {
				kind: token.kind,
				text: &text[range.clone()],
				range,
			}
		})
		.collect()
}

impl Preprocessor<'_, '_> {
	/// Preprocesses the text of the file at index `file`, which is split into `tokens`.
	fn file(&mut self, file: usize, text: &str, tokens: &[SourceToken<'_>]) {
		let mut conditions: Vec<Condition> = Vec::new();
		// Where the code that is copied unchanged since the last directive or macro starts.
		let mut maybe_copy_start: Option<usize> = None;
		let mut index = 0;
		while let Some(token) = tokens.get(index) {
			let is_active = conditions.last().is_none_or(|condition| condition.is_active);
			let is_directive = token.kind == SyntaxKind::PreprocessorDirective;
			let is_macro = token.kind == SyntaxKind::Ident && self.macros.contains_key(token.text);
			if is_active && !is_directive && !is_macro {
				maybe_copy_start.get_or_insert(token.range.start);
				index += 1;
				continue;
			}

			if let Some(start) = maybe_copy_start.take() {
				self.emit_copy(file, start..token.range.start, &text[start..token.range.start]);
			}
			if is_directive {
				self.directive(file, token, &mut conditions);
				index += 1;
			} else if is_active {
				index = self.expand_invocation(file, tokens, index);
			} else {
				index += 1;
			}
		}
		if let Some(start) = maybe_copy_start {
			self.emit_copy(file, start..text.len(), &text[start..]);
		}

		for condition in conditions {
			self.error(file, condition.range, "Unmatched conditional statement.");
		}
	}

	fn emit_copy(&mut self, file: usize, source: Range<usize>, text: &str) {
		let start = self.text.len();
		self.text.push_str(text);
		let is_copy = text.len() == source.len();
		self.push_segment(start..self.text.len(), file, source, is_copy);
	}

	fn emit_expansion(&mut self, file: usize, source: Range<usize>, text: &str) {
		let start = self.text.len();
		self.text.push_str(text);
		self.push_segment(start..self.text.len(), file, source, false);
	}

	fn push_segment(&mut self, output: Range<usize>, file: usize, source: Range<usize>, is_copy: bool) {
		if output.is_empty() {
			return;
		}

		if let Some(last) = self.output.segments.last_mut()
			&& last.is_copy
			&& is_copy
			&& last.file == file
			&& last.output.end == output.start
			&& last.source.end == source.start
		{
			last.output.end = output.end;
			last.source.end = source.end;
			return;
		}

		self.output.segments.push(Segment {
			output,
			file,
			source,
			is_copy,
		});
	}

	fn error(&mut self, file: usize, range: Range<usize>, message: impl Into<String>) {
		self.output.errors.push(PreprocessorError {
			message: message.into(),
			file,
			range,
		});
	}

	fn directive(&mut self, file: usize, token: &SourceToken<'_>, conditions: &mut Vec<Condition>) {
		let content = strip_comments(&token.text.replace("\\\r\n", " ").replace("\\\n", " "));
		let content = content.trim_start_matches('#').trim();
		let (name, argument) = content
			.split_once(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
			.map_or((content, ""), |(name, argument)| (name, argument.trim()));
		let range = token.range.clone();
		let is_active = conditions.last().is_none_or(|condition| condition.is_active);

		match name {
			"if" | "ifdef" | "ifndef" => {
				let is_taken = is_active && self.condition_value(file, &range, name, argument);
				conditions.push(Condition {
					is_active: is_taken,
					was_taken: is_taken,
					is_parent_active: is_active,
					has_else: false,
					range,
				});
			}
			"elif" => {
				let Some(condition) = conditions.last() else {
					self.error(file, range, "Unmatched 'elif' directive.");
					return;
				};
				if condition.has_else {
					self.error(file, range, "Unmatched 'elif' directive.");
					return;
				}
				let can_take = condition.is_parent_active && !condition.was_taken;
				let is_taken = can_take && self.condition_value(file, &range, "if", argument);
				if let Some(condition) = conditions.last_mut() {
					condition.is_active = is_taken;
					condition.was_taken |= is_taken;
				}
			}
			"else" => {
				let Some(condition) = conditions.last_mut() else {
					self.error(file, range, "Unmatched 'else' directive.");
					return;
				};
				if condition.has_else {
					self.error(file, range, "Unmatched 'else' directive.");
					return;
				}
				if !argument.is_empty() {
					self.error(file, range, "Invalid 'else' directive.");
					return;
				}
				condition.is_active = condition.is_parent_active && !condition.was_taken;
				condition.was_taken = true;
				condition.has_else = true;
			}
			"endif" => {
				if conditions.pop().is_none() {
					self.error(file, range, "Unmatched 'endif' directive.");
				} else if !argument.is_empty() {
					self.error(file, range, "Invalid 'endif' directive.");
				}
			}
			_ if !is_active => {}
			"define" => self.define(file, range, argument),
			"undef" => {
				if !is_valid_identifier(argument) {
					self.error(file, range, "Invalid 'undef' directive.");
				} else if BUILTIN_DEFINES.iter().any(|(builtin, _)| *builtin == argument) {
					self.error(file, range, "Cannot use 'undef' on built-in define.");
				} else {
					self.macros.remove(argument);
				}
			}
			"include" => self.include(file, range, argument),
			"error" => {
				let message = argument.trim_matches('"');
				self.error(file, range, message.to_owned());
			}
			"pragma" => {
				if argument != "disable_preprocessor" {
					self.error(file, range, "Invalid 'pragma' directive.");
				}
			}
			_ => self.error(file, range, "Unknown directive."),
		}
	}

	fn define(&mut self, file: usize, range: Range<usize>, argument: &str) {
		let name_length = argument
			.find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
			.unwrap_or(argument.len());
		let (name, rest) = argument.split_at(name_length);
		if !is_valid_identifier(name) {
			self.error(file, range, "Invalid macro name.");
			return;
		}

		let (parameters, body) = match rest.strip_prefix('(') {
			Some(rest) => {
				let Some((parameter_list, body)) = rest.split_once(')') else {
					self.error(file, range, "Invalid macro argument list.");
					return;
				};
				let parameters = if parameter_list.trim().is_empty() {
					Vec::new()
				} else {
					let mut parsed = Vec::new();
					for raw in parameter_list.split(',') {
						let trimmed = raw.trim();
						if trimmed.is_empty() {
							self.error(file, range, "Invalid macro argument list.");
							return;
						}
						if trimmed.chars().any(char::is_whitespace) {
							self.error(file, range, "Expected a comma in the macro argument list.");
							return;
						}
						if !is_valid_identifier(trimmed) {
							self.error(file, range, "Invalid argument name.");
							return;
						}
						parsed.push(trimmed.to_owned());
					}
					parsed
				};
				(Some(parameters), body)
			}
			None => (None, rest),
		};

		if self.macros.contains_key(name) {
			self.error(file, range, "Macro redefinition.");
			return;
		}

		let body = body.trim();
		if body.starts_with(TOKEN_PASTE) {
			self.error(file, range, "'##' must not appear at beginning of macro expansion.");
			return;
		}
		if body.ends_with(TOKEN_PASTE) {
			self.error(file, range, "'##' must not appear at end of macro expansion.");
			return;
		}
		let body = merge_token_pasting(
			source_tokens(body, &tokenize(body).tokens)
				.into_iter()
				.filter(|token| !matches!(token.kind, SyntaxKind::LineComment | SyntaxKind::BlockComment))
				.map(|token| (token.kind, token.text.to_owned())),
		);
		self.output.macro_names.insert(name.to_owned());
		self.macros.insert(name.to_owned(), Macro { parameters, body });
	}

	fn include(&mut self, file: usize, range: Range<usize>, argument: &str) {
		let Some(path) = argument.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else {
			self.error(file, range, "Invalid path.");
			return;
		};

		let Some((name, text)) = self.resolver.resolve(&self.output.files[file].name, path) else {
			self.error(file, range, format!("Shader include file does not exist: {path}"));
			return;
		};

		if self.include_stack.contains(&name) {
			self.error(file, range, format!("Cyclic include found: {path}"));
			return;
		}

		if !self.included.insert(name.clone()) {
			return;
		}

		if self.include_depth >= MAX_INCLUDE_DEPTH {
			self.error(file, range, "Shader max include depth exceeded.");
			return;
		}

		let first_new_file = self.output.files.len();
		let first_new_error = self.output.errors.len();
		self.include_stack.push(name.clone());
		self.output.files.push(SourceFile {
			name: Cow::Owned(name),
			text: Cow::Borrowed(""),
			maybe_included_at: Some((file, range.clone())),
		});
		self.include_depth += 1;
		self.file(first_new_file, &text, &source_tokens(&text, &tokenize(&text).tokens));
		self.include_depth -= 1;
		self.include_stack.pop();
		self.output.files[first_new_file].text = Cow::Owned(text);

		let new_errors = self.output.errors.split_off(first_new_error);
		for included_error in new_errors {
			let message = if included_error.file >= first_new_file {
				let location = &self.output.files[included_error.file];
				let line = location.text[..included_error.range.start.min(location.text.len())]
					.matches('\n')
					.count()
					+ 1;
				format!("in {}:{line}: {}", location.name, included_error.message)
			} else {
				included_error.message
			};
			self.error(file, range.clone(), message);
		}
		self.text.push('\n');
	}

	/// Evaluates the condition of an `#if`, `#ifdef` or `#ifndef`.
	fn condition_value(&mut self, file: usize, range: &Range<usize>, directive: &str, argument: &str) -> bool {
		match directive {
			"ifdef" | "ifndef" => {
				if !is_valid_identifier(argument) {
					self.error(file, range.clone(), format!("Invalid '{directive}' directive."));
					return false;
				}
				let is_defined = self.macros.contains_key(argument);
				if directive == "ifdef" { is_defined } else { !is_defined }
			}
			_ => {
				if argument.is_empty() {
					self.error(file, range.clone(), "Missing condition.");
					return false;
				}

				let tokens = self.condition_tokens(argument);
				if let Some(value) = evaluate_condition(&tokens) {
					value != 0
				} else {
					self.error(file, range.clone(), "Condition evaluation error.");
					false
				}
			}
		}
	}

	/// The tokens of a condition with `defined` resolved and macros expanded.
	fn condition_tokens(&self, argument: &str) -> Vec<(SyntaxKind, String)> {
		let raw: Vec<(SyntaxKind, String)> = source_tokens(argument, &tokenize(argument).tokens)
			.into_iter()
			.filter(|token| !token.kind.is_trivia())
			.map(|token| (token.kind, token.text.to_owned()))
			.collect();

		let mut resolved = Vec::new();
		let mut index = 0;
		while let Some((kind, text)) = raw.get(index) {
			if *kind == SyntaxKind::Ident && text == "defined" {
				let is_parenthesized = raw.get(index + 1).is_some_and(|(kind, _)| *kind == SyntaxKind::LParen);
				let name_index = if is_parenthesized { index + 2 } else { index + 1 };
				let is_defined = raw
					.get(name_index)
					.is_some_and(|(_, name)| self.macros.contains_key(name));
				resolved.push((SyntaxKind::IntNumber, if is_defined { "1" } else { "0" }.to_owned()));
				index = name_index + if is_parenthesized { 2 } else { 1 };
				continue;
			}

			resolved.push((*kind, text.clone()));
			index += 1;
		}

		let mut expanded = Vec::new();
		self.expand_tokens(&resolved, &mut Vec::new(), &mut expanded, 0);
		expanded
	}

	/// Expands the macro invocation at `index`, emitting the result, and returns the index after it.
	fn expand_invocation(&mut self, file: usize, tokens: &[SourceToken<'_>], index: usize) -> usize {
		let token = &tokens[index];
		let Some(definition) = self.macros.get(token.text).cloned() else {
			return index + 1;
		};

		let invocation_tokens: Vec<(SyntaxKind, String)>;
		let end_index;
		if definition.parameters.is_some() {
			let Some(open_index) = (index + 1..tokens.len()).find(|&candidate| !tokens[candidate].kind.is_trivia())
			else {
				self.emit_copy(file, token.range.clone(), token.text);
				return index + 1;
			};
			if tokens[open_index].kind != SyntaxKind::LParen {
				self.emit_copy(file, token.range.clone(), token.text);
				return index + 1;
			}

			let mut depth = 0_usize;
			let mut close_index = None;
			for (candidate, candidate_token) in tokens.iter().enumerate().skip(open_index) {
				match candidate_token.kind {
					SyntaxKind::LParen => depth += 1,
					SyntaxKind::RParen => {
						depth -= 1;
						if depth == 0 {
							close_index = Some(candidate);
							break;
						}
					}
					_ => {}
				}
			}
			let Some(close_index) = close_index else {
				self.error(file, token.range.clone(), "Invalid macro argument list.");
				return tokens.len();
			};
			invocation_tokens = tokens[index..=close_index]
				.iter()
				.filter(|token| !matches!(token.kind, SyntaxKind::LineComment | SyntaxKind::BlockComment))
				.map(|token| (token.kind, token.text.to_owned()))
				.collect();
			end_index = close_index + 1;
		} else {
			invocation_tokens = vec![(token.kind, token.text.to_owned())];
			end_index = index + 1;
		}

		let mut expanded = Vec::new();
		let maybe_error = self.expand_tokens(&invocation_tokens, &mut Vec::new(), &mut expanded, 0);
		let source = token.range.start..tokens[end_index - 1].range.end;
		if let Some(message) = maybe_error {
			self.error(file, source.clone(), message);
		}

		let text = join_tokens(&expanded);
		self.emit_expansion(file, source, &text);
		end_index
	}

	/// Expands macros in a token list, appending the result. Returns an error message if an invocation is invalid.
	fn expand_tokens(
		&self,
		tokens: &[(SyntaxKind, String)],
		expanding: &mut Vec<String>,
		output: &mut Vec<(SyntaxKind, String)>,
		depth: usize,
	) -> Option<String> {
		let mut maybe_error = None;
		let mut index = 0;
		while let Some((kind, text)) = tokens.get(index) {
			if output.len() >= MAX_EXPANSION_TOKENS {
				return Some("Macro expansion limit exceeded.".to_owned());
			}

			let maybe_definition = (*kind == SyntaxKind::Ident && !expanding.contains(text))
				.then(|| self.macros.get(text))
				.flatten();
			let Some(definition) = maybe_definition.filter(|_| depth < MAX_EXPANSION_DEPTH) else {
				if *kind == SyntaxKind::Ident && depth >= MAX_EXPANSION_DEPTH && self.macros.contains_key(text) {
					maybe_error = Some("Macro expansion limit exceeded.".to_owned());
				}
				output.push((*kind, text.clone()));
				index += 1;
				continue;
			};

			let replacement = match &definition.parameters {
				None => {
					index += 1;
					definition.body.clone()
				}
				Some(parameters) => {
					let significant_next = tokens[index + 1..]
						.iter()
						.position(|(kind, _)| !kind.is_trivia())
						.map(|offset| index + 1 + offset);
					let Some(open_index) = significant_next.filter(|&next| tokens[next].0 == SyntaxKind::LParen) else {
						output.push((*kind, text.clone()));
						index += 1;
						continue;
					};

					let (arguments, close_index) = split_arguments(tokens, open_index);
					let Some(close_index) = close_index else {
						maybe_error = Some("Invalid macro argument list.".to_owned());
						index = tokens.len();
						continue;
					};
					index = close_index + 1;

					let is_empty_call = parameters.is_empty() && arguments.len() == 1 && arguments[0].is_empty();
					if arguments.len() != parameters.len() && !is_empty_call {
						maybe_error = Some("Invalid macro argument count.".to_owned());
						continue;
					}

					// Arguments are expanded before they are substituted, so a macro can be called in its own arguments.
					// Arguments that are pasted to other tokens are used as written.
					let has_pasting = definition.body.iter().any(|(_, text)| text == TOKEN_PASTE);
					if has_pasting {
						substitute(&definition.body, parameters, &arguments)
					} else {
						let mut expanded_arguments = Vec::with_capacity(arguments.len());
						for argument in &arguments {
							let mut expanded = Vec::new();
							if let Some(message) = self.expand_tokens(argument, expanding, &mut expanded, depth + 1) {
								maybe_error = Some(message);
							}
							expanded_arguments.push(expanded);
						}
						substitute(&definition.body, parameters, &expanded_arguments)
					}
				}
			};

			expanding.push(text.clone());
			if let Some(message) = self.expand_tokens(&replacement, expanding, output, depth + 1) {
				maybe_error = Some(message);
			}
			expanding.pop();
		}
		maybe_error
	}
}

/// Removes the comments from a directive, leaving alone what looks like one inside a string.
fn strip_comments(directive: &str) -> String {
	let mut stripped = String::with_capacity(directive.len());
	let mut is_in_string = false;
	let mut rest = directive;
	while let Some(character) = rest.chars().next() {
		if !is_in_string && rest.starts_with("//") {
			break;
		}
		if !is_in_string && rest.starts_with("/*") {
			rest = rest[2..].split_once("*/").map_or("", |(_, after)| after);
			stripped.push(' ');
			continue;
		}

		is_in_string ^= character == '"';
		stripped.push(character);
		rest = &rest[character.len_utf8()..];
	}
	stripped
}

/// The lexer reads `##` inside a macro body as two stray `#` tokens; this joins them back into one.
fn merge_token_pasting(tokens: impl Iterator<Item = (SyntaxKind, String)>) -> Vec<(SyntaxKind, String)> {
	let mut merged: Vec<(SyntaxKind, String)> = Vec::new();
	for (kind, text) in tokens {
		if text == "#"
			&& let Some(last) = merged.last_mut()
			&& last.1 == "#"
		{
			TOKEN_PASTE.clone_into(&mut last.1);
			continue;
		}
		merged.push((kind, text));
	}
	merged
}

/// Splits the arguments of a macro invocation whose `(` is at `open_index`, returning them and the index of the `)`.
fn split_arguments(
	tokens: &[(SyntaxKind, String)],
	open_index: usize,
) -> (Vec<Vec<(SyntaxKind, String)>>, Option<usize>) {
	let mut arguments = vec![Vec::new()];
	let mut depth = 0_usize;
	for (index, (kind, text)) in tokens.iter().enumerate().skip(open_index) {
		match kind {
			SyntaxKind::LParen => {
				depth += 1;
				if depth == 1 {
					continue;
				}
			}
			SyntaxKind::RParen => {
				depth -= 1;
				if depth == 0 {
					for argument in &mut arguments {
						trim_trivia(argument);
					}
					return (arguments, Some(index));
				}
			}
			SyntaxKind::Comma if depth == 1 => {
				arguments.push(Vec::new());
				continue;
			}
			_ => {}
		}
		if let Some(argument) = arguments.last_mut() {
			argument.push((*kind, text.clone()));
		}
	}
	(arguments, None)
}

fn trim_trivia(tokens: &mut Vec<(SyntaxKind, String)>) {
	while tokens.last().is_some_and(|(kind, _)| kind.is_trivia()) {
		tokens.pop();
	}
	let leading = tokens.iter().take_while(|(kind, _)| kind.is_trivia()).count();
	tokens.drain(..leading);
}

/// Replaces a macro's parameters in its body with the arguments, and joins tokens around `##`.
fn substitute(
	body: &[(SyntaxKind, String)],
	parameters: &[String],
	arguments: &[Vec<(SyntaxKind, String)>],
) -> Vec<(SyntaxKind, String)> {
	let mut substituted: Vec<(SyntaxKind, String)> = Vec::new();
	let mut is_pasting = false;
	for (kind, text) in body {
		if text == TOKEN_PASTE {
			is_pasting = true;
			continue;
		}
		if kind.is_trivia() && is_pasting {
			continue;
		}

		let replacement = match parameters.iter().position(|parameter| parameter == text) {
			Some(position) if *kind == SyntaxKind::Ident => arguments.get(position).cloned().unwrap_or_default(),
			_ => vec![(*kind, text.clone())],
		};

		if is_pasting {
			while substituted.last().is_some_and(|(kind, _)| kind.is_trivia()) {
				substituted.pop();
			}
			let mut replacement = replacement.into_iter();
			if let (Some(last), Some((_, first_text))) = (substituted.last_mut(), replacement.next()) {
				last.1.push_str(&first_text);
				last.0 = SyntaxKind::Ident;
			}
			substituted.extend(replacement);
			is_pasting = false;
		} else {
			substituted.extend(replacement);
		}
	}
	substituted
}

fn join_tokens(tokens: &[(SyntaxKind, String)]) -> String {
	let mut text = String::new();
	for (kind, token_text) in tokens {
		if kind.is_trivia() {
			text.push(' ');
		} else {
			if !text.is_empty() && !text.ends_with(' ') {
				text.push(' ');
			}
			text.push_str(token_text);
		}
	}
	text
}

/// Evaluates an `#if` condition: integer and float arithmetic, comparisons and logic, as Godot's expressions do.
fn evaluate_condition(tokens: &[(SyntaxKind, String)]) -> Option<i64> {
	let significant: Vec<&(SyntaxKind, String)> = tokens.iter().filter(|(kind, _)| !kind.is_trivia()).collect();
	let mut parser = ConditionParser {
		tokens: &significant,
		position: 0,
	};
	let value = parser.expression(0)?;
	(parser.position == significant.len()).then_some(value)
}

struct ConditionParser<'a> {
	tokens: &'a [&'a (SyntaxKind, String)],
	position: usize,
}

impl ConditionParser<'_> {
	fn peek(&self) -> Option<SyntaxKind> {
		self.tokens.get(self.position).map(|(kind, _)| *kind)
	}

	fn expression(&mut self, minimum_precedence: u8) -> Option<i64> {
		let mut left = self.unary()?;
		while let Some(kind) = self.peek() {
			let Some(precedence) = binary_precedence(kind) else {
				break;
			};
			if precedence < minimum_precedence {
				break;
			}
			self.position += 1;
			let right = self.expression(precedence + 1)?;
			left = apply_binary(kind, left, right)?;
		}
		Some(left)
	}

	fn unary(&mut self) -> Option<i64> {
		let (kind, text) = self.tokens.get(self.position)?;
		self.position += 1;
		match kind {
			SyntaxKind::Bang => Some(i64::from(self.unary()? == 0)),
			SyntaxKind::Minus => Some(-self.unary()?),
			SyntaxKind::Plus => self.unary(),
			SyntaxKind::Tilde => Some(!self.unary()?),
			SyntaxKind::LParen => {
				let value = self.expression(0)?;
				(self.peek() == Some(SyntaxKind::RParen)).then(|| {
					self.position += 1;
					value
				})
			}
			SyntaxKind::IntNumber => parse_integer(text),
			SyntaxKind::TrueKw => Some(1),
			SyntaxKind::FalseKw => Some(0),
			#[allow(clippy::cast_possible_truncation)]
			SyntaxKind::FloatNumber => text
				.trim_end_matches(['f', 'F'])
				.parse::<f64>()
				.ok()
				.map(|value| value as i64),
			_ => None,
		}
	}
}

fn parse_integer(text: &str) -> Option<i64> {
	let digits = text.trim_end_matches(['u', 'U']);
	match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
		Some(hex) => i64::from_str_radix(hex, 16).ok(),
		None => digits.parse().ok(),
	}
}

fn binary_precedence(kind: SyntaxKind) -> Option<u8> {
	let precedence = match kind {
		SyntaxKind::PipePipe => 1,
		SyntaxKind::AmpAmp => 2,
		SyntaxKind::Pipe => 3,
		SyntaxKind::Caret => 4,
		SyntaxKind::Amp => 5,
		SyntaxKind::EqEq | SyntaxKind::BangEq => 6,
		SyntaxKind::Lt | SyntaxKind::LtEq | SyntaxKind::Gt | SyntaxKind::GtEq => 7,
		SyntaxKind::Shl | SyntaxKind::Shr => 8,
		SyntaxKind::Plus | SyntaxKind::Minus => 9,
		SyntaxKind::Star | SyntaxKind::Slash | SyntaxKind::Percent => 10,
		_ => return None,
	};
	Some(precedence)
}

fn apply_binary(kind: SyntaxKind, left: i64, right: i64) -> Option<i64> {
	let value = match kind {
		SyntaxKind::PipePipe => i64::from(left != 0 || right != 0),
		SyntaxKind::AmpAmp => i64::from(left != 0 && right != 0),
		SyntaxKind::Pipe => left | right,
		SyntaxKind::Caret => left ^ right,
		SyntaxKind::Amp => left & right,
		SyntaxKind::EqEq => i64::from(left == right),
		SyntaxKind::BangEq => i64::from(left != right),
		SyntaxKind::Lt => i64::from(left < right),
		SyntaxKind::LtEq => i64::from(left <= right),
		SyntaxKind::Gt => i64::from(left > right),
		SyntaxKind::GtEq => i64::from(left >= right),
		SyntaxKind::Shl => left.checked_shl(u32::try_from(right).ok()?)?,
		SyntaxKind::Shr => left.checked_shr(u32::try_from(right).ok()?)?,
		SyntaxKind::Plus => left.checked_add(right)?,
		SyntaxKind::Minus => left.checked_sub(right)?,
		SyntaxKind::Star => left.checked_mul(right)?,
		SyntaxKind::Slash => left.checked_div(right).unwrap_or(0),
		SyntaxKind::Percent => left.checked_rem(right).unwrap_or(0),
		_ => return None,
	};
	Some(value)
}

#[cfg(test)]
#[path = "preprocessor.test.rs"]
mod tests;
