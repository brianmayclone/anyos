use crate::diagnostics::Span;
use crate::intern::Symbol;
use crate::prelude::*;
use crate::typeck::TyKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Local(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub block: BlockId,
    pub statement_index: usize,
}

pub struct MirBody {
    pub basic_blocks: Vec<BasicBlock>,
    pub locals: Vec<LocalDecl>,
    pub arg_count: usize,
    pub name: Symbol,
    pub span: Span,
    pub no_mangle: bool,
}

pub struct LocalDecl {
    pub ty: TyKind,
    pub mutability: crate::ast::Mutability,
    pub name: Option<Symbol>,
    pub span: Span,
}

pub struct BasicBlock {
    pub statements: Vec<Statement>,
    pub terminator: Terminator,
}

pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}

pub enum StatementKind {
    Assign(Place, Rvalue),
    StorageLive(Local),
    StorageDead(Local),
    Nop,
    InlineAsm {
        template: Vec<String>,
        operands: Vec<MirAsmOperand>,
        options: Vec<String>,
    },
}

pub struct MirAsmOperand {
    pub kind: MirAsmOperandKind,
    pub reg: MirAsmReg,
}

pub enum MirAsmOperandKind {
    In(Operand),
    Out(Option<Place>),
    InOut(Operand, Option<Place>),
}

pub enum MirAsmReg {
    Named(String),
    Class(String),
}

pub enum Rvalue {
    Use(Operand),
    Ref(BorrowKind, Place),
    BinaryOp(crate::ast::BinOp, Operand, Operand),
    UnaryOp(crate::ast::UnOp, Operand),
    Cast(Operand, TyKind),
    Aggregate(AggregateKind, Vec<Operand>),
    Discriminant(Place),
    Len(Place),
    /// Construct a vtable on the stack. Each Symbol is a function name.
    MakeVtable(Vec<crate::intern::Symbol>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorrowKind {
    Shared,
    Mutable,
}

pub enum AggregateKind {
    Tuple,
    Array,
    Adt(crate::hir::DefId, usize),
}

#[derive(Debug, Clone)]
pub enum Operand {
    Copy(Place),
    Move(Place),
    Constant(Constant),
    /// Reference to a place (creates a &T or &mut T).
    Ref(Place, crate::ast::Mutability),
}

#[derive(Debug, Clone)]
pub struct Constant {
    pub ty: TyKind,
    pub value: ConstValue,
}

#[derive(Debug, Clone)]
pub enum ConstValue {
    Int(i128),
    Uint(u128),
    Float(f64),
    Bool(bool),
    Char(char),
    Str(String),
    /// The address of these bytes
    Bytes(Vec<u8>),
    FnItem(crate::intern::Symbol),
    /// Reference to a static variable by its symbol name
    StaticRef(crate::intern::Symbol),
    /// Reference to a method by name (for virtual dispatch / trait method calls)
    MethodRef(crate::intern::Symbol),
    Unit,
}

#[derive(Debug, Clone)]
pub struct Place {
    pub local: Local,
    pub projections: Vec<Projection>,
}

impl Place {
    pub fn local(local: Local) -> Self {
        Place {
            local,
            projections: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Projection {
    Field(usize),
    Index(Local),
    Deref,
}

pub enum Terminator {
    Goto(BlockId),
    SwitchInt {
        operand: Operand,
        targets: Vec<(u128, BlockId)>,
        default: BlockId,
    },
    Call {
        func: Operand,
        args: Vec<Operand>,
        dest: Place,
        target: BlockId,
    },
    Return,
    Unreachable,
}
