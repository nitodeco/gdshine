//! Top-level declarations: render and stencil modes, uniforms and their hints, varyings, structs and functions.

use std::rc::Rc;

use gdshine_syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use super::ty::{Access, ArraySize, Base, Ty};
use super::{
	Analyzer, Check, Function, FunctionContext, Global, GlobalKind, Local, MAX_UNIFORM_BUFFER_SIZE, Parameter,
	Qualifier, child, first_token, has_token,
};
use crate::builtins::{HINTS, Mode};
use crate::types::DataType;

/// The highest index an `instance_index` hint may use.
const MAX_INSTANCE_UNIFORM_INDEX: i64 = 15;
/// The highest stencil reference value.
const MAX_STENCIL_REFERENCE: u64 = 255;

/// Hints that only apply to samplers.
const SAMPLER_HINT_PREFIXES: &[&str] = &[
	"hint_normal",
	"hint_default_",
	"hint_anisotropy",
	"hint_roughness_",
	"hint_screen_texture",
	"hint_depth_texture",
	"hint_blit_source",
	"filter_",
	"repeat_",
];

fn find_mode<'a>(modes: &'a [Mode], text: &str) -> Option<&'a Mode> {
	modes.iter().find(|mode| {
		if mode.options.is_empty() {
			return mode.name == text;
		}

		text.strip_prefix(mode.name)
			.and_then(|rest| rest.strip_prefix('_'))
			.is_some_and(|option| mode.options.contains(&option))
	})
}

/// The bytes a uniform of this type takes in the uniform buffer, as Godot counts them.
fn uniform_size(data_type: DataType) -> u64 {
	match data_type {
		DataType::Void => 0,
		DataType::Mat2 => 32,
		DataType::Mat3 => 48,
		DataType::Mat4 => 64,
		data_type if data_type.is_sampler() => 16,
		data_type => 4 * data_type.component_count() as u64,
	}
}

fn is_integer_varying(data_type: DataType) -> bool {
	matches!(data_type.scalar(), Some(DataType::Int | DataType::Uint))
}

impl<'t> Analyzer<'t> {
	pub(super) fn modes(&mut self, declaration: &SyntaxNode<'t>, is_stencil: bool) {
		let Some(shader_type) = self.maybe_shader_type else {
			return;
		};
		let Some(list) = child(declaration, SyntaxKind::ModeList) else {
			return;
		};

		let (kind_name, modes) = if is_stencil {
			("stencil", shader_type.stencil_modes)
		} else {
			("render", shader_type.render_modes)
		};

		for token in list.children_with_tokens().filter_map(SyntaxElement::into_token) {
			match token.kind() {
				SyntaxKind::Ident => self.mode(&token, kind_name, modes, is_stencil),
				SyntaxKind::IntNumber if is_stencil => {
					let is_too_large = token
						.text()
						.parse::<u64>()
						.is_ok_and(|value| value > MAX_STENCIL_REFERENCE);
					if is_too_large {
						self.report(
							Check::InvalidRenderMode,
							format!(
								"Stencil mode reference value cannot be greater than {MAX_STENCIL_REFERENCE}: '{}'.",
								token.text()
							),
							token.text_range(),
						);
					}
				}
				_ => {}
			}
		}
	}

	fn mode(&mut self, token: &SyntaxToken<'t>, kind_name: &str, modes: &'static [Mode], is_stencil: bool) {
		let text = token.text();
		let Some(mode) = find_mode(modes, text) else {
			self.report(
				Check::InvalidRenderMode,
				format!("Invalid {kind_name} mode: '{text}'."),
				token.text_range(),
			);
			return;
		};

		let maybe_previous = self
			.defined_modes
			.iter()
			.find(|(previous_is_stencil, previous_mode, _)| {
				*previous_is_stencil == is_stencil && *previous_mode == mode.name
			})
			.map(|(_, _, previous_text)| previous_text.clone());
		match maybe_previous {
			Some(previous) if previous == text => self.report(
				Check::InvalidRenderMode,
				format!("Duplicated {kind_name} mode: '{text}'."),
				token.text_range(),
			),
			Some(previous) => self.report(
				Check::InvalidRenderMode,
				format!(
					"Redefinition of {kind_name} mode: '{text}'. The '{}' mode has already been set to '{previous}'.",
					mode.name
				),
				token.text_range(),
			),
			None => self.defined_modes.push((is_stencil, mode.name, text.to_owned())),
		}
	}

