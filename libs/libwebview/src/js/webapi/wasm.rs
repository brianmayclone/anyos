//! Connects `libwasm` with scripts.
//!
//! `wasm.js` defines the interfaces and checks what they are given. All
//! modules of a page share one store. What scripts see of it, like functions
//! and memories, is made once and found again by its address.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use libjs::value::{JsBigInt, JsObject};
use libjs::vm::native_array::{array_from, to_number_vm};
use libjs::vm::native_bigint::to_bigint;
use libjs::vm::native_math::to_uint32;
use libjs::vm::{linear_memory, native_fn_with_length};
use libjs::{JsValue, Vm};
use libwasm::{
    instantiate, invoke, Extern, ExternKind, ExternType, FuncType, GlobalType, Host, Limits, LinkError, Module, Store,
    TableType, Trap, ValType, NULL,
};

use super::super::fetch::snapshot_buffer;
use super::super::http::buffer_bytes;

type Bytes = Rc<RefCell<Vec<u8>>>;

/// How many instructions of a script a tick counts as.
const TICK: u64 = 1 << 16;

#[derive(Default)]
struct State {
    store: RefCell<Store>,
    inner: RefCell<Inner>,
}

#[derive(Default)]
struct Inner {
    modules: Vec<Rc<Module>>,
    /// Functions of the page that code calls.
    imports: Vec<(JsValue, Rc<FuncType>)>,
    /// What scripts see, and the way back from there.
    shown: BTreeMap<(u8, u32), JsValue>,
    known: BTreeMap<usize, Extern>,
    /// The buffers of the memories, with the bytes they show.
    buffers: BTreeMap<u32, (JsValue, Bytes)>,
    /// Values of the page that code holds.
    values: Vec<JsValue>,
    free: Vec<u32>,
    /// When to look for values that are not held any more.
    limit: usize,
    /// The constructors of errors and the prototypes.
    parts: Vec<JsValue>,
    /// What a function of the page has thrown.
    thrown: Option<JsValue>,
}

const LINK_ERROR: usize = 0;
const RUNTIME_ERROR: usize = 1;
const MEMORY: usize = 2;
const TABLE: usize = 3;
const GLOBAL: usize = 4;

/// The value to return, or an exception.
type Answer = Result<JsValue, JsValue>;

fn state(vm: &mut Vm) -> Rc<State> {
    if let Some(state) = vm.webassembly.clone().and_then(|state| state.downcast::<State>().ok()) {
        return state;
    }
    let state = Rc::new(State::default());
    vm.webassembly = Some(state.clone());
    state
}

/// `__wasm(what, ...)`, see `wasm.js`.
pub(in crate::js) fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let state = state(vm);
    let what = args.first().map(JsValue::to_js_string).unwrap_or_default();
    let answer = answer(vm, &state, &what, args.get(1..).unwrap_or_default());
    finish(vm, answer)
}

fn finish(vm: &mut Vm, answer: Answer) -> JsValue {
    answer.unwrap_or_else(|error| {
        vm.throw_native(error);
        JsValue::Undefined
    })
}

