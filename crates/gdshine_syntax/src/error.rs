use text_size::TextRange;

/// A problem found while lexing or parsing a shader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
	pub message: String,
	pub range: TextRange,
}

impl SyntaxError {
	pub(crate) fn new(message: impl Into<String>, range: TextRange) -> Self {
		Self {
			message: message.into(),
			range,
		}
	}
}
