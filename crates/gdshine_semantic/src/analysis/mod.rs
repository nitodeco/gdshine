//! Name resolution, type checking and declaration checks, mirroring Godot's shader compiler.
//!
//! The analyzer reports what Godot would reject, with Godot's messages. Anything it can't work out gets an unknown
//! type, which never causes a diagnostic: a missed error is better than a false one.

mod declarations;
mod expressions;
mod statements;
mod ty;

use gdshine_syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TextRange};
use std::rc::Rc;

use rustc_hash::FxHashMap as HashMap;

use crate::builtins::{
	self, BuiltinVariable, CONSTANTS_STAGE, GLOBAL_STAGE, SHADER_TYPES, ShaderTypeInfo, StageFunction, StageInfo,
};
use crate::types::DataType;
use ty::{Access, Literal, Ty};

/// What a semantic diagnostic is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
	/// A name that refers to nothing.
	UndefinedName,
	/// Operands, conditions or initializers of the wrong type.
	TypeMismatch,
	/// A call that matches no function.
	InvalidCall,
	/// A write to something that can't be written.
	InvalidAssignment,
	/// A member or swizzle that doesn't exist.
	InvalidMember,
	/// An index of the wrong type or out of range.
	InvalidIndex,
	/// A name declared twice.
	Redefinition,
	/// An invalid or conflicting render or stencil mode.
	InvalidRenderMode,
	/// A uniform hint that doesn't fit its uniform.
	InvalidHint,
	/// A non-void function without a `return`.
	MissingReturn,
	/// A function that calls itself.
	Recursion,
	/// A missing or unknown `shader_type`.
	InvalidShaderType,
	/// A statement used where Godot doesn't allow it.
	InvalidStatement,
	/// A declaration Godot rejects, such as a constant without a value.
	InvalidDeclaration,
	/// A direct comparison of two floats.
	FloatComparison,
	/// `POSITION = vec4(VERTEX, ...)`, which changed meaning in Godot 4.3.
	MagicPositionWrite,
	/// More uniform data than a uniform buffer holds.
	DeviceLimitExceeded,
}

impl Check {
	/// Whether Godot reports this as a warning rather than an error.
	#[must_use]
	pub fn is_warning(self) -> bool {
		matches!(
			self,
			Check::FloatComparison | Check::MagicPositionWrite | Check::DeviceLimitExceeded
		)
	}
}

/// A problem the analyzer found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
	pub check: Check,
	pub message: String,
	pub range: TextRange,
}

/// How to analyze a file.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
	/// Whether the file is an include file, which has no `shader_type` and sees the built-ins of every shader type.
	pub is_include: bool,
	/// Whether names may come from somewhere the analyzer can't see, such as an include that couldn't be read. Unknown
	/// names are then not reported.
	pub has_hidden_names: bool,
}

/// Analyzes a parsed shader. Diagnostics are sorted by position.
#[must_use]
pub fn analyze(root: &SyntaxNode, options: Options) -> Vec<Diagnostic> {
	let mut analyzer = Analyzer::new(options);
	analyzer.root(root);
	let mut diagnostics = analyzer.diagnostics;
	diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start(), diagnostic.check));
	diagnostics
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GlobalKind {
	Uniform,
	Varying,
	Constant,
}

/// Filter, repeat and special texture hints on a sampler uniform, used to check that a custom function's sampler
/// parameter isn't called with incompatible textures.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct SamplerSettings {
	filter: Option<&'static str>,
	repeat: Option<&'static str>,
	hint: Option<&'static str>,
}

/// What kind of texture was passed to a custom function's sampler parameter on an earlier call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SamplerCallArg {
	Uniform(SamplerSettings),
	Builtin(&'static str),
}

/// Which stage first assigned a varying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VaryingStage {
	Unknown,
	Vertex,
	Fragment,
}

#[derive(Debug, Clone)]
struct Global {
	kind: GlobalKind,
	ty: Ty,
	maybe_literal: Option<Literal>,
	sampler_settings: SamplerSettings,
}

#[derive(Debug, Clone)]
struct Local {
	ty: Ty,
	access: Access,
	maybe_literal: Option<Literal>,
}