fn answer(vm: &mut Vm, state: &Rc<State>, what: &str, args: &[JsValue]) -> Answer {
    let arg = |index: usize| args.get(index).unwrap_or(&JsValue::Undefined);
    let number = |index: usize| arg(index).to_number() as u32;
    let limits = |at: usize| Limits { min: number(at), max: (arg(at + 1).to_number() >= 0.0).then(|| number(at + 1)) };
    let too_large = |vm: &Vm| vm.make_range_error("WebAssembly: could not allocate memory");
    Ok(match what {
        "setup" => {
            state.inner.borrow_mut().parts = args.to_vec();
            JsValue::Undefined
        }
        "compile" => match Module::new(&buffer_bytes(arg(0)).unwrap_or_default()) {
            Err(error) => JsValue::String(alloc::format!("{} @+{}", error.message, error.offset).into()),
            Ok(_) if arg(1).to_boolean() => JsValue::Null,
            Ok(module) => {
                let modules = &mut state.inner.borrow_mut().modules;
                modules.push(Rc::new(module));
                JsValue::Number(modules.len() as f64 - 1.0)
            }
        },
        "exports" => {
            let module = module(state, arg(0));
            list(module.exports().iter().map(|export| describe(None, &export.name, export.kind)))
        }
        "imports" => {
            let module = module(state, arg(0));
            list(module.imports().iter().map(|import| describe(Some(&import.module), &import.name, import.kind.kind())))
        }
        "sections" => {
            let module = module(state, arg(0));
            let name = arg(1).to_js_string();
            let sections: Vec<JsValue> = module.custom_sections(&name).map(|bytes| snapshot_buffer(vm, bytes)).collect();
            list(sections.into_iter())
        }
        "instantiate" => {
            let module = module(state, arg(0));
            return start(vm, state, &module, arg(1));
        }
        "memory" => {
            let made = state.store.borrow_mut().add_memory(limits(1)).ok_or_else(|| too_large(vm))?;
            state.show(Extern::Memory(made), arg(0));
            JsValue::Undefined
        }
        "buffer" => state.buffer(vm, state.memory(vm, arg(0))?),
        "growMemory" => {
            let memory = state.memory(vm, arg(0))?;
            let old = state.store.borrow_mut().grow_memory(memory, number(1));
            let old = old.ok_or_else(|| vm.make_range_error("WebAssembly.Memory.grow(): Maximum memory size exceeded"))?;
            state.sync(vm);
            JsValue::Number(old as f64)
        }
        "table" => {
            let element = if arg(3).to_js_string() == "anyfunc" { ValType::FuncRef } else { ValType::ExternRef };
            let value = state.to_slot(vm, element, arg(4))?;
            let made = state.store.borrow_mut().add_table(TableType { element, limits: limits(1) }, value);
            state.show(Extern::Table(made.ok_or_else(|| too_large(vm))?), arg(0));
            JsValue::Undefined
        }
        "length" => JsValue::Number(state.store.borrow().table(state.table(vm, arg(0))?).len() as f64),
        "get" => {
            let table = state.table(vm, arg(0))?;
            let found = state.store.borrow().table(table).get(number(1) as usize).copied();
            let value = found.ok_or_else(|| vm.make_range_error("WebAssembly.Table.get(): invalid address"))?;
            let kind = state.store.borrow().table_type(table).element;
            state.to_script(vm, kind, value)
        }
        "set" | "growTable" => {
            let table = state.table(vm, arg(0))?;
            let kind = state.store.borrow().table_type(table).element;
            let value = if kind == ValType::FuncRef && !arg(3).to_boolean() {
                NULL
            } else {
                state.to_slot(vm, kind, arg(2))?
            };
            let mut store = state.store.borrow_mut();
            if what == "set" {
                let place = store.table_mut(table).get_mut(number(1) as usize);
                *place.ok_or_else(|| vm.make_range_error("WebAssembly.Table.set(): invalid address"))? = value;
                JsValue::Undefined
            } else {
                let old = store.grow_table(table, number(1), value);
                JsValue::Number(old.ok_or_else(|| vm.make_range_error("WebAssembly.Table.grow(): failed to grow table"))? as f64)
            }
        }
        "global" => {
            let name = arg(1).to_js_string();
            let value = [ValType::I32, ValType::I64, ValType::F32, ValType::F64, ValType::ExternRef, ValType::FuncRef]
                .into_iter().find(|kind| kind.name() == name || *kind == ValType::FuncRef && name == "anyfunc")
                .ok_or_else(|| vm.make_type_error("WebAssembly.Global(): property 'value' must be a value type"))?;
            let initial = if arg(4).to_boolean() || value == ValType::ExternRef { state.to_slot(vm, value, arg(3))? } else { NULL };
            let made = state.store.borrow_mut().add_global(GlobalType { value, mutable: arg(2).to_boolean() }, initial);
            state.show(Extern::Global(made), arg(0));
            JsValue::Undefined
        }
        "value" => {
            let global = state.global(vm, arg(0))?;
            let (kind, value) = (state.store.borrow().global_type(global).value, state.store.borrow().global(global));
            state.to_script(vm, kind, value)
        }
        "setValue" => {
            let global = state.global(vm, arg(0))?;
            let kind = state.store.borrow().global_type(global);
            if !kind.mutable {
                return Err(vm.make_type_error("set WebAssembly.Global.value: Can't set the value of an immutable global."));
            }
            let value = state.to_slot(vm, kind.value, arg(1))?;
            state.store.borrow_mut().set_global(global, value);
            JsValue::Undefined
        }
        _ => JsValue::Undefined,
    })
}

