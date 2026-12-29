use crate::span::Spanned;

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub items: Vec<Spanned<Item>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub name: String,
    pub args: Vec<AttrArg>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AttrArg {
    Positional(Spanned<Expr>),
    Named {
        key: String,
        value: Spanned<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Import(String),
    Use(String),
    Entity(EntityDecl),
    Struct(StructDecl),
    TypeAlias {
        name: String,
        generics: Vec<String>,
        ty: Spanned<TypeExpr>,
    },
    Enum(EnumDecl),
    Interface(InterfaceDecl),
    Impl(ImplDecl),
    Mod(ModDecl),
    Function(FnDecl),
    Test(TestDecl),
    Validator(ValidatorDecl),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatorDecl {
    pub name: String,
    pub target: String,
    pub rules: Vec<Spanned<ValidatorRule>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ValidatorRule {
    RuleFor {
        field: String,
        chain: Spanned<Expr>,
    },
    When {
        condition: Spanned<Expr>,
        rules: Vec<Spanned<ValidatorRule>>,
    },
    Unless {
        condition: Spanned<Expr>,
        rules: Vec<Spanned<ValidatorRule>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TestDecl {
    pub name: String,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub attrs: Vec<Spanned<Attribute>>,
    pub name: String,
    pub variants: Vec<EnumVariant>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EnumVariant {
    Unit(String),
    Tuple {
        name: String,
        types: Vec<Spanned<TypeExpr>>,
    },
    Struct {
        name: String,
        fields: Vec<Spanned<FieldDecl>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub attrs: Vec<Spanned<Attribute>>,
    pub name: String,
    pub ty: Spanned<TypeExpr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityDecl {
    pub attrs: Vec<Spanned<Attribute>>,
    pub name: String,
    pub fields: Vec<Spanned<FieldDecl>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub attrs: Vec<Spanned<Attribute>>,
    pub name: String,
    pub generics: Vec<String>,
    pub fields: Vec<Spanned<FieldDecl>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InterfaceDecl {
    pub attrs: Vec<Spanned<Attribute>>,
    pub name: String,
    pub methods: Vec<Spanned<FnSig>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImplDecl {
    pub trait_ref: Option<Spanned<TypeExpr>>,
    pub target: Spanned<TypeExpr>,
    pub items: Vec<Spanned<ImplItem>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImplItem {
    Function(FnDecl),
    TypeAlias {
        name: String,
        ty: Spanned<TypeExpr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModDecl {
    pub attrs: Vec<Spanned<Attribute>>,
    pub name: String,
    pub items: Vec<Spanned<Item>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnSig {
    pub attrs: Vec<Spanned<Attribute>>,
    pub is_async: bool,
    pub name: String,
    pub generics: Vec<String>,
    pub params: Vec<Spanned<Param>>,
    pub return_type: Option<Spanned<TypeExpr>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub sig: FnSig,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    SelfParam { by_ref: bool, mutable: bool },
    Typed {
        pattern: ParamPattern,
        ty: Spanned<TypeExpr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParamPattern {
    Ident {
        name: String,
        by_ref: bool,
        mutable: bool,
    },
    TupleStruct {
        path: Vec<String>,
        inner: Box<ParamPattern>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Unit,
    Named {
        path: Vec<String>,
        generics: Vec<Spanned<TypeExpr>>,
    },
    Tuple(Vec<Spanned<TypeExpr>>),
}

pub type Block = Vec<Spanned<Stmt>>;

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        name: String,
        mutable: bool,
        ty: Option<Spanned<TypeExpr>>,
        value: Spanned<Expr>,
    },
    Return(Option<Spanned<Expr>>),
    If {
        condition: Spanned<Expr>,
        then_block: Block,
        else_block: Option<Block>,
    },
    While {
        condition: Spanned<Expr>,
        body: Block,
    },
    For {
        var: String,
        iter: Spanned<Expr>,
        body: Block,
    },
    Match {
        scrutinee: Spanned<Expr>,
        arms: Vec<MatchArm>,
    },
    Expr(Spanned<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: String,
    pub body: MatchBody,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchBody {
    Expr(Spanned<Expr>),
    Return(Option<Spanned<Expr>>),
    Block(Block),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    NullCoalesce,
    Or,
    And,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructFieldInit {
    pub name: String,
    pub value: Spanned<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Unit,
    Int(i64),
    Float(f64),
    Str(String),
    FStr(String),
    Bool(bool),
    Ident(String),
    Path(Vec<String>),
    Unary {
        op: UnaryOp,
        expr: Box<Spanned<Expr>>,
    },
    Ref(Box<Spanned<Expr>>),
    Binary {
        left: Box<Spanned<Expr>>,
        op: BinaryOp,
        right: Box<Spanned<Expr>>,
    },
    Call {
        callee: Box<Spanned<Expr>>,
        args: Vec<Spanned<Expr>>,
    },
    MethodCall {
        receiver: Box<Spanned<Expr>>,
        method: String,
        args: Vec<Spanned<Expr>>,
    },
    Field {
        receiver: Box<Spanned<Expr>>,
        field: String,
    },
    Await(Box<Spanned<Expr>>),
    Try(Box<Spanned<Expr>>),
    StructInit {
        path: Vec<String>,
        fields: Vec<StructFieldInit>,
        spread: Option<Box<Spanned<Expr>>>,
    },
    Tuple(Vec<Spanned<Expr>>),
    List(Vec<Spanned<Expr>>),
    Index {
        target: Box<Spanned<Expr>>,
        index: Box<Spanned<Expr>>,
    },
    Closure {
        params: Vec<String>,
        body: Box<Spanned<Expr>>,
    },
}
