// SPDX-License-Identifier: MIT
//! What running modules consist of, and how a module becomes an instance.

use crate::code::Ins;
use crate::module::{Constant, ExternType, Mode};
use crate::run::{invoke, Host};
use crate::{ExternKind, FuncType, GlobalType, Limits, Module, TableType, Trap, ValType, MAX_TABLE, NULL, PAGE};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

/// More memory than this is refused, whatever a module allows itself.
pub const MOST_PAGES: u32 = 32768;

/// Something in a store, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extern {
    Function(u32),
    Table(u32),
    Memory(u32),
    Global(u32),
}

/// Why a module did not become an instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// The import with this number does not fit.
    Import(usize, &'static str),
    /// There is no room for a memory or a table.
    TooLarge,
    Trap(Trap),
}

pub(crate) enum Target {
    Code { instance: Rc<Instance>, body: usize },
    /// A function of the embedder with a number that it chose.
    Host(u32),
}

pub(crate) struct Function {
    pub kind: Rc<FuncType>,
    /// The number of the type in the whole store.
    pub type_id: u32,
    pub target: Target,
}

impl Function {
    /// The number of its instance. Functions of the embedder have none.
    #[cfg(target_arch = "x86_64")]
    pub fn instance(&self) -> u32 {
        match &self.target {
            Target::Code { instance, .. } => instance.number,
            Target::Host(_) => crate::native::NOBODY,
        }
    }
}

pub(crate) struct Table {
    pub kind: TableType,
    pub items: Vec<u64>,
}

pub struct Memory {
    /// Shared with the embedder. When the memory grows, the bytes move and
    /// the old place is left empty.
    pub bytes: Rc<RefCell<Vec<u8>>>,
    pub max: Option<u32>,
}

pub(crate) struct Global {
    pub kind: GlobalType,
    pub value: u64,
}

pub struct Instance {
    /// Its number in the store.
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) number: u32,
    pub(crate) module: Rc<Module>,
    pub(crate) functions: Vec<u32>,
    pub(crate) tables: Vec<u32>,
    pub(crate) memories: Vec<u32>,
    pub(crate) globals: Vec<u32>,
    pub(crate) types: Vec<u32>,
    pub(crate) elements: RefCell<Vec<Vec<u64>>>,
    pub(crate) dropped: RefCell<Vec<bool>>,
}

impl Instance {
    pub fn module(&self) -> &Rc<Module> {
        &self.module
    }

    /// The names of all exports and what they stand for.
    pub fn exports(&self) -> impl Iterator<Item = (&str, Extern)> {
        self.module.exports.iter().map(|export| {
            let index = export.index as usize;
            (export.name.as_str(), match export.kind {
                ExternKind::Function => Extern::Function(self.functions[index]),
                ExternKind::Table => Extern::Table(self.tables[index]),
                ExternKind::Memory => Extern::Memory(self.memories[index]),
                ExternKind::Global => Extern::Global(self.globals[index]),
            })
        })
    }

    pub fn export(&self, name: &str) -> Option<Extern> {
        self.exports().find(|(own, _)| *own == name).map(|(_, value)| value)
    }

    pub(crate) fn data(&self, index: usize) -> &[u8] {
        if self.dropped.borrow()[index] {
            return &[];
        }
        let data = &self.module.data[index];
        &self.module.bytes[data.start..data.start + data.length]
    }
}

#[derive(Default)]
pub struct Store {
    pub(crate) functions: Vec<Function>,
    pub(crate) tables: Vec<Table>,
    pub(crate) memories: Vec<Memory>,
    pub(crate) globals: Vec<Global>,
    types: Vec<Rc<FuncType>>,
    /// How many calls from outside are not finished.
    pub(crate) depth: usize,
    /// Slots of finished runs, to use again.
    pub(crate) spare: Vec<Vec<u64>>,
    instances: u32,
    /// How far runs may go down on the stack, while there are any.
    pub(crate) stack_limit: usize,
    #[cfg(target_arch = "x86_64")]
    pub(crate) machine: crate::native::Machine,
}