fn module(state: &State, handle: &JsValue) -> Rc<Module> {
    state.inner.borrow().modules[handle.to_number() as usize].clone()
}

fn list(items: impl Iterator<Item = JsValue>) -> JsValue {
    JsValue::new_array(items.collect())
}

fn describe(module: Option<&str>, name: &str, kind: ExternKind) -> JsValue {
    let item = JsValue::new_object();
    if let Some(module) = module {
        item.set_property("module".into(), JsValue::String(module.into()));
    }
    item.set_property("name".into(), JsValue::String(name.into()));
    item.set_property("kind".into(), JsValue::String(match kind {
        ExternKind::Function => "function",
        ExternKind::Table => "table",
        ExternKind::Memory => "memory",
        ExternKind::Global => "global",
    }.into()));
    item
}

/// The exception that is on its way, if any.
fn pending(vm: &mut Vm) -> Option<JsValue> {
    vm.pending_exception.take().or_else(|| vm.last_exception.take())
}

fn read(vm: &mut Vm, from: &JsValue, name: &str) -> Answer {
    let value = vm.get_property_invoking_getter(from, name);
    pending(vm).map_or(Ok(value), Err)
}

/// Makes an instance and returns its exports.
fn start(vm: &mut Vm, state: &Rc<State>, module: &Rc<Module>, imports: &JsValue) -> Answer {
    if !module.imports().is_empty() && matches!(imports, JsValue::Undefined | JsValue::Null) {
        return Err(vm.make_type_error("WebAssembly.Instance(): Imports argument must be present and must be an object"));
    }
    let mut given = Vec::with_capacity(module.imports().len());
    for (index, import) in module.imports().iter().enumerate() {
        let place = alloc::format!("WebAssembly.Instance(): Import #{index} \"{}\"", import.module);
        let from = read(vm, imports, &import.module)?;
        if !matches!(from, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
            return Err(vm.make_type_error(&alloc::format!("{place}: module is not an object or function")));
        }
        let value = read(vm, &from, &import.name)?;
        match take_import(vm, state, &import.kind, &value)? {
            Ok(import) => given.push(import),
            Err(why) => return Err(state.error(vm, LINK_ERROR, &alloc::format!("{place} \"{}\": {why}", import.name))),
        }
    }
    let made = instantiate(&state.store, module, &given, &mut Caller { vm: &mut *vm, state });
    state.sync(vm);
    let instance = made.map_err(|error| match &error {
        LinkError::Trap(trap) => state.trapped(vm, *trap),
        LinkError::TooLarge => vm.make_range_error("WebAssembly.Instance(): Out of memory: Cannot allocate Wasm memory for new instance"),
        LinkError::Import(index, why) => {
            let import = &module.imports()[*index];
            let text = alloc::format!(
                "WebAssembly.Instance(): Import #{index} \"{}\" \"{}\": {why}", import.module, import.name,
            );
            state.error(vm, LINK_ERROR, &text)
        }
    })?;
    let mut exports = JsObject::new();
    exports.prototype = None;
    let exports = JsValue::Object(Rc::new(RefCell::new(exports)));
    // The names of functions are their numbers in the module.
    for (export, (name, target)) in module.exports().iter().zip(instance.exports()) {
        let value = match target {
            Extern::Function(at) => state.function(at, Some(export.index)),
            _ => state.shown(target),
        };
        exports.set_property(name.into(), value);
    }
    Ok(exports)
}

