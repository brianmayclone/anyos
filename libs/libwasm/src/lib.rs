// SPDX-License-Identifier: MIT
//! WebAssembly: reads, validates and runs modules.
//!
//! `Module::new` checks a whole module as the standard demands it. A `Store`
//! holds what running modules consist of: functions, memories, tables and
//! global variables, each known by its number. `invoke` runs a function.
//! Functions of the embedder are called through `Host`.
//!
//! Supported is WebAssembly 2.0 except for the vector instructions. Modules
//! that need more are refused.
#![no_std]
#![deny(unsafe_code)]

extern crate alloc;

mod code;
mod float;
mod module;
#[cfg(target_arch = "x86_64")]
mod native;
mod numeric;
mod reader;
mod run;
mod store;
mod translate;

pub use module::{Export, ExternKind, ExternType, Import, Module};
pub use run::{invoke, Host};
pub use store::{instantiate, Extern, Instance, LinkError, Memory, Store, MOST_PAGES};

use alloc::string::String;
use alloc::vec::Vec;

/// The size of a page of memory.
pub const PAGE: usize = 65536;
/// The most pages a memory can have.
pub const MAX_PAGES: u32 = 65536;
/// The most elements a table can have here.
pub const MAX_TABLE: u32 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValType {
    I32,
    I64,
    F32,
    F64,
    FuncRef,
    ExternRef,
}

impl ValType {
    pub fn is_ref(self) -> bool {
        matches!(self, Self::FuncRef | Self::ExternRef)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FuncType {
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub min: u32,
    pub max: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableType {
    pub element: ValType,
    pub limits: Limits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalType {
    pub value: ValType,
    pub mutable: bool,
}

/// Why a module was refused, and at which byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    pub offset: usize,
}

/// Values are 64 bits without a type. A reference is the number of what it
/// refers to plus one, so null is zero.
pub const NULL: u64 = 0;

/// Why code stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trap {
    Unreachable,
    DivideByZero,
    IntegerOverflow,
    InvalidConversion,
    MemoryOutOfBounds,
    TableOutOfBounds,
    UndefinedElement,
    UninitializedElement,
    SignatureMismatch,
    StackExhausted,
    /// The embedder ended it and knows why.
    Host,
}

impl Trap {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::DivideByZero => "integer divide by zero",
            Self::IntegerOverflow => "integer overflow",
            Self::InvalidConversion => "invalid conversion to integer",
            Self::MemoryOutOfBounds => "out of bounds memory access",
            Self::TableOutOfBounds => "out of bounds table access",
            Self::UndefinedElement => "undefined element",
            Self::UninitializedElement => "uninitialized element",
            Self::SignatureMismatch => "indirect call type mismatch",
            Self::StackExhausted => "call stack exhausted",
            Self::Host => "stopped",
        }
    }
}
