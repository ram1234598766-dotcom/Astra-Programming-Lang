//! Typed syntax views produced from the lossless token stream.
//!
//! The AST intentionally stores source spans while `ParseResult::tokens` retains
//! every original token, including whitespace and comments, for formatting.

use astra_diagnostics::Span;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Module {
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Function(Function),
    Constant(Constant),
    Type(TypeDecl),
    Enum(EnumDecl),
    Trait(TraitDecl),
    Impl(ImplDecl),
    Use(UseDecl),
    Extern(ExternDecl),
    Test(TestDecl),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub is_public: bool,
    pub name: String,
    pub generics: Vec<GenericParameter>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<TypeSyntax>,
    pub uses: Vec<String>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericParameter {
    pub name: String,
    pub bounds: Vec<TraitBound>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraitBound {
    pub name: String,
    pub arguments: Vec<TypeSyntax>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub inout: bool,
    pub ty: TypeSyntax,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constant {
    pub name: String,
    pub annotation: Option<TypeSyntax>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: TypeSyntax,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeDecl {
    pub is_public: bool,
    pub name: String,
    pub generics: Vec<GenericParameter>,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDecl {
    pub is_public: bool,
    pub name: String,
    pub generics: Vec<GenericParameter>,
    pub variants: Vec<EnumVariant>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumVariant {
    pub name: String,
    pub payload: Vec<EnumPayload>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnumPayload {
    Named(FieldDecl),
    Positional(TypeSyntax),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraitDecl {
    pub is_public: bool,
    pub name: String,
    pub generics: Vec<GenericParameter>,
    pub functions: Vec<FunctionSignature>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSignature {
    pub name: String,
    pub generics: Vec<GenericParameter>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<TypeSyntax>,
    pub uses: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImplDecl {
    pub is_public: bool,
    pub generics: Vec<GenericParameter>,
    pub trait_name: Option<String>,
    pub trait_arguments: Vec<TypeSyntax>,
    pub target: TypeSyntax,
    pub methods: Vec<Function>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseDecl {
    pub is_public: bool,
    pub module_path: Vec<String>,
    pub python_library: Option<String>,
    pub alias: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternDecl {
    pub is_public: bool,
    pub library: String,
    pub link: Option<String>,
    pub functions: Vec<ExternFunction>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternFunction {
    pub name: String,
    pub parameters: Vec<ExternParameter>,
    pub return_type: Option<TypeSyntax>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternParameter {
    pub name: String,
    pub ty: TypeSyntax,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestDecl {
    pub label: String,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Statement {
    Let {
        mutable: bool,
        name: String,
        annotation: Option<TypeSyntax>,
        value: Expr,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Fail {
        value: Expr,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    Assert {
        condition: Expr,
        span: Span,
    },
    Defer {
        value: Expr,
        span: Span,
    },
    Assignment {
        target: Expr,
        operator: crate::lexer::Punct,
        value: Expr,
        span: Span,
    },
    For {
        binding: String,
        iterable: Expr,
        body: Block,
        span: Span,
    },
    While {
        condition: Expr,
        body: Block,
        span: Span,
    },
    Scope {
        name: String,
        body: Block,
        span: Span,
    },
    Expression {
        value: Expr,
        span: Span,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeSyntax {
    pub kind: TypeKind,
    pub optional: bool,
    pub fallible: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeKind {
    Named {
        name: String,
        arguments: Vec<TypeSyntax>,
    },
    DynamicTrait {
        name: String,
    },
    Tuple(Vec<TypeSyntax>),
    Function {
        parameters: Vec<TypeSyntax>,
        inout_parameters: Vec<bool>,
        result: Box<TypeSyntax>,
        uses: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argument {
    pub name: Option<String>,
    pub inout: bool,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LambdaParameter {
    pub name: String,
    pub inout: bool,
    pub ty: Option<TypeSyntax>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    Wildcard {
        span: Span,
    },
    Binding {
        name: String,
        span: Span,
    },
    Integer {
        value: String,
        span: Span,
    },
    Float {
        value: String,
        span: Span,
    },
    String {
        kind: crate::lexer::StringKind,
        value: String,
        span: Span,
    },
    Boolean {
        value: bool,
        span: Span,
    },
    None {
        span: Span,
    },
    Variant {
        name: String,
        arguments: Vec<Pattern>,
        span: Span,
    },
    Tuple {
        items: Vec<Pattern>,
        span: Span,
    },
}

impl Pattern {
    #[must_use]
    pub const fn span(&self) -> Span {
        match self {
            Self::Wildcard { span }
            | Self::Binding { span, .. }
            | Self::Integer { span, .. }
            | Self::Float { span, .. }
            | Self::String { span, .. }
            | Self::Boolean { span, .. }
            | Self::None { span }
            | Self::Variant { span, .. }
            | Self::Tuple { span, .. } => *span,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StringPart {
    Text(String),
    Expression(Expr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    InterpolatedString {
        parts: Vec<StringPart>,
        span: Span,
    },
    Name {
        value: String,
        span: Span,
    },
    Integer {
        value: String,
        span: Span,
    },
    Float {
        value: String,
        span: Span,
    },
    String {
        kind: crate::lexer::StringKind,
        value: String,
        span: Span,
    },
    Boolean {
        value: bool,
        span: Span,
    },
    None {
        span: Span,
    },
    List {
        items: Vec<Expr>,
        span: Span,
    },
    Map {
        entries: Vec<(Expr, Expr)>,
        span: Span,
    },
    Tuple {
        items: Vec<Expr>,
        span: Span,
    },
    Group {
        value: Box<Expr>,
        span: Span,
    },
    Unary {
        operator: crate::lexer::Punct,
        value: Box<Expr>,
        span: Span,
    },
    Not {
        value: Box<Expr>,
        span: Span,
    },
    Binary {
        left: Box<Expr>,
        operator: BinaryOperator,
        right: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        arguments: Vec<Argument>,
        span: Span,
    },
    Member {
        base: Box<Expr>,
        name: String,
        span: Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Propagate {
        value: Box<Expr>,
        span: Span,
    },
    Catch {
        value: Box<Expr>,
        binding: String,
        handler: Block,
        span: Span,
    },
    Lambda {
        parameters: Vec<LambdaParameter>,
        body: Box<Expr>,
        span: Span,
    },
    If {
        condition: Box<Expr>,
        then_block: Block,
        else_branch: Option<Box<Expr>>,
        span: Span,
    },
    Match {
        subject: Box<Expr>,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Parallel {
        limit: Option<Box<Expr>>,
        tasks: Vec<Expr>,
        span: Span,
    },
    ParallelFor {
        limit: Option<Box<Expr>>,
        binding: String,
        iterable: Box<Expr>,
        body: Block,
        span: Span,
    },
    Unsafe {
        body: Block,
        span: Span,
    },
    Comptime {
        body: Block,
        span: Span,
    },
    Block(Block),
}

impl Expr {
    #[must_use]
    pub const fn span(&self) -> Span {
        match self {
            Self::Name { span, .. }
            | Self::Integer { span, .. }
            | Self::Float { span, .. }
            | Self::String { span, .. }
            | Self::InterpolatedString { span, .. }
            | Self::Boolean { span, .. }
            | Self::None { span }
            | Self::List { span, .. }
            | Self::Map { span, .. }
            | Self::Tuple { span, .. }
            | Self::Group { span, .. }
            | Self::Unary { span, .. }
            | Self::Not { span, .. }
            | Self::Binary { span, .. }
            | Self::Call { span, .. }
            | Self::Member { span, .. }
            | Self::Index { span, .. }
            | Self::Propagate { span, .. }
            | Self::Catch { span, .. }
            | Self::Lambda { span, .. }
            | Self::If { span, .. }
            | Self::Match { span, .. }
            | Self::Parallel { span, .. }
            | Self::ParallelFor { span, .. }
            | Self::Unsafe { span, .. }
            | Self::Comptime { span, .. } => *span,
            Self::Block(block) => block.span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    IntegerDivide,
    Remainder,
    Range,
    InclusiveRange,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    And,
    Or,
    PipeForward,
}