impl Store {
    fn type_id(&mut self, kind: &Rc<FuncType>) -> u32 {
        let found = self.types.iter().position(|own| own == kind);
        found.unwrap_or_else(|| {
            self.types.push(kind.clone());
            self.types.len() - 1
        }) as u32
    }

    pub fn add_host_function(&mut self, kind: FuncType, id: u32) -> u32 {
        let kind = Rc::new(kind);
        let type_id = self.type_id(&kind);
        self.functions.push(Function { kind, type_id, target: Target::Host(id) });
        self.functions.len() as u32 - 1
    }

    pub fn add_table(&mut self, kind: TableType, value: u64) -> Option<u32> {
        let count = kind.limits.min;
        let mut items = Vec::new();
        if count > MAX_TABLE || items.try_reserve_exact(count as usize).is_err() {
            return None;
        }
        items.resize(count as usize, value);
        self.tables.push(Table { kind, items });
        Some(self.tables.len() as u32 - 1)
    }

    pub fn add_memory(&mut self, limits: Limits) -> Option<u32> {
        let mut bytes = Vec::new();
        if limits.min > MOST_PAGES || !extend(&mut bytes, limits.min as usize * PAGE) {
            return None;
        }
        self.memories.push(Memory { bytes: Rc::new(RefCell::new(bytes)), max: limits.max });
        Some(self.memories.len() as u32 - 1)
    }

    pub fn add_global(&mut self, kind: GlobalType, value: u64) -> u32 {
        self.globals.push(Global { kind, value });
        self.globals.len() as u32 - 1
    }

    pub fn function_type(&self, function: u32) -> &Rc<FuncType> {
        &self.functions[function as usize].kind
    }

    pub fn table_type(&self, table: u32) -> TableType {
        self.tables[table as usize].kind
    }

    pub fn table(&self, table: u32) -> &[u64] {
        &self.tables[table as usize].items
    }

    pub fn table_mut(&mut self, table: u32) -> &mut [u64] {
        &mut self.tables[table as usize].items
    }

    /// The size before, or nothing if it cannot grow so much.
    pub fn grow_table(&mut self, table: u32, by: u32, value: u64) -> Option<u32> {
        let table = &mut self.tables[table as usize];
        let old = table.items.len() as u32;
        let size = old.checked_add(by)?;
        if size > table.kind.limits.max.unwrap_or(u32::MAX).min(MAX_TABLE)
            || table.items.try_reserve(by as usize).is_err()
        {
            return None;
        }
        table.items.resize(size as usize, value);
        Some(old)
    }

    pub fn memory(&self, memory: u32) -> &Memory {
        &self.memories[memory as usize]
    }

    /// The size before in pages, or nothing if it cannot grow so much. The
    /// bytes have a new place afterwards, also when they did not grow.
    pub fn grow_memory(&mut self, memory: u32, by: u32) -> Option<u32> {
        let memory = &mut self.memories[memory as usize];
        let mut bytes = core::mem::take(&mut *memory.bytes.borrow_mut());
        let old = grow(&mut bytes, by, memory.max);
        if old.is_some() {
            memory.bytes = Rc::new(RefCell::new(bytes));
        } else {
            *memory.bytes.borrow_mut() = bytes;
        }
        old
    }

    pub fn global_type(&self, global: u32) -> GlobalType {
        self.globals[global as usize].kind
    }

    pub fn global(&self, global: u32) -> u64 {
        self.globals[global as usize].value
    }

    pub fn set_global(&mut self, global: u32, value: u64) {
        self.globals[global as usize].value = value;
    }

    /// Leaves everything to the interpreter.
    pub fn without_machine_code(&mut self) {
        #[cfg(target_arch = "x86_64")]
        self.machine.turn_off();
    }

    /// Uses machine code from this call of a function on, for tests.
    pub fn machine_code_after(&mut self, _calls: u32) {
        #[cfg(target_arch = "x86_64")]
        self.machine.compile_after(_calls);
    }

