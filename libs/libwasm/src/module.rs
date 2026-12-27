// SPDX-License-Identifier: MIT
//! The sections of a module.

use crate::code::Code;
use crate::reader::{Reader, Result};
use crate::{translate, Error, FuncType, GlobalType, Limits, TableType, ValType, MAX_PAGES};
use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;

/// Larger numbers of things only cost memory.
const MOST: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternKind {
    Function,
    Table,
    Memory,
    Global,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternType {
    Function(FuncType),
    Table(TableType),
    Memory(Limits),
    Global(GlobalType),
}

impl ExternType {
    pub fn kind(&self) -> ExternKind {
        match self {
            Self::Function(_) => ExternKind::Function,
            Self::Table(_) => ExternKind::Table,
            Self::Memory(_) => ExternKind::Memory,
            Self::Global(_) => ExternKind::Global,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub kind: ExternType,
}

#[derive(Clone, Debug)]
pub struct Export {
    pub name: String,
    pub kind: ExternKind,
    pub index: u32,
}

/// An expression that is worked out when a module starts.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Constant {
    Value(u64),
    Global(u32),
    Function(u32),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Mode {
    Active { target: u32, offset: Constant },
    Passive,
    Declared,
}

pub(crate) struct Elements {
    pub mode: Mode,
    pub kind: ValType,
    pub items: Vec<Constant>,
}

pub(crate) struct Data {
    pub mode: Mode,
    pub start: usize,
    pub length: usize,
}

pub(crate) struct Body {
    pub start: usize,
    pub length: usize,
    /// Translated when it runs for the first time.
    pub code: OnceCell<Rc<Code>>,
}

/// A checked module.
#[derive(Default)]
pub struct Module {
    pub(crate) bytes: Rc<[u8]>,
    pub(crate) types: Vec<Rc<FuncType>>,
    pub(crate) imports: Vec<Import>,
    /// The types of all functions, the imported ones first. The same goes
    /// for the other lists.
    pub(crate) functions: Vec<u32>,
    pub(crate) tables: Vec<TableType>,
    pub(crate) memories: Vec<Limits>,
    pub(crate) globals: Vec<GlobalType>,
    pub(crate) imported_functions: usize,
    pub(crate) imported_tables: usize,
    pub(crate) imported_memories: usize,
    pub(crate) imported_globals: usize,
    pub(crate) initial: Vec<Constant>,
    pub(crate) exports: Vec<Export>,
    pub(crate) start: Option<u32>,
    pub(crate) elements: Vec<Elements>,
    pub(crate) data: Vec<Data>,
    pub(crate) data_count: Option<u32>,
    pub(crate) bodies: Vec<Body>,
    /// Functions that code may refer to.
    pub(crate) declared: BTreeSet<u32>,
    custom: Vec<(String, usize, usize)>,
}

impl Module {
    pub fn new(bytes: &[u8]) -> core::result::Result<Self, Error> {
        let mut module = Self { bytes: bytes.into(), ..Self::default() };
        module.read(bytes)?;
        for index in 0..module.bodies.len() {
            translate::translate(&module, index, false)?;
        }
        Ok(module)
    }

    pub fn exports(&self) -> &[Export] {
        &self.exports
    }

    pub fn imports(&self) -> &[Import] {
        &self.imports
    }

    /// The contents of all custom sections with this name.
    pub fn custom_sections<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.custom.iter().filter(move |(own, ..)| own == name)
            .map(|&(_, start, length)| &self.bytes[start..start + length])
    }

    pub(crate) fn type_of(&self, function: u32) -> Option<&Rc<FuncType>> {
        self.types.get(*self.functions.get(function as usize)? as usize)
    }

    fn read(&mut self, bytes: &[u8]) -> Result<()> {
        let mut reader = Reader::new(bytes, 0);
        if reader.take(4).ok() != Some(b"\0asm") {
            return Reader::new(bytes, 0).fail("magic header not detected");
        }
        if reader.take(4).ok() != Some(&[1, 0, 0, 0]) {
            return Reader::new(bytes, 4).fail("unknown binary version");
        }
        let mut last = 0;
        let mut functions = 0;
        while !reader.is_empty() {
            let id = reader.byte()?;
            let length = reader.u32()? as usize;
            if length > reader.left() {
                return reader.fail("length out of bounds");
            }
            let mut section = reader.part(length)?;
            if id == 0 {
                let name = section.name()?;
                self.custom.push((name, section.offset(), section.left()));
                continue;
            }
            // The count of the data comes before the code that needs it.
            let order = match id {
                1..=9 => id * 2,
                12 => 19,
                10 | 11 => id * 2,
                _ => return section.fail("malformed section id"),
            };
            if order <= last {
                return section.fail("unexpected content after last section");
            }
            last = order;
            self.section(id, &mut section, &mut functions)?;
            if !section.is_empty() {
                return section.fail("section size mismatch");
            }
        }
        if functions != self.bodies.len() {
            return reader.fail("function and code section have inconsistent lengths");
        }
        if self.data_count.is_some_and(|count| count as usize != self.data.len()) {
            return reader.fail("data count and data section have inconsistent lengths");
        }
        Ok(())
    }

    fn section(&mut self, id: u8, section: &mut Reader, functions: &mut usize) -> Result<()> {
        if id == 8 {
            let start = section.u32()?;
            match self.type_of(start) {
                None => return section.fail("unknown function"),
                Some(kind) if **kind != FuncType::default() => return section.fail("start function"),
                Some(_) => self.start = Some(start),
            }
            return Ok(());
        }
        if id == 12 {
            self.data_count = Some(section.u32()?);
            return Ok(());
        }
        let count = section.u32()?;
        if count > MOST || count as usize > section.left() {
            return section.fail("unexpected end");
        }
        let mut names = BTreeSet::new();
        for _ in 0..count {
            match id {
                1 => {
                    if section.byte()? != 0x60 {
                        return section.fail("malformed function type");
                    }
                    let params = types(section)?;
                    let results = types(section)?;
                    self.types.push(Rc::new(FuncType { params, results }));
                }
                2 => self.import(section)?,
                3 => {
                    let kind = section.u32()?;
                    if kind as usize >= self.types.len() {
                        return section.fail("unknown type");
                    }
                    self.functions.push(kind);
                    *functions += 1;
                }
                4 => {
                    let table = table_type(section)?;
                    self.tables.push(table);
                }
                5 => {
                    let memory = memory_type(section)?;
                    self.memories.push(memory);
                    if self.memories.len() > 1 {
                        return section.fail("multiple memories");
                    }
                }
                6 => {
                    let kind = global_type(section)?;
                    let value = self.constant(section, kind.value)?;
                    self.globals.push(kind);
                    self.initial.push(value);
                }
                7 => {
                    let name = section.name()?;
                    let (kind, most) = match section.byte()? {
                        0 => (ExternKind::Function, self.functions.len()),
                        1 => (ExternKind::Table, self.tables.len()),
                        2 => (ExternKind::Memory, self.memories.len()),
                        3 => (ExternKind::Global, self.globals.len()),
                        _ => return section.fail("malformed export kind"),
                    };
                    let index = section.u32()?;
                    if index as usize >= most {
                        return section.fail(match kind {
                            ExternKind::Function => "unknown function",
                            ExternKind::Table => "unknown table",
                            ExternKind::Memory => "unknown memory",
                            ExternKind::Global => "unknown global",
                        });
                    }
                    if !names.insert(name.clone()) {
                        return section.fail("duplicate export name");
                    }
                    if kind == ExternKind::Function {
                        self.declared.insert(index);
                    }
                    self.exports.push(Export { name, kind, index });
                }
                9 => self.element_segment(section)?,
                10 => {
                    let length = section.u32()? as usize;
                    let start = section.offset();
                    section.take(length)?;
                    if self.bodies.len() >= *functions {
                        return section.fail("function and code section have inconsistent lengths");
                    }
                    self.bodies.push(Body { start, length, code: OnceCell::new() });
                }
                _ => self.data_segment(section)?,
            }
        }
        Ok(())
    }

    fn import(&mut self, section: &mut Reader) -> Result<()> {
        let module = section.name()?;
        let name = section.name()?;
        let kind = match section.byte()? {
            0 => {
                let index = section.u32()?;
                let Some(kind) = self.types.get(index as usize) else { return section.fail("unknown type") };
                let kind = ExternType::Function((**kind).clone());
                self.functions.push(index);
                self.imported_functions += 1;
                kind
            }
            1 => {
                let table = table_type(section)?;
                self.tables.push(table);
                self.imported_tables += 1;
                ExternType::Table(table)
            }
            2 => {
                let memory = memory_type(section)?;
                self.memories.push(memory);
                self.imported_memories += 1;
                if self.memories.len() > 1 {
                    return section.fail("multiple memories");
                }
                ExternType::Memory(memory)
            }
            3 => {
                let global = global_type(section)?;
                self.globals.push(global);
                self.imported_globals += 1;
                ExternType::Global(global)
            }
            _ => return section.fail("malformed import kind"),
        };
        self.imports.push(Import { module, name, kind });
        Ok(())
    }

    fn element_segment(&mut self, section: &mut Reader) -> Result<()> {
        let flags = section.u32()?;
        if flags > 7 {
            return section.fail("malformed elements segment kind");
        }
        let expressions = flags & 4 != 0;
        let mode = if flags & 1 == 0 {
            let target = if flags & 2 != 0 { section.u32()? } else { 0 };
            if target as usize >= self.tables.len() {
                return section.fail("unknown table");
            }
            Mode::Active { target, offset: self.constant(section, ValType::I32)? }
        } else if flags & 2 != 0 {
            Mode::Declared
        } else {
            Mode::Passive
        };
        let kind = if flags & 3 == 0 {
            ValType::FuncRef
        } else if expressions {
            section.reference_type()?
        } else {
            if section.byte()? != 0 {
                return section.fail("malformed element kind");
            }
            ValType::FuncRef
        };
        if let Mode::Active { target, .. } = mode {
            if self.tables[target as usize].element != kind {
                return section.fail("type mismatch");
            }
        }
        let count = section.u32()?;
        if count as usize > section.left() {
            return section.fail("unexpected end");
        }
        let mut items = Vec::with_capacity(count as usize);
        for _ in 0..count {
            items.push(if expressions {
                self.constant(section, kind)?
            } else {
                let function = section.u32()?;
                if function as usize >= self.functions.len() {
                    return section.fail("unknown function");
                }
                self.declared.insert(function);
                Constant::Function(function)
            });
        }
        self.elements.push(Elements { mode, kind, items });
        Ok(())
    }

    fn data_segment(&mut self, section: &mut Reader) -> Result<()> {
        let mode = match section.u32()? {
            1 => Mode::Passive,
            flags @ (0 | 2) => {
                let target = if flags == 2 { section.u32()? } else { 0 };
                if target as usize >= self.memories.len() {
                    return section.fail("unknown memory");
                }
                Mode::Active { target, offset: self.constant(section, ValType::I32)? }
            }
            _ => return section.fail("malformed data segment kind"),
        };
        let length = section.u32()? as usize;
        let start = section.offset();
        section.take(length)?;
        self.data.push(Data { mode, start, length });
        Ok(())
    }

    fn constant(&mut self, section: &mut Reader, wanted: ValType) -> Result<Constant> {
        let mut last = None;
        loop {
            let (value, kind) = match section.byte()? {
                0x0b => break,
                0x41 => (Constant::Value(section.i32()? as u32 as u64), ValType::I32),
                0x42 => (Constant::Value(section.i64()? as u64), ValType::I64),
                0x43 => (Constant::Value(section.f32()? as u64), ValType::F32),
                0x44 => (Constant::Value(section.f64()?), ValType::F64),
                0x23 => {
                    let index = section.u32()?;
                    match self.globals.get(index as usize) {
                        Some(global) if (index as usize) < self.imported_globals => {
                            if global.mutable {
                                return section.fail("constant expression required");
                            }
                            (Constant::Global(index), global.value)
                        }
                        _ => return section.fail("unknown global"),
                    }
                }
                0xd0 => (Constant::Value(crate::NULL), section.reference_type()?),
                0xd2 => {
                    let index = section.u32()?;
                    if index as usize >= self.functions.len() {
                        return section.fail("unknown function");
                    }
                    self.declared.insert(index);
                    (Constant::Function(index), ValType::FuncRef)
                }
                _ => return section.fail("constant expression required"),
            };
            if last.replace((value, kind)).is_some() {
                return section.fail("type mismatch");
            }
        }
        match last {
            Some((value, kind)) if kind == wanted => Ok(value),
            _ => section.fail("type mismatch"),
        }
    }
}

fn types(section: &mut Reader) -> Result<Vec<ValType>> {
    let count = section.u32()?;
    if count > 1000 {
        return section.fail("too many values");
    }
    (0..count).map(|_| section.value_type()).collect()
}

fn limits(section: &mut Reader) -> Result<Limits> {
    let flags = section.byte()?;
    let min = match flags {
        0 | 1 => section.u32()?,
        2 | 3 => return section.fail("shared memory is not supported"),
        _ => return section.fail("malformed limits flags"),
    };
    let max = if flags == 1 { Some(section.u32()?) } else { None };
    if max.is_some_and(|max| max < min) {
        return section.fail("size minimum must not be greater than maximum");
    }
    Ok(Limits { min, max })
}

fn memory_type(section: &mut Reader) -> Result<Limits> {
    let limits = limits(section)?;
    if limits.min > MAX_PAGES || limits.max.is_some_and(|max| max > MAX_PAGES) {
        return section.fail("memory size must be at most 65536 pages (4GiB)");
    }
    Ok(limits)
}

fn table_type(section: &mut Reader) -> Result<TableType> {
    let element = section.reference_type()?;
    Ok(TableType { element, limits: limits(section)? })
}

fn global_type(section: &mut Reader) -> Result<GlobalType> {
    let value = section.value_type()?;
    match section.byte()? {
        flag @ (0 | 1) => Ok(GlobalType { value, mutable: flag == 1 }),
        _ => section.fail("malformed mutability"),
    }
}
