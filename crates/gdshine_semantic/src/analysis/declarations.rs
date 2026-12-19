//! Top-level declarations: render and stencil modes, uniforms and their hints, varyings, structs and functions.

use std::rc::Rc;

use gdshine_syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use super::ty::{Access, ArraySize, Base, Ty};
use super::{
	Analyzer, Check, Function, FunctionContext, Global, GlobalKind, Local, MAX_UNIFORM_BUFFER_SIZE, Parameter,
	Qualifier, SamplerSettings, VaryingStage, child, first_token, has_token,
};
use crate::builtins::{HINTS, Mode, is_builtin_function};
use crate::types::DataType;

/// The highest index an `instance_index` hint may use.
const MAX_INSTANCE_UNIFORM_INDEX: i64 = 15;
/// Maximum number of `instance` uniforms allowed per shader without explicit indices.
const MAX_INSTANCE_UNIFORM_COUNT: usize = 16;
/// Maximum varying slots allowed per shader, matching Godot's default.
const MAX_VARYINGS: u32 = 31;
/// The highest stencil reference value.
const MAX_STENCIL_REFERENCE: u64 = 255;

/// Hints Godot allows on uniform arrays.
const UNIFORM_ARRAY_HINTS: &[&str] = &[
	"source_color",
	"color_conversion_disabled",
	"repeat_disable",
	"repeat_enable",
	"filter_linear",
	"filter_linear_mipmap",
	"filter_linear_mipmap_anisotropic",
	"filter_nearest",
	"filter_nearest_mipmap",
	"filter_nearest_mipmap_anisotropic",
	"no_storage",
	"no_editor",
];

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

/// How many varying slots a varying of this type consumes, matching Godot's `ShaderNode::Varying::get_size()`.
fn varying_slot_size(ty: &Ty) -> u32 {
	let base_slots: u32 = match ty.maybe_data() {
		Some(DataType::Mat2) => 2,
		Some(DataType::Mat3) => 3,
		Some(DataType::Mat4) => 4,
		Some(_) => 1,
		None => 0,
	};
	match ty.maybe_array {
		Some(ArraySize::Known(length)) => base_slots.saturating_mul(length),
		Some(ArraySize::Unknown) | None => base_slots,
	}
}

/// Maps a uniform hint name to the static string Godot keeps for sampler comparison (`_sanitize_hint`).
fn sanitized_sampler_hint(hint: &str) -> Option<&'static str> {
	match hint {
		"hint_screen_texture" => Some("hint_screen_texture"),
		"hint_normal_roughness_texture" => Some("hint_normal_roughness_texture"),
		"hint_depth_texture" => Some("hint_depth_texture"),
		_ => None,
	}
}

fn static_filter_hint(hint: &str) -> Option<&'static str> {
	match hint {
		"filter_nearest" => Some("filter_nearest"),
		"filter_linear" => Some("filter_linear"),
		"filter_nearest_mipmap" => Some("filter_nearest_mipmap"),
		"filter_linear_mipmap" => Some("filter_linear_mipmap"),
		"filter_nearest_mipmap_anisotropic" => Some("filter_nearest_mipmap_anisotropic"),
		"filter_linear_mipmap_anisotropic" => Some("filter_linear_mipmap_anisotropic"),
		_ => None,
	}
}

fn static_repeat_hint(hint: &str) -> Option<&'static str> {
	match hint {
		"repeat_disable" => Some("repeat_disable"),
		"repeat_enable" => Some("repeat_enable"),
		_ => None,
	}
}

/// What a hint sets on a uniform. Each can be set once.
enum HintSlot {
	Hint,
	Filter,
	Repeat,
}

/// The slot a hint takes, if it takes one. On a sampler, `source_color` goes with any other hint.
fn hint_slot(hint: &str, is_sampler: bool) -> Option<HintSlot> {
	match hint {
		"source_color" if is_sampler => None,
		"no_storage" | "no_editor" | "instance_index" => None,
		_ if hint.starts_with("filter_") => Some(HintSlot::Filter),
		_ if hint.starts_with("repeat_") => Some(HintSlot::Repeat),
		_ => Some(HintSlot::Hint),
	}
}

