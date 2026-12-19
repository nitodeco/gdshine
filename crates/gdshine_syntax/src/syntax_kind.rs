macro_rules! syntax_kinds {
	($($(#[$meta:meta])* $kind:ident),* $(,)?) => {
		/// Every kind of token and node in a Godot shader syntax tree.
		#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
		#[repr(u16)]
		pub enum SyntaxKind {
			$($(#[$meta])* $kind),*
		}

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
	/// Whether this is a kind of token rather than of node.
	#[must_use]
	pub fn is_token(self) -> bool {
		(self as u16) < (SyntaxKind::Root as u16)
	}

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
		let kind = match text.len() {
			2 => match text {
				"if" => SyntaxKind::IfKw,
				"do" => SyntaxKind::DoKw,
				"in" => SyntaxKind::InKw,
				_ => return None,
			},
			3 => match text {
				"for" => SyntaxKind::ForKw,
				"out" => SyntaxKind::OutKw,
				_ => return None,
			},
			4 => match text {
				"true" => SyntaxKind::TrueKw,
				"flat" => SyntaxKind::FlatKw,
				"lowp" => SyntaxKind::LowpKw,
				"else" => SyntaxKind::ElseKw,
				"case" => SyntaxKind::CaseKw,
				_ => return None,
			},
			5 => match text {
				"false" => SyntaxKind::FalseKw,
				"highp" => SyntaxKind::HighpKw,
				"const" => SyntaxKind::ConstKw,
				"while" => SyntaxKind::WhileKw,
				"break" => SyntaxKind::BreakKw,
				"inout" => SyntaxKind::InoutKw,
				_ => return None,
			},
			6 => match text {
				"smooth" => SyntaxKind::SmoothKw,
				"struct" => SyntaxKind::StructKw,
				"global" => SyntaxKind::GlobalKw,
				"switch" => SyntaxKind::SwitchKw,
				"return" => SyntaxKind::ReturnKw,
				_ => return None,
			},
			7 => match text {
				"mediump" => SyntaxKind::MediumpKw,
				"uniform" => SyntaxKind::UniformKw,
				"varying" => SyntaxKind::VaryingKw,
				"default" => SyntaxKind::DefaultKw,
				"discard" => SyntaxKind::DiscardKw,
				_ => return None,
			},
			8 => match text {
				"instance" => SyntaxKind::InstanceKw,
				"continue" => SyntaxKind::ContinueKw,
				_ => return None,
			},
			11 => match text {
				"shader_type" => SyntaxKind::ShaderTypeKw,
				"render_mode" => SyntaxKind::RenderModeKw,
				_ => return None,
			},
			12 if text == "stencil_mode" => SyntaxKind::StencilModeKw,
			14 if text == "group_uniforms" => SyntaxKind::GroupUniformsKw,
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
