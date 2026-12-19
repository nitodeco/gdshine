//! Godot's built-in variables, functions, render modes and hints, generated from the Godot source.

mod generated;

pub use generated::{
	BUILTIN_FUNCTIONS, FRAGMENT_ONLY_FUNCTIONS, GODOT_VERSION, HINTS, OUT_ARGUMENTS, RESERVED_WORDS, SHADER_TYPES,
};

use std::sync::LazyLock;

use rustc_hash::FxHashMap as HashMap;

use crate::types::DataType;

/// A shader type such as `spatial`, with what its stages provide.
#[derive(Debug)]
pub struct ShaderTypeInfo {
	pub name: &'static str,
	/// The stages, plus the `global` and `constants` pseudo-stages whose built-ins every function can use.
	pub stages: &'static [StageInfo],
	pub render_modes: &'static [Mode],
	pub stencil_modes: &'static [Mode],
}

/// A stage function such as `fragment`, or one of the `global` and `constants` pseudo-stages.
#[derive(Debug)]
pub struct StageInfo {
	pub name: &'static str,
	/// Whether this is a stage Godot calls, rather than a pseudo-stage.
	pub is_main: bool,
	pub can_discard: bool,
	pub variables: &'static [BuiltinVariable],
	pub functions: &'static [StageFunction],
}

#[derive(Debug)]
pub struct BuiltinVariable {
	pub name: &'static str,
	pub data_type: DataType,
	/// Whether the variable is read-only.
	pub is_constant: bool,
}

/// A function only available in some stages, such as `emit_subparticle`.
#[derive(Debug)]
pub struct StageFunction {
	pub name: &'static str,
	pub return_type: DataType,
	pub arguments: &'static [DataType],
}

/// A render or stencil mode. Modes with options are written `name_option`, such as `blend_mix`.
#[derive(Debug)]
pub struct Mode {
	pub name: &'static str,
	pub options: &'static [&'static str],
}

/// One overload of a built-in function.
#[derive(Debug)]
pub struct BuiltinFunction {
	pub name: &'static str,
	pub return_type: DataType,
	pub arguments: &'static [DataType],
	pub tag: FunctionTag,
	/// Whether the overload needs a high-end renderer.
	pub is_high_end: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionTag {
	Global,
	/// A method on arrays, such as `length()`.
	Array,
}

pub const GLOBAL_STAGE: &str = "global";
pub const CONSTANTS_STAGE: &str = "constants";

impl ShaderTypeInfo {
	#[must_use]
	pub fn find(name: &str) -> Option<&'static ShaderTypeInfo> {
		SHADER_TYPES.iter().find(|shader_type| shader_type.name == name)
	}

	#[must_use]
	pub fn stage(&self, name: &str) -> Option<&'static StageInfo> {
		self.stages.iter().find(|stage| stage.name == name)
	}

	/// The stages Godot calls, such as `vertex` and `fragment`.
	pub fn main_stages(&self) -> impl Iterator<Item = &'static StageInfo> {
		self.stages.iter().filter(|stage| stage.is_main)
	}

	/// Whether `text` is a valid render mode (or stencil mode, with `is_stencil`), such as `blend_mix` or `unshaded`.
	#[must_use]
	pub fn has_mode(&self, text: &str, is_stencil: bool) -> bool {
		let modes = if is_stencil {
			self.stencil_modes
		} else {
			self.render_modes
		};
		modes.iter().any(|mode| {
			if mode.options.is_empty() {
				return mode.name == text;
			}

			text.strip_prefix(mode.name)
				.and_then(|rest| rest.strip_prefix('_'))
				.is_some_and(|option| mode.options.contains(&option))
		})
	}
}

impl StageInfo {
	#[must_use]
	pub fn variable(&self, name: &str) -> Option<&'static BuiltinVariable> {
		self.variables.iter().find(|variable| variable.name == name)
	}

	#[must_use]
	pub fn function(&self, name: &str) -> Option<&'static StageFunction> {
		self.functions.iter().find(|function| function.name == name)
	}
}

/// The global overloads of every built-in function, by name.
static OVERLOADS_BY_NAME: LazyLock<HashMap<&'static str, Vec<&'static BuiltinFunction>>> = LazyLock::new(|| {
	BUILTIN_FUNCTIONS
		.iter()
		.filter(|function| function.tag == FunctionTag::Global)
		.fold(HashMap::default(), |mut overloads_by_name, function| {
			overloads_by_name
				.entry(function.name)
				.or_insert_with(Vec::new)
				.push(function);
			overloads_by_name
		})
});

/// The overloads of a built-in function.
pub fn builtin_function_overloads(name: &str) -> impl Iterator<Item = &'static BuiltinFunction> {
	OVERLOADS_BY_NAME
		.get(name)
		.map_or(&[][..], Vec::as_slice)
		.iter()
		.copied()
}

/// A built-in variable with the stage that provides it.
pub type StageVariable = (&'static StageInfo, &'static BuiltinVariable);

/// The built-in variables of every stage of every shader type, by name.
static VARIABLES_BY_NAME: LazyLock<HashMap<&'static str, Vec<StageVariable>>> = LazyLock::new(|| {
	let stages = SHADER_TYPES.iter().flat_map(|shader_type| shader_type.stages.iter());
	stages.fold(HashMap::default(), |mut variables_by_name, stage| {
		for variable in stage.variables {
			variables_by_name
				.entry(variable.name)
				.or_insert_with(Vec::new)
				.push((stage, variable));
		}
		variables_by_name
	})
});

/// The built-in variables called `name`, in every stage that has one.
#[must_use]
pub fn builtin_variables(name: &str) -> &'static [StageVariable] {
	VARIABLES_BY_NAME.get(name).map_or(&[], Vec::as_slice)
}

/// Whether any stage of any shader type has a function called `name`, such as `texture_sdf`.
#[must_use]
pub fn is_stage_function(name: &str) -> bool {
	SHADER_TYPES
		.iter()
		.flat_map(|shader_type| shader_type.stages.iter())
		.flat_map(|stage| stage.functions.iter())
		.any(|function| function.name == name)
}

#[must_use]
pub fn is_builtin_function(name: &str) -> bool {
	builtin_function_overloads(name).next().is_some()
}

/// The indices of a built-in function's `out` arguments.
#[must_use]
pub fn out_arguments(name: &str) -> &'static [usize] {
	OUT_ARGUMENTS
		.iter()
		.find(|(function, _)| *function == name)
		.map_or(&[], |(_, indices)| indices)
}

#[must_use]
pub fn is_reserved_word(name: &str) -> bool {
	RESERVED_WORDS.contains(&name)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