/// What a value of the page stands for as an import, or why it does not fit.
fn take_import(
    vm: &mut Vm, state: &State, wanted: &ExternType, value: &JsValue,
) -> Result<Result<Extern, &'static str>, JsValue> {
    Ok(match wanted {
        ExternType::Function(kind) => {
            if !matches!(value, JsValue::Function(_)) {
                return Ok(Err("function import requires a callable"));
            }
            if let Some(own @ Extern::Function(_)) = state.find(value) {
                return Ok(Ok(own));
            }
            let imports = &mut state.inner.borrow_mut().imports;
            imports.push((value.clone(), Rc::new(kind.clone())));
            Ok(Extern::Function(state.store.borrow_mut().add_host_function(kind.clone(), imports.len() as u32 - 1)))
        }
        ExternType::Global(kind) => match state.find(value) {
            Some(own @ Extern::Global(_)) => Ok(own),
            _ => {
                let fits = match value {
                    JsValue::Number(_) => matches!(kind.value, ValType::I32 | ValType::F32 | ValType::F64),
                    JsValue::BigInt(_) => kind.value == ValType::I64,
                    _ => false,
                };
                if kind.mutable {
                    return Ok(Err("imported mutable global must be a WebAssembly.Global object"));
                }
                if !fits && !kind.value.is_ref() {
                    return Ok(Err("global import must be a number, valid Wasm reference, or WebAssembly.Global object"));
                }
                let value = state.to_slot(vm, kind.value, value)?;
                Ok(Extern::Global(state.store.borrow_mut().add_global(*kind, value)))
            }
        },
        ExternType::Memory(_) => match state.find(value) {
            Some(own @ Extern::Memory(_)) => Ok(own),
            _ => Err("memory import must be a WebAssembly.Memory object"),
        },
        ExternType::Table(_) => match state.find(value) {
            Some(own @ Extern::Table(_)) => Ok(own),
            _ => Err("table import requires a WebAssembly.Table"),
        },
    })
}

/// The place of an object in memory. Everything that is looked up this way
/// is kept alive by `shown`.
fn address(value: &JsValue) -> Option<usize> {
    match value {
        JsValue::Object(object) => Some(Rc::as_ptr(object) as *const u8 as usize),
        JsValue::Function(function) => Some(Rc::as_ptr(function) as *const u8 as usize),
        _ => None,
    }
}

fn key(target: Extern) -> (u8, u32) {
    match target {
        Extern::Function(at) => (0, at),
        Extern::Table(at) => (1, at),
        Extern::Memory(at) => (2, at),
        Extern::Global(at) => (3, at),
    }
}

impl State {
    fn show(&self, target: Extern, value: &JsValue) {
        let mut inner = self.inner.borrow_mut();
        if let Some(address) = address(value) {
            inner.known.insert(address, target);
        }
        inner.shown.insert(key(target), value.clone());
    }

    fn find(&self, value: &JsValue) -> Option<Extern> {
        self.inner.borrow().known.get(&address(value)?).copied()
    }

    /// The object for a memory, a table or a variable.
    fn shown(&self, target: Extern) -> JsValue {
        if let Some(value) = self.inner.borrow().shown.get(&key(target)) {
            return value.clone();
        }
        let part = match target {
            Extern::Memory(_) => MEMORY,
            Extern::Table(_) => TABLE,
            _ => GLOBAL,
        };
        let mut object = JsObject::new();
        if let Some(JsValue::Object(prototype)) = self.inner.borrow().parts.get(part) {
            object.prototype = Some(prototype.clone());
        }
        let value = JsValue::Object(Rc::new(RefCell::new(object)));
        self.show(target, &value);
        value
    }

    fn function(&self, at: u32, name: Option<u32>) -> JsValue {
        if let Some(value) = self.inner.borrow().shown.get(&(0, at)) {
            return value.clone();
        }
        let params = self.store.borrow().function_type(at).params.len();
        let value = native_fn_with_length(&name.unwrap_or(at).to_string(), call_export, params);
        if let JsValue::Function(function) = &value {
            function.borrow_mut().bound_args.push(JsValue::Number(at as f64));
        }
        self.show(Extern::Function(at), &value);
        value
    }

    fn memory(&self, vm: &Vm, value: &JsValue) -> Result<u32, JsValue> {
        match self.find(value) {
            Some(Extern::Memory(at)) => Ok(at),
            _ => Err(vm.make_type_error("Receiver is not a WebAssembly.Memory")),
        }
    }

    fn table(&self, vm: &Vm, value: &JsValue) -> Result<u32, JsValue> {
        match self.find(value) {
            Some(Extern::Table(at)) => Ok(at),
            _ => Err(vm.make_type_error("Receiver is not a WebAssembly.Table")),
        }
    }