/// A local variable or parameter in scope.
struct LocalEntry<'t> {
	name: &'t str,
	local: Local,
	/// The entry of the variable with the same name that this one hides while it is in scope.
	maybe_hidden: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Qualifier {
	In,
	Out,
	Inout,
}

#[derive(Debug, Clone)]
struct Parameter {
	ty: Ty,
	qualifier: Qualifier,
}

#[derive(Debug, Clone)]
struct Function {
	return_ty: Ty,
	parameters: Vec<Parameter>,
	/// `discard` or fragment-only built-in functions used directly or transitively by this helper.
	restricted_uses: Vec<(&'static str, TextRange)>,
}

/// The function whose body is being analyzed.
#[derive(Debug)]
struct FunctionContext<'t> {
	name: &'t str,
	function: Function,
	/// The stage, when the function is one Godot calls, such as `fragment`.
	maybe_stage: Option<&'static StageInfo>,
	/// `discard` or fragment-only built-in functions used while analyzing a helper function.
	restricted_uses: Vec<(&'static str, TextRange)>,
}

struct Analyzer<'t> {
	options: Options,
	maybe_shader_type: Option<&'static ShaderTypeInfo>,
	structs: HashMap<&'t str, Rc<Vec<(&'t str, Ty)>>>,
	globals: HashMap<&'t str, Global>,
	varying_stages: HashMap<&'t str, VaryingStage>,
	varying_slot_count: u32,
	functions: HashMap<&'t str, Rc<Vec<Function>>>,
	/// First sampler texture passed to `(function_name, overload_index, parameter_index)`.
	sampler_call_args: HashMap<(&'t str, usize, usize), SamplerCallArg>,
	/// The local variables in scope, innermost last.
	locals: Vec<LocalEntry<'t>>,
	/// The entry in `locals` each name refers to.
	local_by_name: HashMap<&'t str, usize>,
	/// Where in `locals` each open scope starts, innermost last.
	scope_starts: Vec<usize>,
	maybe_function: Option<FunctionContext<'t>>,
	loop_depth: usize,
	/// How many loops a `continue` can reach.
	continue_depth: usize,
	switch_depth: usize,
	/// Render and stencil modes set so far: whether it is a stencil mode, the mode, and the text that set it.
	defined_modes: Vec<(bool, &'static str, String)>,
	has_open_uniform_group: bool,
	instance_uniform_count: usize,
	uniform_buffer_size: u64,
	maybe_uniform_buffer_exceeded_range: Option<TextRange>,
	/// The stages whose built-ins the code being analyzed sees.
	visible_stages: Vec<&'static StageInfo>,
	/// The type of the float and vector expressions analyzed so far, by the index of their node, for checks that
	/// look at operands after the fact.
	expression_types: Vec<Option<DataType>>,
	/// Buffers for the arguments of calls, kept to be reused.
	node_buffers: Vec<Vec<SyntaxNode<'t>>>,
	value_buffers: Vec<Vec<ty::Value>>,
	diagnostics: Vec<Diagnostic>,
}

/// The size of a uniform buffer Godot assumes when it warns about exceeding it.
const MAX_UNIFORM_BUFFER_SIZE: u64 = 65_536;

impl<'t> Analyzer<'t> {
	fn new(options: Options) -> Self {
		Self {
			options,
			maybe_shader_type: None,
			structs: HashMap::default(),
			globals: HashMap::default(),
			varying_stages: HashMap::default(),
			varying_slot_count: 0,
			functions: HashMap::default(),
			sampler_call_args: HashMap::default(),
			locals: Vec::new(),
			local_by_name: HashMap::default(),
			scope_starts: Vec::new(),
			maybe_function: None,
			loop_depth: 0,
			continue_depth: 0,
			switch_depth: 0,
			defined_modes: Vec::new(),
			has_open_uniform_group: false,
			instance_uniform_count: 0,
			uniform_buffer_size: 0,
			maybe_uniform_buffer_exceeded_range: None,
			expression_types: Vec::new(),
			node_buffers: Vec::new(),
			value_buffers: Vec::new(),
			visible_stages: Vec::new(),
			diagnostics: Vec::new(),
		}
	}

	fn report(&mut self, check: Check, message: impl Into<String>, range: TextRange) {
		self.diagnostics.push(Diagnostic {
			check,
			message: message.into(),
			range,
		});
	}

	/// Whether unknown names are reported: only when every name the shader can see is known.
	fn reports_unknown_names(&self) -> bool {
		!self.options.has_hidden_names && !self.options.is_include && self.maybe_shader_type.is_some()
	}

	fn root(&mut self, root: &SyntaxNode<'t>) {
		self.expression_types = vec![None; root.tree().len()];
		let maybe_shader_type_declaration = root.children().find(|child| child.kind() == SyntaxKind::ShaderTypeDecl);
		match maybe_shader_type_declaration {
			Some(declaration) => self.shader_type(&declaration),
			None if !self.options.is_include && root.children().next().is_some() => {
				let range = TextRange::empty(root.text_range().start());
				self.report(
					Check::InvalidShaderType,
					format!(
						"Expected 'shader_type' at the beginning of shader. Valid types are: {}.",
						valid_shader_types()
					),
					range,
				);
			}
			None => {}
		}

		for repeated in root
			.children()
			.filter(|child| child.kind() == SyntaxKind::ShaderTypeDecl)
			.skip(1)
		{
			self.report(
				Check::InvalidShaderType,
				"Shader type is already defined.",
				repeated.text_range(),
			);
		}

		self.update_visible_stages();
		for item in root.children() {
			match item.kind() {
				SyntaxKind::RenderModeDecl => self.modes(&item, false),
				SyntaxKind::StencilModeDecl => self.modes(&item, true),
				SyntaxKind::GroupUniformsDecl => self.group_uniforms(&item),
				SyntaxKind::UniformDecl => self.uniform(&item),
				SyntaxKind::VaryingDecl => self.varying(&item),
				SyntaxKind::StructDef => self.struct_definition(&item),
				SyntaxKind::VarDecl => self.global_constant(&item),
				SyntaxKind::FnDef => self.function(&item),
				_ => {}
			}
		}

		self.finish_uniform_buffer();
	}

	fn shader_type(&mut self, declaration: &SyntaxNode<'t>) {
		let Some(name) = first_token(declaration, SyntaxKind::Ident) else {
			return;
		};

		self.maybe_shader_type = ShaderTypeInfo::find(name.text());
		if self.maybe_shader_type.is_none() {
			self.report(
				Check::InvalidShaderType,
				format!("Invalid shader type. Valid types are: {}.", valid_shader_types()),
				name.text_range(),
			);
		}
	}

	/// The shader types whose built-ins are visible: the declared one, or all of them in an include file.
	fn visible_shader_types(&self) -> Vec<&'static ShaderTypeInfo> {
		match self.maybe_shader_type {
			Some(shader_type) => vec![shader_type],
			None => SHADER_TYPES.iter().collect(),
		}
	}

	/// The stages whose built-ins the code being analyzed sees.
	fn compute_visible_stages(&self) -> Vec<&'static StageInfo> {
		let maybe_function_name = self.maybe_function.as_ref().map(|context| context.name);
		self.visible_shader_types()
			.into_iter()
			.flat_map(|shader_type| shader_type.stages.iter())
			.filter(|stage| {
				stage.name == GLOBAL_STAGE
					|| stage.name == CONSTANTS_STAGE
					|| (stage.is_main && maybe_function_name == Some(stage.name))
			})
			.collect()
	}

	/// Updates which stages' built-ins are visible, after entering or leaving a function or setting the shader type.
	fn update_visible_stages(&mut self) {
		self.visible_stages = self.compute_visible_stages();
	}

	fn builtin_variable(&self, name: &str) -> Option<&'static BuiltinVariable> {
		let candidates = builtins::builtin_variables(name);
		if candidates.is_empty() {
			return None;
		}

		self.visible_stages.iter().find_map(|visible_stage| {
			candidates
				.iter()
				.find(|(stage, _)| std::ptr::eq(*stage, *visible_stage))
				.map(|(_, variable)| *variable)
		})
	}

	/// Whether `name` is a compile-time constant built-in such as `PI`, `TAU` or `E` (as opposed to read-only runtime
	/// built-ins like `TIME` or `UV`).
	fn is_compile_time_constant_builtin(&self, name: &str) -> bool {
		let candidates = builtins::builtin_variables(name);
		candidates.iter().any(|(stage, _)| {
			stage.name == CONSTANTS_STAGE && self.visible_stages.iter().any(|s| std::ptr::eq(*s, *stage))
		})
	}

	/// Reports precision modifiers (`lowp`, `mediump`, `highp`) on types Godot forbids them on: `bool`/`bvec*` and
	/// structs.
	fn check_precision(&mut self, node: &SyntaxNode<'t>, ty: &Ty, range: TextRange) {
		if !has_precision(node) {
			return;
		}
		match &ty.base {
			ty::Base::Struct(_) => self.report(
				Check::InvalidDeclaration,
				"The precision modifier cannot be used on structs.",
				range,
			),
			ty::Base::Data(data_type) if data_type.scalar() == Some(DataType::Bool) => self.report(
				Check::InvalidDeclaration,
				"The precision modifier cannot be used on boolean types.",
				range,
			),
			_ => {}
		}
	}

	/// Whether `node` is a constant expression as Godot defines it: literals, constants (`const` variables or `PI`/
	/// `TAU`/`E`), and operators/constructors/calls over constant arguments.
	fn is_constant_expression(&self, node: &SyntaxNode<'t>) -> bool {
		match node.kind() {
			SyntaxKind::ParenExpr | SyntaxKind::FieldExpr => node
				.first_child()
				.is_none_or(|inner| self.is_constant_expression(&inner)),
			SyntaxKind::PrefixExpr | SyntaxKind::PostfixExpr => {
				let is_mutating = node
					.children_with_tokens()
					.filter_map(SyntaxElement::into_token)
					.any(|token| matches!(token.kind(), SyntaxKind::PlusPlus | SyntaxKind::MinusMinus));
				!is_mutating
					&& node
						.first_child()
						.is_none_or(|inner| self.is_constant_expression(&inner))
			}
			SyntaxKind::BinaryExpr => {
				let is_assignment = node
					.children_with_tokens()
					.filter_map(SyntaxElement::into_token)
					.any(|token| {
						matches!(
							token.kind(),
							SyntaxKind::Eq
								| SyntaxKind::PlusEq
								| SyntaxKind::MinusEq
								| SyntaxKind::StarEq
								| SyntaxKind::SlashEq
								| SyntaxKind::PercentEq
								| SyntaxKind::ShlEq
								| SyntaxKind::ShrEq
								| SyntaxKind::AmpEq
								| SyntaxKind::PipeEq
								| SyntaxKind::CaretEq
						)
					});
				!is_assignment && node.children().all(|child| self.is_constant_expression(&child))
			}
			SyntaxKind::TernaryExpr | SyntaxKind::IndexExpr | SyntaxKind::InitList => {
				node.children().all(|child| self.is_constant_expression(&child))
			}
			SyntaxKind::CallExpr => child(node, SyntaxKind::ArgList)
				.is_none_or(|arguments| arguments.children().all(|arg| self.is_constant_expression(&arg))),
			SyntaxKind::NameRef => {
				let Some(token) = node.first_token() else {
					return true;
				};
				let text = token.text();
				if let Some(local) = self.lookup_local(text) {
					return local.access == Access::Constant;
				}
				if let Some(global) = self.globals.get(text) {
					return global.kind == GlobalKind::Constant;
				}
				if self.is_compile_time_constant_builtin(text) {
					return true;
				}
				if self.builtin_variable(text).is_some() {
					return false;
				}
				// Don't report a secondary constantness error for an unknown name (already reported or hidden).
				true
			}
			_ => true,
		}
	}

	/// A stage function such as `texture_sdf`. Helper functions may be called from any stage, so they see them all.
	fn stage_function(&self, name: &str) -> Option<&'static StageFunction> {
		if !builtins::is_stage_function(name) {
			return None;
		}

		let maybe_stage = self.maybe_function.as_ref().and_then(|context| context.maybe_stage);
		if let Some(stage) = maybe_stage {
			return stage.function(name);
		}

		self.visible_shader_types()
			.into_iter()
			.flat_map(|shader_type| shader_type.stages.iter())
			.find_map(|stage| stage.function(name))
	}

	/// Whether `name` is any built-in variable of the shader type, which globals may not reuse.
	fn is_any_builtin_variable(&self, name: &str) -> bool {
		let candidates = builtins::builtin_variables(name);
		!candidates.is_empty()
			&& self.maybe_shader_type.is_some_and(|shader_type| {
				candidates.iter().any(|(stage, _)| {
					shader_type
						.stages
						.iter()
						.any(|shader_stage| std::ptr::eq(*stage, shader_stage))
				})
			})
	}

	fn lookup_local(&self, name: &str) -> Option<&Local> {
		let index = *self.local_by_name.get(name)?;
		self.locals.get(index).map(|entry| &entry.local)
	}

	fn push_scope(&mut self) {
		self.scope_starts.push(self.locals.len());
	}

	fn pop_scope(&mut self) {
		let Some(scope_start) = self.scope_starts.pop() else {
			return;
		};

		for entry in self.locals.drain(scope_start..).rev() {
			match entry.maybe_hidden {
				Some(hidden) => self.local_by_name.insert(entry.name, hidden),
				None => self.local_by_name.remove(entry.name),
			};
		}
	}

	/// Reports a name that is a word of the language, such as a type or a hint.
	fn check_reserved_name(&mut self, name: &SyntaxToken<'t>) {
		if builtins::is_reserved_word(name.text()) {
			self.report(
				Check::InvalidDeclaration,
				format!("'{}' is a reserved word and can't be used as a name.", name.text()),
				name.text_range(),
			);
		}
	}

	/// Declares a local variable or parameter, reporting a clash with the current scope, a global or a built-in.
	fn declare_local(&mut self, name: &SyntaxToken<'t>, local: Local) {
		self.check_reserved_name(name);
		let text = name.text();
		let maybe_scope_start = self.scope_starts.last().copied();
		let is_in_current_scope = maybe_scope_start
			.is_some_and(|scope_start| self.local_by_name.get(text).is_some_and(|index| *index >= scope_start));
		let is_redefinition =
			is_in_current_scope || self.globals.contains_key(text) || self.builtin_variable(text).is_some();
		if is_redefinition {
			self.report(
				Check::Redefinition,
				format!("Redefinition of '{text}'."),
				name.text_range(),
			);
		}

		if maybe_scope_start.is_some() {
			let maybe_hidden = self.local_by_name.insert(text, self.locals.len());
			self.locals.push(LocalEntry {
				name: text,
				local,
				maybe_hidden,
			});
		}
	}

	/// Reports a global name that is already taken by another global, struct, function or built-in. Godot lets
	/// uniforms and varyings share a name with a struct.
	fn check_global_name(&mut self, name: &SyntaxToken<'t>, kind: GlobalKind) -> bool {
		self.check_reserved_name(name);
		let text = name.text();
		let is_taken = self.globals.contains_key(text)
			|| (kind == GlobalKind::Constant && self.structs.contains_key(text))
			|| self.functions.contains_key(text)
			|| self.is_any_builtin_variable(text);
		if is_taken {
			self.report(
				Check::Redefinition,
				format!("Redefinition of '{text}'."),
				name.text_range(),
			);
		}

		!is_taken
	}

	/// Reports a struct name that is already taken by another struct, a function or a constant.
	fn check_struct_name(&mut self, name: &SyntaxToken<'t>) -> bool {
		self.check_reserved_name(name);
		let text = name.text();
		let is_taken = self.structs.contains_key(text)
			|| self.functions.contains_key(text)
			|| self
				.globals
				.get(text)
				.is_some_and(|global| global.kind == GlobalKind::Constant);
		if is_taken {
			self.report(
				Check::Redefinition,
				format!("Redefinition of '{text}'."),
				name.text_range(),
			);
		}

		!is_taken
	}

	/// The type a `TypeRef` names, with any array size written on it.
	fn type_reference(&mut self, type_reference: &SyntaxNode<'t>) -> Ty {
		let Some(name) = first_token(type_reference, SyntaxKind::Ident) else {
			return Ty::UNKNOWN;
		};

		let base = if let Some(data_type) = DataType::from_name(name.text()) {
			Ty::data(data_type)
		} else if self.structs.contains_key(name.text()) {
			Ty {
				base: ty::Base::Struct(name.text().to_owned()),
				maybe_array: None,
			}
		} else {
			if self.reports_unknown_names() {
				self.report(
					Check::UndefinedName,
					format!("Unknown identifier in expression: '{}'.", name.text()),
					name.text_range(),
				);
			}
			return Ty::UNKNOWN;
		};

		match child(type_reference, SyntaxKind::ArraySize) {
			Some(size) => {
				let array_size = self.array_size(&size);
				base.with_array(Some(array_size))
			}
			None => base,
		}
	}

	/// The length written in an `ArraySize`, `[]` giving an unknown length to take from the initializer.
	fn array_size(&mut self, size: &SyntaxNode<'t>) -> ty::ArraySize {
		let Some(expression) = size.children().next() else {
			return ty::ArraySize::Unknown;
		};

		let value = self.expression(&expression);
		let maybe_length = value
			.maybe_literal
			.and_then(Literal::as_integer)
			.or_else(|| self.constant_integer(&expression));
		match maybe_length.map(u32::try_from) {
			Some(Ok(length)) if length > 0 => ty::ArraySize::Known(length),
			Some(_) => {
				self.report_array_size(&expression);
				ty::ArraySize::Unknown
			}
			None => {
				let is_variable = expression.kind() == SyntaxKind::NameRef
					&& matches!(value.access, Access::Variable | Access::Uniform);
				let is_integer = value
					.ty
					.maybe_data()
					.is_none_or(|data_type| matches!(data_type, DataType::Int | DataType::Uint));
				if is_variable || !is_integer || value.ty.maybe_array.is_some() {
					self.report_array_size(&expression);
				}
				ty::ArraySize::Unknown
			}
		}
	}

	/// Reports `[]` where Godot needs to know the size, such as on a parameter.
	fn check_sized(&mut self, declaration: &SyntaxNode<'t>) {
		let maybe_empty_size = declaration
			.descendants()
			.find(|node| node.kind() == SyntaxKind::ArraySize && node.first_child().is_none());
		if let Some(size) = maybe_empty_size {
			self.report(
				Check::InvalidDeclaration,
				"Unknown array size is forbidden in that context.",
				size.text_range(),
			);
		}
	}

	fn report_array_size(&mut self, expression: &SyntaxNode<'t>) {
		self.report(
			Check::InvalidDeclaration,
			"Expected a positive integer constant.",
			expression.text_range(),
		);
	}

	/// The value of a constant named by `expression`, such as `N` in `float a[N]`.
	fn constant_integer(&self, expression: &SyntaxNode<'t>) -> Option<i64> {
		if expression.kind() != SyntaxKind::NameRef {
			return None;
		}

		let name = expression.first_token()?;
		let maybe_literal = match self.lookup_local(name.text()) {
			Some(local) => local.maybe_literal,
			None => self
				.globals
				.get(name.text())
				.filter(|global| global.kind == GlobalKind::Constant)
				.and_then(|global| global.maybe_literal),
		};
		maybe_literal.and_then(Literal::as_integer)
	}
}