	pub(super) fn uniform(&mut self, declaration: &SyntaxNode<'t>) {
		let Some(name) = first_token(declaration, SyntaxKind::Ident) else {
			return;
		};
		let element_ty = child(declaration, SyntaxKind::TypeRef)
			.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));
		let ty = match child(declaration, SyntaxKind::ArraySize) {
			Some(size) => {
				let array_size = self.array_size(&size);
				element_ty.with_array(Some(array_size))
			}
			None => element_ty,
		};

		let is_instance = has_token(declaration, SyntaxKind::InstanceKw);
		if let Some(hints) = child(declaration, SyntaxKind::HintList) {
			self.hints(&hints, &ty);
		}
		self.uniform_default(declaration, &ty);

		if let Base::Data(data_type) = ty.base
			&& !data_type.is_sampler()
			&& !is_instance
		{
			self.count_uniform(data_type, ty.maybe_array, declaration);
		}

		if self.check_global_name(&name, GlobalKind::Uniform) {
			self.globals.insert(
				name.text(),
				Global {
					kind: GlobalKind::Uniform,
					ty,
					maybe_literal: None,
				},
			);
		}
	}

	fn uniform_default(&mut self, declaration: &SyntaxNode<'t>, ty: &Ty) {
		if ty.maybe_array.is_some() && has_token(declaration, SyntaxKind::Eq) {
			self.report(
				Check::InvalidDeclaration,
				"Setting default values to uniform arrays is not supported.",
				declaration.text_range(),
			);
			return;
		}

		let Some(value_node) = declaration
			.children()
			.filter(|candidate| super::is_expression(candidate.kind()))
			.last()
		else {
			return;
		};

		let value = self.expression(&value_node);
		let is_sampler = ty.maybe_data().is_some_and(DataType::is_sampler);
		if !is_sampler && !value.fits(ty) {
			self.report(
				Check::TypeMismatch,
				format!("Can't convert constant to '{ty}'."),
				value_node.text_range(),
			);
		}
	}

	fn count_uniform(&mut self, data_type: DataType, maybe_array: Option<ArraySize>, declaration: &SyntaxNode<'t>) {
		let size = match maybe_array {
			Some(ArraySize::Known(length)) => {
				let length = u64::from(length);
				let size = uniform_size(data_type) * length;
				let alignment = 16 * length;
				size.div_ceil(alignment) * alignment
			}
			Some(ArraySize::Unknown) => return,
			None => uniform_size(data_type),
		};

		self.uniform_buffer_size += size;
		if self.maybe_uniform_buffer_exceeded_range.is_none() && self.uniform_buffer_size > MAX_UNIFORM_BUFFER_SIZE {
			self.maybe_uniform_buffer_exceeded_range = Some(declaration.text_range());
		}
	}

	/// Reports the uniform buffer warning once every uniform is counted.
	pub(super) fn finish_uniform_buffer(&mut self) {
		if let Some(range) = self.maybe_uniform_buffer_exceeded_range {
			self.report(
				Check::DeviceLimitExceeded,
				format!(
					"The total size of the uniform buffer for this shader on this device has been exceeded ({}/{MAX_UNIFORM_BUFFER_SIZE}). The shader may not work correctly.",
					self.uniform_buffer_size
				),
				range,
			);
		}
	}

	fn hints(&mut self, hints: &SyntaxNode<'t>, ty: &Ty) {
		let mut seen_hints: Vec<String> = Vec::new();
		let maybe_data_type = match ty.base {
			Base::Data(data_type) => Some(data_type),
			_ => None,
		};

		for hint in hints
			.children()
			.filter(|candidate| candidate.kind() == SyntaxKind::Hint)
		{
			let Some(name) = first_token(&hint, SyntaxKind::Ident) else {
				continue;
			};
			let text = name.text();
			let range = name.text_range();

			if !HINTS.contains(&text) {
				self.report(Check::InvalidHint, "Expected valid type hint after ':'.", range);
				continue;
			}
			if seen_hints.iter().any(|seen| seen == text) {
				self.report(Check::InvalidHint, format!("Duplicated hint: '{text}'."), range);
				continue;
			}

			if text == "color_conversion_disabled" && !seen_hints.iter().any(|seen| seen == "source_color") {
				self.report(
					Check::InvalidHint,
					"Hint 'color_conversion_disabled' should be preceded by 'source_color'.",
					range,
				);
			}
			if text == "instance_index" {
				self.instance_index(&hint);
			}
			seen_hints.push(text.to_owned());

			let Some(data_type) = maybe_data_type else {
				continue;
			};
			let maybe_message = match text {
				"source_color" if !matches!(data_type, DataType::Vec3 | DataType::Vec4) && !data_type.is_sampler() => {
					Some("Source color hint is for 'vec3', 'vec4' or sampler types only.")
				}
				"hint_range" if !matches!(data_type, DataType::Float | DataType::Int) => {
					Some("Range hint is for 'float' and 'int' only.")
				}
				"hint_enum" if data_type != DataType::Int => Some("Enum hint is for 'int' only."),
				_ if !data_type.is_sampler() && SAMPLER_HINT_PREFIXES.iter().any(|prefix| text.starts_with(prefix)) => {
					Some("This hint is only for sampler types.")
				}
				_ => None,
			};
			if let Some(message) = maybe_message {
				self.report(Check::InvalidHint, message, range);
			}
		}
	}

	fn instance_index(&mut self, hint: &SyntaxNode<'t>) {
		let Some(argument) = child(hint, SyntaxKind::ArgList).and_then(|arguments| arguments.children().next()) else {
			return;
		};

		let value = self.expression(&argument);
		let maybe_index = value.maybe_literal.and_then(super::ty::Literal::as_integer);
		if maybe_index.is_some_and(|index| !(0..=MAX_INSTANCE_UNIFORM_INDEX).contains(&index)) {
			self.report(
				Check::InvalidHint,
				format!("Allowed instance uniform indices must be within [0..{MAX_INSTANCE_UNIFORM_INDEX}] range."),
				argument.text_range(),
			);
		}
	}

	pub(super) fn varying(&mut self, declaration: &SyntaxNode<'t>) {
		let Some(name) = first_token(declaration, SyntaxKind::Ident) else {
			return;
		};
		let element_ty = child(declaration, SyntaxKind::TypeRef)
			.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));
		let ty = match child(declaration, SyntaxKind::ArraySize) {
			Some(size) => {
				let array_size = self.array_size(&size);
				element_ty.with_array(Some(array_size))
			}
			None => element_ty,
		};

		let is_flat = has_token(declaration, SyntaxKind::FlatKw);
		if let Base::Data(data_type) = ty.base
			&& is_integer_varying(data_type)
			&& !is_flat
		{
			self.report(
				Check::InvalidDeclaration,
				"Varying with integer data type must be declared with `flat` interpolation qualifier.",
				name.text_range(),
			);
		}

		if self.check_global_name(&name, GlobalKind::Varying) {
			self.globals.insert(
				name.text(),
				Global {
					kind: GlobalKind::Varying,
					ty,
					maybe_literal: None,
				},
			);
		}
	}

	pub(super) fn struct_definition(&mut self, definition: &SyntaxNode<'t>) {
		let Some(name) = first_token(definition, SyntaxKind::Ident) else {
			return;
		};

		let mut fields = Vec::new();
		for field in definition
			.children()
			.filter(|candidate| candidate.kind() == SyntaxKind::StructField)
		{
			let element_ty = child(&field, SyntaxKind::TypeRef)
				.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));
			for declarator in field
				.children()
				.filter(|candidate| candidate.kind() == SyntaxKind::Declarator)
			{
				let Some(field_name) = first_token(&declarator, SyntaxKind::Ident) else {
					continue;
				};
				let ty = match child(&declarator, SyntaxKind::ArraySize) {
					Some(size) => {
						let array_size = self.array_size(&size);
						element_ty.clone().with_array(Some(array_size))
					}
					None => element_ty.clone(),
				};
				fields.push((field_name.text(), ty));
			}
		}

		if self.check_struct_name(&name) {
			self.structs.insert(name.text(), Rc::new(fields));
		}
	}

	pub(super) fn function(&mut self, definition: &SyntaxNode<'t>) {
		let Some(name) = first_token(definition, SyntaxKind::Ident) else {
			return;
		};
		let return_ty = child(definition, SyntaxKind::TypeRef)
			.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));

		let parameter_nodes: Vec<SyntaxNode<'t>> = child(definition, SyntaxKind::ParamList).map_or_default(|list| {
			list.children()
				.filter(|candidate| candidate.kind() == SyntaxKind::Param)
				.collect()
		});
		let parameters: Vec<(Parameter, Option<SyntaxToken<'t>>, bool)> = parameter_nodes
			.iter()
			.map(|parameter| self.parameter(parameter))
			.collect();
		let function = Function {
			return_ty,
			parameters: parameters.iter().map(|(parameter, _, _)| parameter.clone()).collect(),
		};

		self.check_function_name(&name, &function);
		let maybe_stage = self.stage_of(&name, &function);

		self.maybe_function = Some(FunctionContext {
			name: name.text(),
			function: function.clone(),
			maybe_stage,
		});
		self.update_visible_stages();
		self.push_scope();
		for (parameter, maybe_name, is_const) in parameters {
			let Some(parameter_name) = maybe_name else {
				continue;
			};
			let access = if is_const { Access::Constant } else { Access::Variable };
			self.declare_local(
				&parameter_name,
				Local {
					ty: parameter.ty,
					access,
					maybe_literal: None,
				},
			);
		}

		if let Some(body) = child(definition, SyntaxKind::Block) {
			self.block_statements(&body);
			let is_void = function.return_ty.is(DataType::Void);
			let has_return = body.descendants().any(|node| node.kind() == SyntaxKind::ReturnStmt);
			if !is_void && !function.return_ty.is_unknown() && !has_return {
				let closing_brace = body
					.last_token()
					.filter(|token| token.kind() == SyntaxKind::RBrace)
					.map_or(name.text_range(), SyntaxToken::text_range);
				self.report(
					Check::MissingReturn,
					"Expected at least one 'return' statement in a non-void function.",
					closing_brace,
				);
			}
		}

		self.pop_scope();
		self.maybe_function = None;
		self.update_visible_stages();
		Rc::make_mut(self.functions.entry(name.text()).or_default()).push(function);
	}

	fn parameter(&mut self, parameter: &SyntaxNode<'t>) -> (Parameter, Option<SyntaxToken<'t>>, bool) {
		let element_ty = child(parameter, SyntaxKind::TypeRef)
			.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));
		let ty = match child(parameter, SyntaxKind::ArraySize) {
			Some(size) => {
				let array_size = self.array_size(&size);
				element_ty.with_array(Some(array_size))
			}
			None => element_ty,
		};
		let qualifier = if has_token(parameter, SyntaxKind::OutKw) {
			Qualifier::Out
		} else if has_token(parameter, SyntaxKind::InoutKw) {
			Qualifier::Inout
		} else {
			Qualifier::In
		};

		(
			Parameter { ty, qualifier },
			first_token(parameter, SyntaxKind::Ident),
			has_token(parameter, SyntaxKind::ConstKw),
		)
	}

	/// Reports a function whose name is taken by a global, or which repeats an overload's parameter types.
	fn check_function_name(&mut self, name: &SyntaxToken<'t>, function: &Function) {
		let text = name.text();
		let is_same_overload = self.functions.get(text).is_some_and(|overloads| {
			overloads.iter().any(|overload| {
				overload.parameters.len() == function.parameters.len()
					&& overload
						.parameters
						.iter()
						.zip(&function.parameters)
						.all(|(first, second)| first.ty == second.ty)
			})
		});
		let is_taken = self.globals.contains_key(text) || self.structs.contains_key(text) || is_same_overload;
		if is_taken {
			self.report(
				Check::Redefinition,
				format!("Redefinition of '{text}'."),
				name.text_range(),
			);
		}
	}

	/// The stage a function implements, reporting a stage function with arguments or a return type.
	fn stage_of(&mut self, name: &SyntaxToken<'t>, function: &Function) -> Option<&'static crate::builtins::StageInfo> {
		let stage = self
			.maybe_shader_type?
			.main_stages()
			.find(|stage| stage.name == name.text())?;

		if !function.return_ty.is(DataType::Void) && !function.return_ty.is_unknown() {
			self.report(
				Check::InvalidDeclaration,
				format!("Function '{}' must be of 'void' return type.", stage.name),
				name.text_range(),
			);
		}
		if !function.parameters.is_empty() {
			self.report(
				Check::InvalidDeclaration,
				format!("Function '{}' expects no arguments.", stage.name),
				name.text_range(),
			);
		}

		Some(stage)
	}
}
