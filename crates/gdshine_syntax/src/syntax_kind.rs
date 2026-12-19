macro_rules! syntax_kinds {
	($($(#[$meta:meta])* $kind:ident),* $(,)?) => {
		/// Every kind of token and node in a Godot shader syntax tree.
		#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
		#[repr(u16)]
		pub enum SyntaxKind {
			$($(#[$meta])* $kind),*
		}

		const ALL_SYNTAX_KINDS: &[SyntaxKind] = &[$(SyntaxKind::$kind),*];
	};
}

syntax_kinds! {
	// Trivia
	Whitespace,
	LineComment,
	BlockComment,
	PreprocessorDirective,

	// Literals and names
	Ident,
	IntNumber,
	FloatNumber,
	String,

	// Keywords
	TrueKw,
	FalseKw,
	FlatKw,
	SmoothKw,
	LowpKw,
	MediumpKw,
	HighpKw,
	UniformKw,
	GroupUniformsKw,
	VaryingKw,
	ConstKw,
	StructKw,
	ShaderTypeKw,
	RenderModeKw,
	StencilModeKw,
	InstanceKw,
	GlobalKw,
	IfKw,
	ElseKw,
	ForKw,
	WhileKw,
	DoKw,
	SwitchKw,
	CaseKw,
	DefaultKw,
	BreakKw,
	ContinueKw,
	ReturnKw,
	DiscardKw,
	InKw,
	OutKw,
	InoutKw,

	// Punctuation
	LParen,
	RParen,
	LBracket,
	RBracket,
	LBrace,
	RBrace,
	Semicolon,
	Comma,
	Dot,
	Colon,
	Question,

	// Operators
	Plus,
	Minus,
	Star,
	Slash,
	Percent,
	Amp,
	Pipe,
	Caret,
	Tilde,
	Bang,
	Lt,
	Gt,
	Eq,
	PlusPlus,
	MinusMinus,
	Shl,
	Shr,
	AmpAmp,
	PipePipe,
	EqEq,
	BangEq,
	LtEq,
	GtEq,
	PlusEq,
	MinusEq,
	StarEq,
	SlashEq,
	PercentEq,
	ShlEq,
	ShrEq,
	AmpEq,
	PipeEq,
	CaretEq,

	/// A character the lexer does not recognise.
	ErrorToken,
	/// The end of the input. Never part of a tree.
	Eof,

	// Top-level declarations
	Root,
	ShaderTypeDecl,
	RenderModeDecl,
	StencilModeDecl,
	ModeList,
	UniformDecl,
	GroupUniformsDecl,
	HintList,
	Hint,
	VaryingDecl,
	StructDef,
	StructField,
	FnDef,
	ParamList,
	Param,

	// Shared by declarations
	TypeRef,
	ArraySize,
	Declarator,
	InitList,

	// Statements
	Block,
	VarDecl,
	ExprStmt,
	IfStmt,
	ElseBranch,
	ForStmt,
	WhileStmt,
	DoWhileStmt,
	SwitchStmt,
	CaseClause,
	DefaultClause,
	BreakStmt,
	ContinueStmt,
	ReturnStmt,
	DiscardStmt,
	EmptyStmt,

	// Expressions
	Literal,
	NameRef,
	ParenExpr,
	PrefixExpr,
	PostfixExpr,
	BinaryExpr,
	TernaryExpr,
	CallExpr,
	ArgList,
	IndexExpr,
	FieldExpr,

	/// Tokens the parser could not fit into the grammar.
	Error,
}

impl SyntaxKind {
	#[must_use]
	pub fn is_trivia(self) -> bool {
		matches!(
			self,
			SyntaxKind::Whitespace
				| SyntaxKind::LineComment
				| SyntaxKind::BlockComment
				| SyntaxKind::PreprocessorDirective
		)
	}

	#[must_use]
	pub fn from_keyword(text: &str) -> Option<SyntaxKind> {
		let kind = match text {
			"true" => SyntaxKind::TrueKw,
			"false" => SyntaxKind::FalseKw,
			"flat" => SyntaxKind::FlatKw,
			"smooth" => SyntaxKind::SmoothKw,
			"lowp" => SyntaxKind::LowpKw,
			"mediump" => SyntaxKind::MediumpKw,
			"highp" => SyntaxKind::HighpKw,
			"uniform" => SyntaxKind::UniformKw,
			"group_uniforms" => SyntaxKind::GroupUniformsKw,
			"varying" => SyntaxKind::VaryingKw,
			"const" => SyntaxKind::ConstKw,
			"struct" => SyntaxKind::StructKw,
			"shader_type" => SyntaxKind::ShaderTypeKw,
			"render_mode" => SyntaxKind::RenderModeKw,
			"stencil_mode" => SyntaxKind::StencilModeKw,
			"instance" => SyntaxKind::InstanceKw,
			"global" => SyntaxKind::GlobalKw,
			"if" => SyntaxKind::IfKw,
			"else" => SyntaxKind::ElseKw,
			"for" => SyntaxKind::ForKw,
			"while" => SyntaxKind::WhileKw,
			"do" => SyntaxKind::DoKw,
			"switch" => SyntaxKind::SwitchKw,
			"case" => SyntaxKind::CaseKw,
			"default" => SyntaxKind::DefaultKw,
			"break" => SyntaxKind::BreakKw,
			"continue" => SyntaxKind::ContinueKw,
			"return" => SyntaxKind::ReturnKw,
			"discard" => SyntaxKind::DiscardKw,
			"in" => SyntaxKind::InKw,
			"out" => SyntaxKind::OutKw,
			"inout" => SyntaxKind::InoutKw,
			_ => return None,
		};

		Some(kind)
	}

	/// How the kind reads in an error message, such as "`;`" or "an identifier".
	#[must_use]
	pub fn description(self) -> &'static str {
		match self {
			SyntaxKind::Ident => "an identifier",
			SyntaxKind::IntNumber | SyntaxKind::FloatNumber => "a number",
			SyntaxKind::String => "a string",
			SyntaxKind::LParen => "`(`",
			SyntaxKind::RParen => "`)`",
			SyntaxKind::LBracket => "`[`",
			SyntaxKind::RBracket => "`]`",
			SyntaxKind::LBrace => "`{`",
			SyntaxKind::RBrace => "`}`",
			SyntaxKind::Semicolon => "`;`",
			SyntaxKind::Comma => "`,`",
			SyntaxKind::Colon => "`:`",
			SyntaxKind::Eq => "`=`",
			SyntaxKind::WhileKw => "`while`",
			SyntaxKind::Eof => "the end of the file",
			_ => "a token",
		}
	}
}

/// The rowan language marker for Godot shaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GodotShaderLanguage {}

impl rowan::Language for GodotShaderLanguage {
	type Kind = SyntaxKind;

	fn kind_from_raw(raw: rowan::SyntaxKind) -> SyntaxKind {
		ALL_SYNTAX_KINDS
			.get(usize::from(raw.0))
			.copied()
			.expect("raw syntax kind out of range")
	}

	fn kind_to_raw(kind: SyntaxKind) -> rowan::SyntaxKind {
		rowan::SyntaxKind(kind as u16)
	}
}

impl From<SyntaxKind> for rowan::SyntaxKind {
	fn from(kind: SyntaxKind) -> Self {
		rowan::SyntaxKind(kind as u16)
	}
}