    fn global(&self, vm: &Vm, value: &JsValue) -> Result<u32, JsValue> {
        match self.find(value) {
            Some(Extern::Global(at)) => Ok(at),
            _ => Err(vm.make_type_error("Receiver is not a WebAssembly.Global")),
        }
    }

    fn buffer(&self, vm: &mut Vm, memory: u32) -> JsValue {
        self.sync(vm);
        if let Some((buffer, _)) = self.inner.borrow().buffers.get(&memory) {
            return buffer.clone();
        }
        let bytes = self.store.borrow().memory(memory).bytes.clone();
        let buffer = linear_memory::buffer(vm, &bytes);
        self.inner.borrow_mut().buffers.insert(memory, (buffer.clone(), bytes));
        buffer
    }

    /// Detaches the buffers of memories that have grown.
    fn sync(&self, vm: &mut Vm) {
        let mut inner = self.inner.borrow_mut();
        let store = self.store.borrow();
        inner.buffers.retain(|memory, (buffer, bytes)| {
            let same = Rc::ptr_eq(bytes, &store.memory(*memory).bytes);
            if !same {
                linear_memory::detach(vm, buffer);
            }
            same
        });
    }

    fn error(&self, vm: &mut Vm, part: usize, message: &str) -> JsValue {
        let constructor = self.inner.borrow().parts.get(part).cloned().unwrap_or(JsValue::Undefined);
        let error = vm.construct_value(&constructor, &[JsValue::String(message.into())], &constructor);
        pending(vm).or(error).unwrap_or(JsValue::Undefined)
    }

    /// The exception for code that did not end properly.
    fn trapped(&self, vm: &mut Vm, trap: Trap) -> JsValue {
        let thrown = self.inner.borrow_mut().thrown.take().filter(|_| trap == Trap::Host);
        match (thrown, trap) {
            (Some(thrown), _) => thrown,
            (None, Trap::StackExhausted) => vm.make_range_error("Maximum call stack size exceeded"),
            (None, trap) => self.error(vm, RUNTIME_ERROR, trap.message()),
        }
    }

    // Values

    fn to_script(&self, _vm: &mut Vm, kind: ValType, value: u64) -> JsValue {
        match kind {
            ValType::I32 => JsValue::Number(value as u32 as i32 as f64),
            ValType::I64 => JsValue::BigInt(JsBigInt::from_i64(value as i64).into()),
            ValType::F32 => JsValue::Number(f32::from_bits(value as u32) as f64),
            ValType::F64 => JsValue::Number(f64::from_bits(value)),
            _ if value == NULL => JsValue::Null,
            ValType::FuncRef => self.function(value as u32 - 1, None),
            ValType::ExternRef => self.inner.borrow().values[value as usize - 1].clone(),
        }
    }

    fn to_slot(&self, vm: &mut Vm, kind: ValType, value: &JsValue) -> Result<u64, JsValue> {
        let slot = match (kind, value) {
            (ValType::I32, JsValue::Number(number)) => return Ok(to_uint32(*number) as u64),
            (ValType::F64, JsValue::Number(number)) => return Ok(number.to_bits()),
            (ValType::F32, JsValue::Number(number)) => return Ok((*number as f32).to_bits() as u64),
            (ValType::I32, _) => to_uint32(to_number_vm(vm, value)) as u64,
            (ValType::F32, _) => (to_number_vm(vm, value) as f32).to_bits() as u64,
            (ValType::F64, _) => to_number_vm(vm, value).to_bits(),
            (ValType::I64, _) => to_bigint(vm, value).map_or(0, |number| {
                let digit = |index: usize| number.digits.get(index).copied().unwrap_or(0) as u64;
                let size = digit(1) << 32 | digit(0);
                if number.negative { size.wrapping_neg() } else { size }
            }),
            (_, JsValue::Null) => NULL,
            (ValType::FuncRef, _) => match self.find(value) {
                Some(Extern::Function(at)) => at as u64 + 1,
                _ => return Err(vm.make_type_error("WebAssembly objects are opaque: function-typed object expected")),
            },
            (ValType::ExternRef, _) => self.hold(value),
        };
        pending(vm).map_or(Ok(slot), Err)
    }