fn valid_shader_types() -> String {
	SHADER_TYPES
		.iter()
		.map(|shader_type| format!("'{}'", shader_type.name))
		.collect::<Vec<_>>()
		.join(", ")
}

fn first_token<'t>(node: &SyntaxNode<'t>, kind: SyntaxKind) -> Option<SyntaxToken<'t>> {
	node.children_with_tokens()
		.filter_map(SyntaxElement::into_token)
		.find(|token| token.kind() == kind)
}

fn has_token(node: &SyntaxNode, kind: SyntaxKind) -> bool {
	first_token(node, kind).is_some()
}

fn has_precision(node: &SyntaxNode) -> bool {
	node.children_with_tokens()
		.filter_map(SyntaxElement::into_token)
		.any(|token| {
			matches!(
				token.kind(),
				SyntaxKind::LowpKw | SyntaxKind::MediumpKw | SyntaxKind::HighpKw
			)
		})
}

fn child<'t>(node: &SyntaxNode<'t>, kind: SyntaxKind) -> Option<SyntaxNode<'t>> {
	node.children().find(|candidate| candidate.kind() == kind)
}

fn is_expression(kind: SyntaxKind) -> bool {
	matches!(
		kind,
		SyntaxKind::Literal
			| SyntaxKind::NameRef
			| SyntaxKind::ParenExpr
			| SyntaxKind::PrefixExpr
			| SyntaxKind::PostfixExpr
			| SyntaxKind::BinaryExpr
			| SyntaxKind::TernaryExpr
			| SyntaxKind::CallExpr
			| SyntaxKind::IndexExpr
			| SyntaxKind::FieldExpr
	)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