/// Whether a hint for one of the textures the renderer provides can be used in a shader type.
fn hint_supports_shader_type(hint: &str, shader_type: &str) -> bool {
	match hint {
		"hint_screen_texture" => matches!(shader_type, "spatial" | "canvas_item"),
		"hint_depth_texture" | "hint_normal_roughness_texture" => shader_type == "spatial",
		_ if hint.starts_with("hint_blit_source") => shader_type == "texture_blit",
		_ => true,
	}
}

const MIN_RANGE_ARGUMENT_COUNT: usize = 2;
const MAX_RANGE_ARGUMENT_COUNT: usize = 3;

/// Godot's message for a hint with the wrong number or kind of arguments.
fn hint_argument_message(hint: &SyntaxNode, name: &str) -> Option<&'static str> {
	let maybe_arguments = child(hint, SyntaxKind::ArgList);
	let argument_count = maybe_arguments.map_or(0, |arguments| arguments.children().count());
	match (name, argument_count) {
		("hint_range", 0..MIN_RANGE_ARGUMENT_COUNT) => return Some("Expected a ','."),
		("hint_range", count) if count > MAX_RANGE_ARGUMENT_COUNT => return Some("Expected a ')'."),
		("hint_enum", 0) => return Some("Expected a string constant."),
		_ => {}
	}
	let arguments = maybe_arguments?;
	match name {
		"hint_enum" => {
			let all_strings = arguments.children().all(|argument| {
				argument.kind() == SyntaxKind::Literal
					&& argument
						.first_token()
						.is_some_and(|token| token.kind() == SyntaxKind::String)
			});
			(!all_strings).then_some("Expected a string constant.")
		}
		"hint_range" => {
			let has_string = arguments.children().any(|argument| {
				argument.kind() == SyntaxKind::Literal
					&& argument
						.first_token()
						.is_some_and(|token| token.kind() == SyntaxKind::String)
			});
			has_string.then_some("Expected a valid numeric expression.")
		}
		_ => None,
	}
}