    /// Keeps a value of the page for code.
    fn hold(&self, value: &JsValue) -> u64 {
        let mut inner = self.inner.borrow_mut();
        if inner.free.is_empty() && inner.values.len() >= inner.limit {
            self.sweep(&mut inner);
        }
        let place = match inner.free.pop() {
            Some(place) => {
                inner.values[place as usize] = value.clone();
                place as usize
            }
            None => {
                inner.values.push(value.clone());
                inner.values.len() - 1
            }
        };
        place as u64 + 1
    }

    /// Lets go of the values that no table and no variable holds. While code
    /// runs, any slot can have one.
    fn sweep(&self, inner: &mut Inner) {
        let store = self.store.borrow();
        if !store.is_running() {
            let mut held = alloc::vec![false; inner.values.len()];
            for value in store.external_values() {
                held[value as usize - 1] = true;
            }
            for (place, held) in held.into_iter().enumerate() {
                if !held {
                    inner.values[place] = JsValue::Undefined;
                    inner.free.push(place as u32);
                }
            }
        }
        inner.limit = ((inner.values.len() - inner.free.len()) * 2).max(1024);
    }

    /// Calls a function with values of a script.
    fn call(self: &Rc<Self>, vm: &mut Vm, function: u32, args: &[JsValue]) -> Answer {
        let kind = self.store.borrow().function_type(function).clone();
        let mut slots = Vec::with_capacity(kind.params.len());
        for (index, param) in kind.params.iter().enumerate() {
            slots.push(self.to_slot(vm, *param, args.get(index).unwrap_or(&JsValue::Undefined))?);
        }
        let done = invoke(&self.store, function, &slots, &mut Caller { vm: &mut *vm, state: self });
        self.sync(vm);
        let results = done.map_err(|trap| self.trapped(vm, trap))?;
        Ok(match (&kind.results[..], &results[..]) {
            ([], _) => JsValue::Undefined,
            ([kind], [value]) => self.to_script(vm, *kind, *value),
            (kinds, values) => {
                let values: Vec<JsValue> = kinds.iter().zip(values).map(|(kind, value)| self.to_script(vm, *kind, *value)).collect();
                list(values.into_iter())
            }
        })
    }
}

/// All functions that scripts get. The first argument is their number.
fn call_export(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let state = state(vm);
    let function = args.first().map_or(0, |number| number.to_number() as u32);
    let answer = state.call(vm, function, args.get(1..).unwrap_or_default());
    finish(vm, answer)
}

/// Calls functions of the page for running code.
struct Caller<'a> {
    vm: &'a mut Vm,
    state: &'a Rc<State>,
}

impl Caller<'_> {
    fn call_page(&mut self, id: u32, args: &[u64], results: &mut Vec<u64>) -> Result<(), JsValue> {
        let (state, vm) = (self.state, &mut *self.vm);
        state.sync(vm);
        let (function, kind) = state.inner.borrow().imports[id as usize].clone();
        let args: Vec<JsValue> = kind.params.iter().zip(args).map(|(kind, value)| state.to_script(vm, *kind, *value)).collect();
        let value = vm.call_value(&function, &args, JsValue::Undefined);
        if let Some(error) = pending(vm) {
            return Err(error);
        }
        match &kind.results[..] {
            [] => {}
            [kind] => results.push(state.to_slot(vm, *kind, &value)?),
            kinds => {
                let values = array_from(vm, &[value]);
                if let Some(error) = pending(vm) {
                    return Err(error);
                }
                if values.get_property("length").to_number() as usize != kinds.len() {
                    return Err(vm.make_type_error("multi-return length mismatch"));
                }
                for (index, kind) in kinds.iter().enumerate() {
                    let value = values.get_property(&index.to_string());
                    results.push(state.to_slot(vm, *kind, &value)?);
                }
            }
        }
        Ok(())
    }
}

impl Host for Caller<'_> {
    fn call(&mut self, id: u32, args: &[u64], results: &mut Vec<u64>) -> Result<(), Trap> {
        self.call_page(id, args, results).map_err(|error| {
            self.state.inner.borrow_mut().thrown = Some(error);
            Trap::Host
        })
    }

    fn tick(&mut self) -> Result<(), Trap> {
        if self.vm.charge(TICK) { Ok(()) } else { Err(Trap::Host) }
    }
}