    /// How many functions have machine code.
    pub fn machine_code_count(&self) -> usize {
        #[cfg(target_arch = "x86_64")]
        return self.machine.compiled();
        #[cfg(not(target_arch = "x86_64"))]
        0
    }

    /// The function that an indirect call means.
    pub(crate) fn choose(&self, instance: &Instance, ins: Ins, place: u32) -> Result<u32, Trap> {
        let table = &self.tables[instance.tables[ins.c as usize] as usize].items;
        match table.get(place as usize) {
            None => Err(Trap::UndefinedElement),
            Some(0) => Err(Trap::UninitializedElement),
            Some(function) => {
                let function = *function as u32 - 1;
                let fits = self.functions[function as usize].type_id == instance.types[ins.imm as usize];
                if fits { Ok(function) } else { Err(Trap::SignatureMismatch) }
            }
        }
    }

    /// Whether code of the store is running, so more values than those of
    /// `external_values` can be in use.
    pub fn is_running(&self) -> bool {
        self.depth > 0
    }

    /// The values of the embedder that tables and variables hold.
    pub fn external_values(&self) -> impl Iterator<Item = u64> + '_ {
        let tables = self.tables.iter().filter(|table| table.kind.element == ValType::ExternRef);
        let globals = self.globals.iter().filter(|global| global.kind.value == ValType::ExternRef);
        tables.flat_map(|table| table.items.iter().copied()).chain(globals.map(|global| global.value))
            .filter(|value| *value != NULL)
    }

    fn fits(&self, wanted: &ExternType, given: Extern) -> Result<(), &'static str> {
        let limits = |wanted: Limits, size: usize, max: Option<u32>| {
            let room = wanted.max.is_none_or(|most| max.is_some_and(|max| max <= most));
            if size >= wanted.min as usize && room { Ok(()) } else { Err("incompatible import type") }
        };
        match (wanted, given) {
            (ExternType::Function(kind), Extern::Function(at)) if **self.function_type(at) == *kind => Ok(()),
            (ExternType::Global(kind), Extern::Global(at)) if self.global_type(at) == *kind => Ok(()),
            (ExternType::Memory(kind), Extern::Memory(at)) => {
                let memory = self.memory(at);
                limits(*kind, memory.bytes.borrow().len() / PAGE, memory.max)
            }
            (ExternType::Table(kind), Extern::Table(at)) if self.table_type(at).element == kind.element =>
                limits(kind.limits, self.table(at).len(), self.table_type(at).limits.max),
            _ => Err("incompatible import type"),
        }
    }
}

fn extend(bytes: &mut Vec<u8>, size: usize) -> bool {
    if bytes.try_reserve_exact(size - bytes.len()).is_err() {
        return false;
    }
    bytes.resize(size, 0);
    true
}

pub(crate) fn grow(bytes: &mut Vec<u8>, by: u32, max: Option<u32>) -> Option<u32> {
    let old = (bytes.len() / PAGE) as u32;
    let size = old.checked_add(by)?;
    (size <= max.unwrap_or(MOST_PAGES).min(MOST_PAGES) && extend(bytes, size as usize * PAGE)).then_some(old)
}

/// Whether `count` things from `at` on are among `size`.
pub(crate) fn inside(at: u64, count: u64, size: usize) -> bool {
    at + count <= size as u64
}

/// Makes an instance of a module and runs its start function. `imports` are
/// in the order of the module.
pub fn instantiate(
    store: &RefCell<Store>, module: &Rc<Module>, imports: &[Extern], host: &mut dyn Host,
) -> Result<Rc<Instance>, LinkError> {
    let instance = link(&mut store.borrow_mut(), module, imports)?;
    if let Some(start) = module.start {
        invoke(store, instance.functions[start as usize], &[], host).map_err(LinkError::Trap)?;
    }
    Ok(instance)
}