/// Whether a declaration has an array size with nothing in it, as in `float values[]`.
fn has_empty_array_size(declaration: &SyntaxNode) -> bool {
	declaration
		.descendants()
		.any(|node| node.kind() == SyntaxKind::ArraySize && node.first_child().is_none())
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

		let mut maybe_reference: Option<&str> = None;
		for token in list.children_with_tokens().filter_map(SyntaxElement::into_token) {
			match token.kind() {
				SyntaxKind::Ident => self.mode(&token, kind_name, modes, is_stencil),
				SyntaxKind::IntNumber if is_stencil => {
					if let Some(previous) = maybe_reference.replace(token.text()) {
						self.report(
							Check::InvalidRenderMode,
							format!("Duplicated stencil mode reference value: '{previous}'."),
							token.text_range(),
						);
					}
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

	pub(super) fn group_uniforms(&mut self, declaration: &SyntaxNode<'t>) {
		if first_token(declaration, SyntaxKind::Ident).is_some() {
			self.has_open_uniform_group = true;
		} else if !self.has_open_uniform_group {
			self.report(
				Check::InvalidDeclaration,
				"Group needs to be opened before.",
				declaration.text_range(),
			);
		} else {
			self.has_open_uniform_group = false;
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
		self.check_precision(declaration, &ty, name.text_range());
		self.check_uniform_type(declaration, &name, &ty);
		let (has_custom_instance_index, sampler_settings) = match child(declaration, SyntaxKind::HintList) {
			Some(hints) => self.hints(&hints, &ty),
			None => (false, SamplerSettings::default()),
		};
		if is_instance && !has_custom_instance_index {
			self.instance_uniform_count += 1;
			if self.instance_uniform_count > MAX_INSTANCE_UNIFORM_COUNT {
				self.report(
					Check::InvalidDeclaration,
					format!(
						"Too many 'instance' uniforms in shader, maximum supported is {MAX_INSTANCE_UNIFORM_COUNT}."
					),
					name.text_range(),
				);
			}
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
					sampler_settings,
				},
			);
		}
	}

	/// Reports a uniform whose type or scope Godot doesn't support.
	fn check_uniform_type(&mut self, declaration: &SyntaxNode<'t>, name: &SyntaxToken<'t>, ty: &Ty) {
		let range = name.text_range();
		let is_instance = has_token(declaration, SyntaxKind::InstanceKw);
		let is_global = has_token(declaration, SyntaxKind::GlobalKw);
		if is_instance
			&& let Some(shader_type) = self.maybe_shader_type
			&& !matches!(shader_type.name, "spatial" | "canvas_item")
		{
			self.report(
				Check::InvalidDeclaration,
				format!(
					"Uniform instances are not yet implemented for '{}' shaders.",
					shader_type.name
				),
				range,
			);
		}

		let maybe_message = match (&ty.base, ty.maybe_array) {
			(Base::Struct(_), _) => Some("The 'struct' data type is not supported for uniforms."),
			(Base::Data(DataType::Void), _) => Some("The 'void' data type is not allowed here."),
			(Base::Data(data_type), _) if is_instance && data_type.is_sampler() => {
				Some("The 'instance' qualifier is not supported for sampler types.")
			}
			(Base::Data(data_type), _) if is_instance && data_type.is_matrix() => {
				Some("The 'instance' qualifier is not supported for matrix types.")
			}
			(_, Some(_)) if is_global => Some("The 'global' qualifier is not supported for uniform arrays."),
			(_, Some(_)) if is_instance => Some("The 'instance' qualifier is not supported for uniform arrays."),
			(_, Some(ArraySize::Unknown)) if has_empty_array_size(declaration) => {
				Some("Unknown array size is forbidden in that context.")
			}
			_ => None,
		};
		if let Some(message) = maybe_message {
			self.report(Check::InvalidDeclaration, message, range);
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
		if is_sampler || !value.fits(ty) {
			self.report(
				Check::TypeMismatch,
				format!("Can't convert constant to '{ty}'."),
				value_node.text_range(),
			);
		} else if !self.is_constant_expression(&value_node) {
			self.report(
				Check::InvalidDeclaration,
				"Expected constant expression after '='.",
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

	fn hints(&mut self, hints: &SyntaxNode<'t>, ty: &Ty) -> (bool, SamplerSettings) {
		let mut seen_hints: Vec<String> = Vec::new();
		let mut has_instance_index = false;
		// A uniform has one hint, one filter mode and one repeat mode.
		let mut maybe_hint: Option<&str> = None;
		let mut maybe_filter: Option<&str> = None;
		let mut maybe_repeat: Option<&str> = None;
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
			if ty.maybe_array.is_some() && !UNIFORM_ARRAY_HINTS.contains(&text) {
				self.report(
					Check::InvalidHint,
					"This hint is not supported for uniform arrays.",
					range,
				);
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
				has_instance_index = true;
				self.instance_index(&hint);
			}
			if let Some(message) = hint_argument_message(&hint, text) {
				self.report(Check::InvalidHint, message, range);
			}
			seen_hints.push(text.to_owned());

			let is_sampler = maybe_data_type.is_some_and(DataType::is_sampler);
			let maybe_slot = match hint_slot(text, is_sampler) {
				Some(HintSlot::Hint) => {
					// `color_conversion_disabled` takes over from the `source_color` it follows.
					if text == "color_conversion_disabled" && maybe_hint == Some("source_color") {
						maybe_hint = None;
					}
					Some(("hint", &mut maybe_hint))
				}
				Some(HintSlot::Filter) => Some(("filter mode", &mut maybe_filter)),
				Some(HintSlot::Repeat) => Some(("repeat mode", &mut maybe_repeat)),
				None => None,
			};
			if let Some((slot_name, slot)) = maybe_slot {
				if let Some(previous) = *slot {
					self.report(
						Check::InvalidHint,
						format!(
							"Redefinition of {slot_name}: '{text}'. The {slot_name} has already been set to '{previous}'."
						),
						range,
					);
					continue;
				}
				*slot = Some(text);
			}
			if let Some(shader_type) = self.maybe_shader_type
				&& !hint_supports_shader_type(text, shader_type.name)
			{
				let hint_name = if text.starts_with("hint_blit_source") {
					"hint_blit_source"
				} else {
					text
				};
				self.report(
					Check::InvalidHint,
					format!("'{hint_name}' is not supported in '{}' shaders.", shader_type.name),
					range,
				);
			}

			if let Some(data_type) = maybe_data_type {
				self.check_hint_data_type(text, data_type, range);
			}
		}
		let sampler_settings = SamplerSettings {
			filter: maybe_filter.and_then(static_filter_hint),
			repeat: maybe_repeat.and_then(static_repeat_hint),
			hint: maybe_hint.and_then(sanitized_sampler_hint),
		};
		(has_instance_index, sampler_settings)
	}

	fn check_hint_data_type(&mut self, text: &str, data_type: DataType, range: gdshine_syntax::TextRange) {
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

	fn instance_index(&mut self, hint: &SyntaxNode<'t>) {
		let Some(argument) = child(hint, SyntaxKind::ArgList).and_then(|arguments| arguments.children().next()) else {
			return;
		};

		let value = self.expression(&argument);
		let maybe_index = value
			.maybe_literal
			.and_then(super::ty::Literal::as_integer)
			.or_else(|| self.constant_integer(&argument));
		match maybe_index {
			Some(index) if !(0..=MAX_INSTANCE_UNIFORM_INDEX).contains(&index) => {
				self.report(
					Check::InvalidHint,
					format!("Allowed instance uniform indices must be within [0..{MAX_INSTANCE_UNIFORM_INDEX}] range."),
					argument.text_range(),
				);
			}
			None if !value.ty.is_unknown() => {
				self.report(
					Check::InvalidHint,
					"Expected an integer constant.",
					argument.text_range(),
				);
			}
			Some(_) | None => {}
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
		let has_interpolation = is_flat || has_token(declaration, SyntaxKind::SmoothKw);
		self.check_precision(declaration, &ty, name.text_range());
		if let Some(shader_type) = self.maybe_shader_type
			&& matches!(shader_type.name, "particles" | "sky" | "fog")
		{
			self.report(
				Check::InvalidDeclaration,
				format!("Varyings cannot be used in '{}' shaders.", shader_type.name),
				declaration.text_range(),
			);
		}
		let maybe_message = match &ty.base {
			Base::Struct(_) => Some("The 'struct' data type is not allowed here."),
			Base::Data(DataType::Void) => Some("The 'void' data type is not allowed here."),
			Base::Data(data_type) if data_type.is_sampler() => Some("Invalid data type for varying."),
			Base::Data(data_type) if has_interpolation && data_type.scalar() == Some(DataType::Bool) => {
				Some("Interpolation modifiers cannot be used with boolean types.")
			}
			_ => None,
		};
		if let Some(message) = maybe_message {
			self.report(Check::InvalidDeclaration, message, name.text_range());
		}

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

		let slots = varying_slot_size(&ty);
		if self.varying_slot_count + slots > MAX_VARYINGS {
			self.report(
				Check::InvalidDeclaration,
				format!(
					"Too many varyings used in shader ({} used, maximum supported is {MAX_VARYINGS}).",
					self.varying_slot_count + slots
				),
				name.text_range(),
			);
		}
		self.varying_slot_count += slots;

		if self.check_global_name(&name, GlobalKind::Varying) {
			self.varying_stages.insert(name.text(), VaryingStage::Unknown);
			self.globals.insert(
				name.text(),
				Global {
					kind: GlobalKind::Varying,
					ty,
					maybe_literal: None,
					sampler_settings: SamplerSettings::default(),
				},
			);
		}
	}

	pub(super) fn struct_definition(&mut self, definition: &SyntaxNode<'t>) {
		let Some(name) = first_token(definition, SyntaxKind::Ident) else {
			return;
		};

		let mut fields: Vec<(&'t str, Ty)> = Vec::new();
		for field in definition
			.children()
			.filter(|candidate| candidate.kind() == SyntaxKind::StructField)
		{
			self.check_sized(&field);
			let element_ty = child(&field, SyntaxKind::TypeRef)
				.map_or(Ty::UNKNOWN, |type_reference| self.type_reference(&type_reference));
			self.check_precision(&field, &element_ty, field.text_range());
			if let Some(data_type) = element_ty
				.maybe_data()
				.filter(|data_type| data_type.is_sampler() || *data_type == DataType::Void)
			{
				self.report(
					Check::InvalidDeclaration,
					format!("A '{}' data type is not allowed here.", data_type.name()),
					field.text_range(),
				);
			}
			for declarator in field
				.children()
				.filter(|candidate| candidate.kind() == SyntaxKind::Declarator)
			{
				let Some(field_name) = first_token(&declarator, SyntaxKind::Ident) else {
					continue;
				};
				if has_token(&declarator, SyntaxKind::Eq) {
					self.report(
						Check::InvalidDeclaration,
						"Struct members cannot have a default value.",
						declarator.text_range(),
					);
				}
				if fields.iter().any(|(existing, _)| *existing == field_name.text()) {
					self.report(
						Check::Redefinition,
						format!("Redefinition of '{}'.", field_name.text()),
						field_name.text_range(),
					);
				}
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

		if fields.is_empty() {
			self.report(
				Check::InvalidDeclaration,
				"Empty structs are not allowed.",
				name.text_range(),
			);
		}
		if self.check_struct_name(&name) {
			self.structs.insert(name.text(), Rc::new(fields));
		}
	}

	pub(super) fn function(&mut self, definition: &SyntaxNode<'t>) {
		let Some(name) = first_token(definition, SyntaxKind::Ident) else {
			return;
		};
		let return_ty = child(definition, SyntaxKind::TypeRef).map_or(Ty::UNKNOWN, |type_reference| {
			self.check_sized(&type_reference);
			self.type_reference(&type_reference)
		});
		self.check_precision(definition, &return_ty, name.text_range());
		if return_ty.maybe_data().is_some_and(DataType::is_sampler) {
			self.report(
				Check::InvalidDeclaration,
				"Invalid function type (samplers are not allowed).",
				name.text_range(),
			);
		}

		let parameter_nodes: Vec<SyntaxNode<'t>> = child(definition, SyntaxKind::ParamList).map_or_default(|list| {
			list.children()
				.filter(|candidate| candidate.kind() == SyntaxKind::Param)
				.collect()
		});
		let parameters: Vec<(Parameter, Option<SyntaxToken<'t>>, bool)> = parameter_nodes
			.iter()
			.map(|parameter| self.parameter(parameter))
			.collect();
		let mut function = Function {
			return_ty,
			parameters: parameters.iter().map(|(parameter, _, _)| parameter.clone()).collect(),
			restricted_uses: Vec::new(),
		};

		self.check_function_name(&name, &function);
		let maybe_stage = self.stage_of(&name, &function);

		self.maybe_function = Some(FunctionContext {
			name: name.text(),
			function: function.clone(),
			maybe_stage,
			restricted_uses: Vec::new(),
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
		if let Some(context) = self.maybe_function.take() {
			function.restricted_uses = context.restricted_uses;
		}
		self.update_visible_stages();
		Rc::make_mut(self.functions.entry(name.text()).or_default()).push(function);
	}

	fn parameter(&mut self, parameter: &SyntaxNode<'t>) -> (Parameter, Option<SyntaxToken<'t>>, bool) {
		self.check_sized(parameter);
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

		let maybe_name = first_token(parameter, SyntaxKind::Ident);
		self.check_precision(parameter, &ty, parameter.text_range());
		if ty.is(DataType::Void) {
			self.report(
				Check::InvalidDeclaration,
				"Void type not allowed as argument.",
				parameter.text_range(),
			);
		}
		if maybe_name.is_none() {
			self.report(
				Check::InvalidDeclaration,
				"Expected an identifier for argument name.",
				parameter.text_range(),
			);
		}
		let is_opaque_output = qualifier != Qualifier::In && ty.maybe_data().is_some_and(DataType::is_sampler);
		if is_opaque_output {
			self.report(
				Check::InvalidDeclaration,
				"Opaque types cannot be output parameters.",
				parameter.text_range(),
			);
		}

		(
			Parameter { ty, qualifier },
			maybe_name,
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
		let is_taken = self.globals.contains_key(text)
			|| self.structs.contains_key(text)
			|| is_same_overload
			|| is_builtin_function(text)
			|| self.is_any_builtin_variable(text);
		self.check_reserved_name(name);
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