fn link(store: &mut Store, module: &Rc<Module>, imports: &[Extern]) -> Result<Rc<Instance>, LinkError> {
    let (mut functions, mut tables, mut memories, mut globals) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (index, wanted) in module.imports.iter().enumerate() {
        let given = *imports.get(index).ok_or(LinkError::Import(index, "unknown import"))?;
        store.fits(&wanted.kind, given).map_err(|why| LinkError::Import(index, why))?;
        match given {
            Extern::Function(at) => functions.push(at),
            Extern::Table(at) => tables.push(at),
            Extern::Memory(at) => memories.push(at),
            Extern::Global(at) => globals.push(at),
        }
    }
    let types: Vec<u32> = module.types.iter().map(|kind| store.type_id(kind)).collect();
    let first = store.functions.len() as u32;
    functions.extend((0..module.bodies.len() as u32).map(|index| first + index));
    for table in &module.tables[module.imported_tables..] {
        tables.push(store.add_table(*table, NULL).ok_or(LinkError::TooLarge)?);
    }
    for memory in &module.memories[module.imported_memories..] {
        memories.push(store.add_memory(*memory).ok_or(LinkError::TooLarge)?);
    }
    let value = |store: &Store, globals: &[u32], constant: Constant| match constant {
        Constant::Value(value) => value,
        Constant::Global(index) => store.global(globals[index as usize]),
        Constant::Function(index) => functions[index as usize] as u64 + 1,
    };
    for (kind, initial) in module.globals[module.imported_globals..].iter().zip(&module.initial) {
        let initial = value(store, &globals, *initial);
        globals.push(store.add_global(*kind, initial));
    }
    let elements = module.elements.iter()
        .map(|part| part.items.iter().map(|item| value(store, &globals, *item)).collect())
        .collect();
    let offsets = |store: &Store, mode: Mode| match mode {
        Mode::Active { target, offset } => Some((target as usize, value(store, &globals, offset))),
        _ => None,
    };
    let element_places: Vec<_> = module.elements.iter().map(|part| offsets(store, part.mode)).collect();
    let data_places: Vec<_> = module.data.iter().map(|part| offsets(store, part.mode)).collect();
    store.instances += 1;
    let instance = Rc::new(Instance {
        number: store.instances, module: module.clone(), functions, tables, memories, globals, types,
        elements: RefCell::new(elements),
        dropped: RefCell::new(module.data.iter().map(|_| false).collect()),
    });
    for body in 0..module.bodies.len() {
        let index = module.functions[module.imported_functions + body] as usize;
        store.functions.push(Function {
            kind: module.types[index].clone(),
            type_id: instance.types[index],
            target: Target::Code { instance: instance.clone(), body },
        });
    }
    // What was written before something does not fit stays.
    for (index, place) in element_places.into_iter().enumerate() {
        let mut elements = instance.elements.borrow_mut();
        if let Some((table, at)) = place {
            let part = &elements[index];
            let items = &mut store.tables[instance.tables[table] as usize].items;
            if !inside(at, part.len() as u64, items.len()) {
                return Err(LinkError::Trap(Trap::TableOutOfBounds));
            }
            items[at as usize..at as usize + part.len()].copy_from_slice(part);
        }
        if !matches!(module.elements[index].mode, Mode::Passive) {
            elements[index] = Vec::new();
        }
    }
    for (index, place) in data_places.into_iter().enumerate() {
        let Some((memory, at)) = place else { continue };
        let part = instance.data(index);
        let mut bytes = store.memories[instance.memories[memory] as usize].bytes.borrow_mut();
        if !inside(at, part.len() as u64, bytes.len()) {
            return Err(LinkError::Trap(Trap::MemoryOutOfBounds));
        }
        bytes[at as usize..at as usize + part.len()].copy_from_slice(part);
        instance.dropped.borrow_mut()[index] = true;
    }
    Ok(instance)
}

impl LinkError {
    pub fn message(&self) -> String {
        String::from(match self {
            Self::Import(_, why) => why,
            Self::TooLarge => "could not allocate memory",
            Self::Trap(trap) => trap.message(),
        })
    }
}

/// The name of a type in the text format and in JavaScript.
impl ValType {
    pub fn name(self) -> &'static str {
        match self {
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::FuncRef => "funcref",
            Self::ExternRef => "externref",
        }
    }
}
