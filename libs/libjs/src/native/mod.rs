// SPDX-License-Identifier: MIT
//! Machine code for functions that run often.
//!
//! `compile` translates the bytecode of a whole function ahead of its next
//! run. The code works on the same operand stack and local variables as the
//! interpreter. Whatever it does not handle ends it before that instruction
//! with everything in place, so the interpreter can continue there and return
//! to machine code at the next block.
//!
//! Calls and returns exchange the frame and go on in the code of the other
//! function. The machine stack does not grow with them.

mod compile;
mod leaf;
use libmachine::{asm, memory};
mod site;

use crate::bytecode::Chunk;
use crate::table::{Offsets, Table};
use crate::text::JsStr;
use crate::value::{elements, CapturedCell, Elements, JsArray, JsObject, JsValue, Property};
use crate::vm::fast::computed_member;
use crate::vm::lookup::Protos;
use crate::vm::{fusion, iterators, operands, quick, LocalSlot, RealmAllocations, TypeNames, Vm};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, OnceCell, RefCell};
pub use memory::Arena;
use site::{Site, SITE_DISTANCE, SITE_SEEN, SITE_SLOT};

/// Runs of a function, or of one of its loops, before it is translated. A
/// run also begins behind each call the function makes, so pages reach this
/// quickly. Translating thousands of functions costs more than it saves.
pub(crate) const WARM: u32 = 160;

#[derive(Clone, Copy, Default, PartialEq)]
enum State {
    #[default]
    Cold,
    /// Translated. The code waits for others to be made executable with it.
    Waiting,
    Ready,
    /// Stays interpreted.
    Never,
}

/// Kept with the bytecode of a function.
#[derive(Default)]
pub struct Slot {
    heat: Cell<u32>,
    state: Cell<State>,
    code: OnceCell<Option<Box<Native>>>,
    /// For calls, set once the code can be used.
    begin: Cell<After>,
    /// Where `+` met a text before the translation. Machine code expects
    /// numbers everywhere else.
    texts: RefCell<Vec<u32>>,
    leaf: leaf::Leaf,
}

impl Clone for Slot {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl core::fmt::Debug for Slot {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Slot({})", self.heat.get())
    }
}

/// Where a frame goes on in its machine code.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct After {
    /// Address of the code for the instruction `ip`, or zero.
    at: usize,
    ip: usize,
    /// See `Native::depth`.
    depth: usize,
}

impl Slot {
    #[inline(always)]
    pub(crate) fn ready(&self) -> Option<&Native> {
        if self.state.get() != State::Ready {
            return None;
        }
        self.code.get()?.as_deref()
    }

    /// Tell that the operator at `pc` was used on a text.
    #[inline]
    pub(crate) fn note_text(&self, pc: usize) {
        if self.state.get() == State::Cold {
            let mut texts = self.texts.borrow_mut();
            if !texts.contains(&(pc as u32)) {
                texts.push(pc as u32);
            }
        }
    }

    fn met_text(&self, pc: usize) -> bool {
        self.texts.borrow().contains(&(pc as u32))
    }

    /// Count one run. True if `prepare` has something to do.
    #[inline(always)]
    pub(crate) fn warm_up(&self, enough: u32) -> bool {
        let heat = self.heat.get();
        self.heat.set(heat.saturating_add(1));
        heat >= enough && matches!(self.state.get(), State::Cold | State::Waiting)
    }
}

/// Report now and then which instructions end machine code.
#[cfg(feature = "exit-profile")]
pub(crate) fn count_exit(op: Option<&crate::bytecode::Op>, detail: impl FnOnce() -> alloc::string::String) {
    use alloc::{collections::BTreeMap, string::String};
    static EXITS: std::sync::Mutex<(u64, BTreeMap<String, u64>)> = std::sync::Mutex::new((0, BTreeMap::new()));
    let name = alloc::format!("{op:?}");
    let name = String::from(name.trim_start_matches("Some(").split(['(', ' ', ')']).next().unwrap_or(""));
    let name = match op {
        Some(crate::bytecode::Op::Call(_) | crate::bytecode::Op::CallMethod(_) | crate::bytecode::Op::Return) => name,
        _ => name + ":" + &detail(),
    };
    let mut exits = EXITS.lock().unwrap();
    exits.0 += 1;
    *exits.1.entry(name).or_insert(0) += 1;
    if exits.0 % 100_000 == 0 {
        let mut all: Vec<_> = exits.1.iter().collect();
        all.sort_by_key(|(_, count)| core::cmp::Reverse(**count));
        for (name, count) in all.into_iter().take(30) {
            std::eprintln!("exit {count:>9} {name}");
        }
        std::eprintln!("exit ---");
    }
}

/// Runs that waiting functions may spend in the interpreter in all before
/// their code is made executable. That call costs as much as a few hundred
/// short runs, because every processor has to take notice.
const PATIENCE: u32 = 256;

/// Translate the function, or see whether its code can be used by now.
#[cold]
pub(crate) fn prepare(chunk: &Chunk, arena: &mut Arena, enough: u32) {
    let slot = &chunk.native;
    let code = slot.code.get_or_init(|| {
        let layout = Layout::probe()?;
        compile::compile(chunk, &layout, arena, false).map(Box::new)
    });
    let patience = enough.saturating_mul(6).min(PATIENCE);
    let state = match code {
        None => State::Never,
        Some(native) => match arena.request(&native.code, patience) {
            Some(true) => {
                if let Some(&offset) = native.resume.get(chunk.call_entry).filter(|&&at| at != 0) {
                    let at = native.code.start as usize + offset as usize;
                    slot.begin.set(After { at, ip: chunk.call_entry, depth: native.depth });
                }
                State::Ready
            }
            Some(false) => State::Waiting,
            None => State::Never,
        },
    };
    let settled = state == State::Waiting || slot.prepare_leaf(chunk, arena, patience);
    slot.state.set(if settled { state } else { State::Waiting });
}

/// What the machine code reads from its caller and leaves there.
#[repr(C)]
pub(crate) struct Context<'a> {
    /// End of the operand stack.
    pub sp: *mut JsValue,
    pub locals: *mut LocalSlot,
    /// Instructions until the engine wants to look for cancellation.
    pub left: u64,
    pub cells: *const Rc<CapturedCell>,
    /// Where the operands of this function begin.
    pub base: *mut JsValue,
    /// No loop starts another round above this.
    pub limit: *mut JsValue,
    /// Null if `this` stands for the global object.
    pub this: *const JsValue,
    pub protos: &'a Protos<'a>,
    pub globals: &'a Rc<RefCell<JsObject>>,
    /// See `Vm::window`. Null if it is not known.
    pub window: *const u8,
    /// A replaced value until it is released.
    pub old: [u64; 2],
    pub type_names: &'a TypeNames,
    pub realm: *mut Option<RealmAllocations>,
    /// Owns everything above.
    pub vm: *mut Vm,
    pub switched: Switched,
    /// Who called the function that runs without a frame.
    pub caller: leaf::Caller,
}

pub(crate) use leaf::enter as enter_leaf;
pub(crate) const NO_CALLER: leaf::Caller = leaf::Caller::NONE;

/// Whether the context still describes the frame it was made for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Switched {
    No,
    /// Another frame, or the same one after a call. The code tells where to
    /// continue in it.
    Yes,
    /// The frame itself knows where to continue.
    Stopped,
}

pub(crate) struct Native {
    code: memory::Code,
    /// Offset of each instruction that can be entered, or zero.
    entries: Vec<u32>,
    /// The same for returning calls, which also enter short blocks.
    resume: Vec<u32>,
    /// Operands one pass may add.
    pub depth: usize,
    _sites: Vec<Site>,
}

impl Native {
    #[inline(always)]
    pub fn entry(&self, pc: usize) -> Option<u32> {
        self.entries.get(pc).copied().filter(|&at| at != 0)
    }

    /// Run from the entry and return the instruction to continue with.
    ///
    /// # Safety
    /// The context must describe a frame of the function this belongs to,
    /// with room for `depth` operands between `limit` and the capacity.
    #[inline(always)]
    pub unsafe fn run(&self, entry: u32, context: &mut Context) -> usize {
        let start = self.code.start;
        let enter: unsafe extern "sysv64" fn(*mut Context, *const u8) -> u32 = core::mem::transmute(start);
        enter(context, start.add(entry as usize)) as usize
    }
}

/// Facts about the representation that Rust does not promise. They are
/// checked once per function. A surprise only means that nothing is compiled.
pub(super) struct Layout {
    /// Tag of a local variable that is shared with inner functions.
    cell_tag: i8,
    /// From the start of a shared variable's allocation to its value.
    cell_value: i32,
    /// From the address in an owner to the number of owners.
    owners: i32,
    /// From an object's allocation to its fields.
    object: i32,
    table: Offsets,
    /// From an array's allocation to its fields.
    array: i32,
    elements: elements::Offsets,
}

pub(super) const EMPTY: i32 = 0;
pub(super) const UNDEFINED: i32 = 1;
pub(super) const NULL: i32 = 2;
pub(super) const BOOL: i32 = 3;
pub(super) const NUMBER: i32 = 4;
pub(super) const STRING: i32 = 5;
pub(super) const OBJECT: i32 = 6;
pub(super) const ARRAY: i32 = 7;
pub(super) const FUNCTION: i32 = 8;
pub(super) const BIGINT: i32 = 9;

/// How a value refers to its object, or null for anything else.
#[inline(always)]
pub(crate) fn address(value: &JsValue) -> *const u8 {
    if matches!(value, JsValue::Object(_)) { words(value)[1] as *const u8 } else { core::ptr::null() }
}

#[inline(always)]
fn words<T>(value: &T) -> [u64; 2] {
    assert!(size_of::<T>() == 16 && align_of::<T>() == 8);
    // SAFETY: callers pass values whose sixteen bytes are initialized.
    unsafe { core::ptr::read(value as *const T as *const [u64; 2]) }
}

impl Layout {
    fn probe() -> Option<Self> {
        if size_of::<LocalSlot>() != 16 || size_of::<JsStr>() != 8 || size_of::<Rc<CapturedCell>>() != 8 {
            return None;
        }
        let number = JsValue::Number(1.5);
        let text = JsValue::String(JsStr::new(alloc::string::String::from("layout probe")));
        let direct = LocalSlot::Direct(JsValue::Number(1.5));
        if words(&number) != [NUMBER as u64, 1.5f64.to_bits()] || words(&direct) != words(&number) {
            return None;
        }
        // An owner points to the shared value or to the counters in front of
        // it, depending on the version of the standard library.
        let JsValue::Object(shared) = JsValue::new_object() else { return None };
        let behind = shared.as_ptr() as usize;
        let object = JsValue::Object(shared);
        let start = words(&object)[1] as usize;
        let candidates: &[i32] = if start < behind { &[0] } else { &[-16, -8] };
        let count = |value: &JsValue, at: i32| {
            // SAFETY: both counters belong to the live allocation.
            unsafe { (words(value)[1] as *const u8).offset(at as isize).cast::<usize>().read() }
        };
        let counts = |value: &JsValue, at: i32| {
            let one = count(value, at);
            let second = value.clone();
            let two = count(value, at);
            drop(second);
            (one, two, count(value, at)) == (1, 2, 1)
        };
        let owners = *candidates.iter().find(|&&at| counts(&object, at) && counts(&text, at))?;
        if words(&text)[0] != STRING as u64 || words(&object)[0] != OBJECT as u64 {
            return None;
        }
        let cell = Rc::new(CapturedCell::new(JsValue::Number(2.5)));
        let value = {
            let value = cell.borrow();
            &*value as *const JsValue as usize
        };
        let slot = LocalSlot::Cell(cell);
        let [cell_tag, start] = words(&slot);
        let cell_value = i32::try_from(value.checked_sub(start as usize)?).ok()?;
        let cell_tag = i8::try_from(cell_tag as i64).ok().filter(|&tag| tag < 0 || i32::from(tag) > BIGINT)?;
        let table = Table::offsets(|| Property::data(JsValue::Undefined))?;
        let object = i32::try_from(behind.checked_sub(words(&object)[1] as usize)?).ok()?;
        let shared = Rc::new(RefCell::new(JsArray::new()));
        let behind = shared.as_ptr() as usize;
        let array = JsValue::Array(shared);
        if words(&array)[0] != ARRAY as u64 || !counts(&array, owners) {
            return None;
        }
        let array = i32::try_from(behind.checked_sub(words(&array)[1] as usize)?).ok()?;
        let elements = Elements::offsets()?;
        (cell_value < 256 && size_of::<Option<JsValue>>() == 16)
            .then_some(Self { cell_tag, cell_value, owners, object, table, array, elements })
    }
}

/// Values that fit on the stack besides those of the function itself. Calls
/// without a frame live there.
pub(crate) const SPACE: usize = 256;

/// Answers of `call_script` and `return_script` in place of an address.
const REFUSED: usize = 0;
const STOPPED: usize = 1;

/// Describe the current frame in the context. Returns where its machine code
/// continues, or `STOPPED` if the interpreter has to.
unsafe fn resume(context: *mut Context) -> usize {
    let context = &mut *context;
    let vm = &mut *context.vm;
    context.switched = Switched::Stopped;
    let stop = |context: &mut Context, vm: &mut Vm| {
        context.sp = vm.stack.as_mut_ptr().add(vm.stack.len());
        STOPPED
    };
    if vm.stopped() {
        return stop(context, vm);
    }
    let Some(frame) = vm.frames.last_mut() else { return stop(context, vm) };
    if !frame.with_scopes.is_empty() {
        return stop(context, vm);
    }
    // Mostly the frame itself or its function tells, which are at hand.
    let known = |after: &After| after.at != 0 && after.ip == frame.ip;
    let begin = frame.chunk.native.begin.get();
    let After { at, depth, .. } = if known(&frame.after) {
        frame.after
    } else if known(&begin) {
        begin
    } else {
        let Some(native) = frame.chunk.native.ready() else { return stop(context, vm) };
        let Some(&offset) = native.resume.get(frame.ip).filter(|&&at| at != 0) else { return stop(context, vm) };
        After { at: native.code.start as usize + offset as usize, ip: frame.ip, depth: native.depth }
    };
    vm.stack.reserve(depth + SPACE);
    let start = vm.stack.as_mut_ptr();
    if vm.stack.len() < frame.stack_base {
        return stop(context, vm);
    }
    context.sp = start.add(vm.stack.len());
    context.base = start.add(frame.stack_base);
    context.limit = start.add(vm.stack.capacity() - depth);
    context.locals = frame.locals.as_mut_ptr();
    context.cells = frame.upvalue_cells.as_ptr();
    context.this = if frame.uses_global_this() { core::ptr::null() } else { &frame.this_val };
    context.window = address(&vm.window);
    context.switched = Switched::Yes;
    at
}

/// Call the function on the operand stack, script or not. `method` tells
/// that a receiver lies below it, `next` where the caller continues, `at`
/// the machine code for that.
unsafe extern "sysv64" fn call_script(
    context: *mut Context, count: usize, method: u32, next: usize, at: usize, room: usize,
) -> usize {
    if let Some(begin) = leaf::enter(&mut *context, count, method, next, at, room) {
        return begin;
    }
    if let Some(begin) = enter(&mut *context, count, method, next, at, room) {
        return begin;
    }
    let first = (*context).sp.sub(count);
    let callee = first.sub(1);
    let receiver = if method != 0 { &*callee.sub(1) } else { &JsValue::Undefined };
    if let Some(value) = quick::answer(&*(*context).vm, &*callee, receiver, core::slice::from_raw_parts(first, count)) {
        if method == 0 {
            (*(*context).vm).current_this = JsValue::Undefined;
        }
        return finish_quick(&mut *context, callee.sub(method as usize), value, next, at);
    }
    if method != 0 && quick::is_call(&*callee) && quick::is_plain_script(receiver) {
        // `f.call(self, …)` becomes `self.f(…)`: the receiver takes its place
        // below the function, and the arguments move down.
        let function = receiver as *const JsValue as *mut JsValue;
        drop(callee.read());
        callee.write(function.read());
        if count == 0 {
            function.write(JsValue::Undefined);
            return call_script(context, 0, method, next, at, room);
        }
        function.write(first.read());
        core::ptr::copy(first.add(1), first, count - 1);
        (*context).sp = (*context).sp.sub(1);
        return call_script(context, count - 1, method, next, at, room);
    }
    call_with_frame(context, count, method, next, at, room)
}

/// Begin a script function whose machine code is ready in a frame of its own.
/// None if nothing was done.
///
/// # Safety
/// As for `call_script`.
#[inline(always)]
unsafe fn enter(
    context: &mut Context, count: usize, method: u32, next: usize, at: usize, room: usize,
) -> Option<usize> {
    let vm = &mut *context.vm;
    let JsValue::Function(function) = &*context.sp.sub(count + 1) else { return None };
    let begin = {
        let function = function.borrow();
        let crate::value::FnKind::Bytecode(chunk) = &function.kind else { return None };
        let begin = chunk.native.begin.get();
        if begin.at == 0 || chunk.call_entry == 0 || chunk.is_generator || chunk.is_class_constructor
            || !function.bound_args.is_empty() || !function.with_scopes.is_empty()
            || vm.frames.len() >= Vm::MAX_CALL_DEPTH
        {
            return None;
        }
        begin
    };
    vm.stack.set_len(context.sp.offset_from(vm.stack.as_ptr()) as usize);
    let caller = vm.frames.last_mut()?;
    caller.ip = next;
    caller.after = After { at, ip: next, depth: room };
    vm.push_script_frame(vm.stack.len() - count - 1, method != 0, None);
    vm.stack.reserve(begin.depth + SPACE);
    let frame = vm.frames.last_mut()?;
    // The operands of the new function begin where the stack ends now.
    let start = vm.stack.as_mut_ptr();
    context.sp = start.add(vm.stack.len());
    context.base = context.sp;
    context.limit = start.add(vm.stack.capacity() - begin.depth);
    context.locals = frame.locals.as_mut_ptr();
    context.cells = frame.upvalue_cells.as_ptr();
    context.this = if frame.uses_global_this() { core::ptr::null() } else { &frame.this_val };
    context.window = address(&vm.window);
    context.switched = Switched::Yes;
    Some(begin.at)
}

/// The value takes the place of the call that began at `bottom`.
unsafe fn finish_quick(context: &mut Context, bottom: *mut JsValue, value: JsValue, next: usize, at: usize) -> usize {
    leaf::release(bottom, context.sp);
    bottom.write(value);
    context.sp = bottom.add(1);
    let vm = &mut *context.vm;
    vm.last_exception = None;
    vm.control_flow_restored = false;
    if at == 0 {
        vm.frames.last_mut().unwrap().ip = next;
        context.switched = Switched::Stopped;
        return STOPPED;
    }
    at
}

unsafe fn call_with_frame(
    context: *mut Context, count: usize, method: u32, next: usize, at: usize, room: usize,
) -> usize {
    {
        let vm = &mut *(*context).vm;
        vm.stack.set_len((*context).sp.offset_from(vm.stack.as_ptr()) as usize);
        let depth = vm.frames.len();
        let caller = &mut vm.frames[depth - 1];
        caller.ip = next;
        caller.after = After { at, ip: next, depth: room };
        let callee = vm.stack.len() - count - 1;
        if !vm.enter_stack_call(callee, method != 0) && !(method != 0 && vm.call_simple_builtin(callee)) {
            // An exception may remove the frame whose code this returns to.
            let chunk = vm.frames[depth - 1].chunk.clone();
            if method != 0 {
                vm.call_method(count);
            } else {
                vm.call_function(count);
            }
            vm.left_code = Some(chunk);
        }
    }
    resume(context)
}

/// `new` for the function on the operand stack. Otherwise like `call_script`.
unsafe extern "sysv64" fn new_script(
    context: *mut Context, count: usize, _method: u32, next: usize, at: usize, room: usize,
) -> usize {
    {
        let vm = &mut *(*context).vm;
        vm.stack.set_len((*context).sp.offset_from(vm.stack.as_ptr()) as usize);
        let caller = vm.frames.last_mut().unwrap();
        caller.ip = next;
        caller.after = After { at, ip: next, depth: room };
        // An exception may remove the frame whose code this returns to.
        let chunk = caller.chunk.clone();
        vm.new_object(count);
        vm.left_code = Some(chunk);
    }
    resume(context)
}

/// Leave the frame with the value on the operand stack, unless that takes
/// more than an ordinary function needs.
unsafe extern "sysv64" fn return_script(context: *mut Context) -> usize {
    {
        let vm = &mut *(*context).vm;
        vm.stack.set_len((*context).sp.offset_from(vm.stack.as_ptr()) as usize);
        if !vm.leave_frame() {
            return REFUSED;
        }
    }
    resume(context)
}

// Called by machine code. All pointers come from `Context` and are valid for
// the call. None of the functions below runs script or moves the operand stack.

unsafe extern "sysv64" fn drop_value(value: *mut JsValue) {
    core::ptr::drop_in_place(value);
}

unsafe extern "sysv64" fn truthy(value: *const JsValue) -> u32 {
    (*value).to_boolean() as u32
}

unsafe extern "sysv64" fn truthy_take(value: *mut JsValue) -> u32 {
    value.read().to_boolean() as u32
}

/// Write the property to `out`, which holds no value yet.
unsafe extern "sysv64" fn get_named(context: *const Context, receiver: *const JsValue, site: *const Site, out: *mut JsValue) -> u32 {
    match (*site).read((*context).protos, &*receiver, &mut (*(*context).vm).getter) {
        Some(value) => {
            out.write(value);
            1
        }
        None => 0,
    }
}

/// Replace the receiver by its property.
unsafe extern "sysv64" fn get_named_top(context: *const Context, receiver: *mut JsValue, site: *const Site) -> u32 {
    match (*site).read((*context).protos, &*receiver, &mut (*(*context).vm).getter) {
        Some(value) => {
            *receiver = value;
            1
        }
        None => 0,
    }
}

unsafe extern "sysv64" fn get_index(context: *const Context, receiver: *const JsValue, key: *const JsValue, out: *mut JsValue) -> u32 {
    match computed_member((*context).protos, &*receiver, &*key) {
        Some(value) => {
            out.write(value);
            1
        }
        None => 0,
    }
}

/// Replace the receiver by the element.
unsafe extern "sysv64" fn get_index_of(context: *const Context, receiver: *mut JsValue, key: *const JsValue) -> u32 {
    match computed_member((*context).protos, &*receiver, &*key) {
        Some(value) => {
            *receiver = value;
            1
        }
        None => 0,
    }
}

/// Replace receiver and key by the element.
unsafe extern "sysv64" fn get_index_top(context: *const Context, operands: *mut JsValue) -> u32 {
    match computed_member((*context).protos, &*operands, &*operands.add(1)) {
        Some(value) => {
            core::ptr::drop_in_place(operands.add(1));
            *operands = value;
            1
        }
        None => 0,
    }
}

/// Operands are receiver and value. Only the value stays, if `keep` is set.
unsafe extern "sysv64" fn set_named(operands: *mut JsValue, site: *const Site, keep: u32) -> u32 {
    let JsValue::Object(object) = &*operands else { return 0 };
    let value = &mut *operands.add(1);
    let done = if keep != 0 {
        (*site).store(object, &mut value.clone())
    } else {
        (*site).store(object, value)
    };
    if done {
        let value = operands.add(1).read();
        *operands = value;
        if keep == 0 {
            core::ptr::drop_in_place(operands);
        }
    }
    done as u32
}

/// Operands are receiver, key and value.
unsafe extern "sysv64" fn set_index(context: *const Context, operands: *mut JsValue, keep: u32) -> u32 {
    if let (JsValue::Object(object), JsValue::String(name)) = (&*operands, &*operands.add(1)) {
        let mut value = (*operands.add(2)).clone();
        if !fusion::store_computed(object, name, &mut value) {
            return 0;
        }
        core::ptr::drop_in_place(operands.add(1));
        if keep != 0 {
            *operands = operands.add(2).read();
        } else {
            core::ptr::drop_in_place(operands.add(2));
            core::ptr::drop_in_place(operands);
        }
        return 1;
    }
    let Some(index) = Vm::numeric_array_index(&*operands.add(1)) else { return 0 };
    let array = match &*operands {
        JsValue::Array(array) => array,
        JsValue::Object(object) => {
            if !crate::vm::native_typed_array::store_number(&object.borrow(), index, &*operands.add(2)) {
                return 0;
            }
            // Key and value are numbers.
            if keep != 0 {
                *operands = operands.add(2).read();
            } else {
                core::ptr::drop_in_place(operands);
            }
            return 1;
        }
        _ => return 0,
    };
    let old;
    {
        let mut array = array.borrow_mut();
        if !(*context).protos.plain_array(&array) {
            return 0;
        }
        let value = operands.add(2).read();
        old = keep != 0;
        if old {
            array.set(index, value.clone());
            operands.add(2).write(value);
        } else {
            array.set(index, value);
        }
    }
    if old {
        *operands = operands.add(2).read();
    } else {
        core::ptr::drop_in_place(operands);
    }
    1
}

unsafe extern "sysv64" fn load_global(context: *mut Context, site: *const Site, out: *mut JsValue) -> u32 {
    match (*site).global((*context).globals) {
        Some(value) => {
            if (*context).window.is_null() {
                if let Some(window) = (*site).window((*context).globals) {
                    let known = &mut (*(*context).vm).window;
                    *known = window;
                    (*context).window = address(known);
                }
            }
            out.write(value);
            1
        }
        None => 0,
    }
}

/// `mode`: 1 keeps the value on the stack, 2 permits an uninitialized target.
unsafe extern "sysv64" fn store_cell(cell: *const Rc<CapturedCell>, value: *mut JsValue, mode: u32) -> u32 {
    let cell = &*cell;
    if mode & 2 == 0 && matches!(*cell.borrow(), JsValue::Empty) {
        return 0;
    }
    let value = if mode & 1 != 0 { (*value).clone() } else { value.read() };
    *cell.borrow_mut() = value;
    1
}

/// Give a block-scoped variable a cell of its own if a closure still holds
/// the previous one. `reset` leaves it uninitialized.
unsafe extern "sysv64" fn renew_cell(cell: *mut Rc<CapturedCell>, reset: u32) {
    let cell = &mut *cell;
    if Rc::strong_count(cell) > 1 {
        let value = if reset != 0 { JsValue::Empty } else { cell.borrow().clone() };
        *cell = Rc::new(CapturedCell::new(value));
    } else if reset != 0 {
        *cell.borrow_mut() = JsValue::Empty;
    }
}

/// Add to a number and write the old or the new one to `out`.
unsafe extern "sysv64" fn update_cell(cell: *const Rc<CapturedCell>, out: *mut JsValue, increment: u32, postfix: u32) -> u32 {
    let old = match &*(*cell).borrow() {
        JsValue::Number(old) => *old,
        _ => return 0,
    };
    let new = if increment != 0 { old + 1.0 } else { old - 1.0 };
    *(*cell).borrow_mut() = JsValue::Number(new);
    out.write(JsValue::Number(if postfix != 0 { old } else { new }));
    1
}

/// Replace the values of an object literal, which end at `end`, by the object.
unsafe extern "sysv64" fn new_literal(context: *mut Context, end: *mut JsValue, names: *const JsStr, count: usize) {
    let start = end.sub(count);
    let values = (0..count).map(|at| start.add(at).read());
    let names = core::slice::from_raw_parts(names, count);
    let object = Vm::literal_object((*context).protos.object, &mut *(*context).realm, names, values);
    start.write(object);
}

/// Replace the elements of an array literal, which end at `end`, by the array.
unsafe extern "sysv64" fn new_array(context: *mut Context, end: *mut JsValue, count: usize) {
    let start = end.sub(count);
    let mut values = Vec::with_capacity(count);
    core::ptr::copy_nonoverlapping(start, values.as_mut_ptr(), count);
    values.set_len(count);
    start.write(Vm::literal_array(&mut *(*context).realm, values));
}

unsafe extern "sysv64" fn new_object(context: *mut Context, out: *mut JsValue) {
    out.write(Vm::plain_object((*context).protos.object, &mut *(*context).realm));
}

/// Only for code with a frame of its own.
unsafe extern "sysv64" fn new_closure(context: *mut Context, out: *mut JsValue, index: usize) {
    let vm = &mut *(*context).vm;
    let frame = vm.frames.len() - 1;
    out.write(vm.new_closure(frame, index as u32));
}

/// The running function, for code with a frame of its own.
unsafe extern "sysv64" fn own_function(context: *mut Context, out: *mut JsValue) {
    out.write((*(*context).vm).frames.last().unwrap().own_function());
}

/// Push the next key of a `for`-`in` loop and whether there was one.
unsafe extern "sysv64" fn next_key(end: *mut JsValue) {
    let key = crate::vm::fast::next_key(&*end.sub(1));
    end.add(1).write(JsValue::Bool(key.is_some()));
    end.write(key.unwrap_or(JsValue::Undefined));
}

/// Replace a value by the name of its type.
unsafe extern "sysv64" fn type_name(context: *const Context, value: *mut JsValue) {
    let name = (*context).type_names.of(&*value);
    *value = JsValue::String(name);
}

/// `+` for two numbers, or for texts where no conversion can run script.
unsafe extern "sysv64" fn join(operands: *mut JsValue) -> u32 {
    let result = match (&*operands, &*operands.add(1)) {
        (JsValue::Number(a), JsValue::Number(b)) => JsValue::Number(a + b),
        (a, b) if operands::can_join(a, b) => operands::join(operands.read(), operands.add(1).read()),
        _ => return 0,
    };
    operands.write(result);
    1
}

/// Replace a text by its number.
unsafe extern "sysv64" fn to_number(value: *mut JsValue) -> u32 {
    let Some(number) = operands::plain_number(&*value) else { return 0 };
    *value = JsValue::Number(number);
    1
}

/// Replace two operands by whether the left one is an instance of the right.
unsafe extern "sysv64" fn instance_of(context: *const Context, operands: *mut JsValue) -> u32 {
    let Some(answer) = (*(*context).vm).plain_instance_of(&*operands, &*operands.add(1)) else { return 0 };
    core::ptr::drop_in_place(operands.add(1));
    *operands = JsValue::Bool(answer);
    1
}

/// Put the next value of the iterator and whether there is one above it.
unsafe extern "sysv64" fn next_value(end: *mut JsValue) -> u32 {
    let Some((value, more)) = iterators::next_plain(&*end.sub(1)) else { return 0 };
    end.write(value);
    end.add(1).write(JsValue::Bool(more));
    1
}

/// Exceptions from here on continue at `catch`.
unsafe extern "sysv64" fn enter_try(context: *const Context, end: *const JsValue, catch: usize) {
    let vm = &mut *(*context).vm;
    vm.enter_try(end.offset_from(vm.stack.as_ptr()) as usize, catch);
}

unsafe extern "sysv64" fn leave_try(context: *const Context) {
    (*(*context).vm).leave_try();
}

/// Compare two values. Answers 2 if that needs conversions.
unsafe extern "sysv64" fn equal(a: *const JsValue, b: *const JsValue, strict: u32) -> u32 {
    let (a, b) = (&*a, &*b);
    let result = if strict != 0 {
        a.strict_eq(b)
    } else {
        match crate::vm::fast::plain_equality(a, b) {
            Some(equal) => equal,
            None => return 2,
        }
    };
    result as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_translated_and_agree_with_the_interpreter() {
        let number = JsValue::Number(1.5);
        assert_eq!(words(&number), [NUMBER as u64, 1.5f64.to_bits()]);
        assert_eq!(words(&LocalSlot::Direct(JsValue::Number(1.5))), words(&number));
        let layout = Layout::probe().expect("representation");
        let mut chunk = Chunk::new();
        chunk.constants.push(crate::bytecode::Constant::Number(2.0));
        for _ in 0..3 {
            chunk.code.extend([crate::bytecode::Op::LoadConst(0), crate::bytecode::Op::LoadConst(0), crate::bytecode::Op::Mul, crate::bytecode::Op::Pop]);
        }
        assert!(compile::compile(&chunk, &layout, &mut Arena::default(), false).is_some());
    }

    #[test]
    fn unusual_values_give_the_same_results() {
        let source = r#"
            function run(f, args) {
                var out = [];
                for (var k = 0; k < 3; k++) for (var i = 0; i < args.length; i++) for (var j = 0; j < args.length; j++) {
                    try { var r = f(args[i], args[j]); out.push(Object.is(r, -0) ? "-0" : typeof r + ":" + String(r)); }
                    catch (e) { out.push(e.name); }
                }
                return out.join();
            }
            var values = [0, -0, 1, -1.5, NaN, Infinity, -Infinity, 4294967296.5, -2147483649, 1e300, "7", "", "x", true, null, undefined];
            var all = [
                (a, b) => a + b, (a, b) => a - b, (a, b) => a * b, (a, b) => a / b, (a, b) => a % b,
                (a, b) => a | b, (a, b) => a & b, (a, b) => a ^ b, (a, b) => a << b, (a, b) => a >> b, (a, b) => a >>> b,
                (a, b) => a < b, (a, b) => a <= b, (a, b) => a > b, (a, b) => a >= b,
                (a, b) => a == b, (a, b) => a != b, (a, b) => a === b, (a, b) => a !== b,
                (a, b) => a && b, (a, b) => a || b, (a, b) => a ?? b, (a, b) => -a, (a, b) => ~a, (a, b) => !a,
                (a, b) => { if (a < b) return 1; else if (!(a >= b)) return 2; return 3; },
                (a, b) => { var n = a; n++; return n; }, (a, b) => { var n = a; return n-- + typeof b; },
                (a, b) => { var s = 0; for (var i = 0; i < 50; i++) { s += a; s = s * 0.5; } return s; },
                (a, b) => { var l = [a, b, 3], s = ""; for (var i = -1; i < 5; i++) s += l[i]; return s; },
                (a, b) => { var o = { a, b }; o.a = o.b; o.c = a; return "" + o.a + o.b + o.c + o.d; },
                (a, b) => { var fs = []; for (let i = 0; i < 3; i++) { let k = i; fs.push(() => k++ + i); } return fs.map(f => f() + f()).join("/"); },
                (a, b) => { var r = 0; for (var i = 0; i < 9; i++) { if (i == 4) r += later; let later = i; } return r; },
                (a, b) => a.length, (a, b) => { a.x = 1; return a.x; },
                (a, b) => { var o = { n: b }, r = [o.n++, ++o.n, o.n--, --o.n]; r[1]++; r[r.n = 2]--; return r.join() + o.n; },
                (a, b) => { var n = b, f = () => n++, s = 0; for (var i = 0; i < 5; i++) s += f() + ++n; return [s, n, n--, i++ + i].join(); },
                (a, b) => { var x = a, y = [b], i = 0; y[i++]++; return [x++, x, ++x, x-- + y[0]++, y[0], i].join(); },
                (a, b) => { var s = ""; for (var i = 0; i < 3; i++) { let t, u = i ? a : [b]; s += t + u; t = u; const v = { t }; s += v.t; } return s; },
                (a, b) => +a, (a, b) => { var o = { valueOf() { return a } }; return [+o, +[b]].join(); },
                (a, b) => { var o = {}, p = [a], f = () => o; return [o == p, o == f(), p == p, p != o, o != null, null == p, f == o].join(); },
                (a, b) => { var o = { x: a, y: b, 3: a }, s = ""; for (var k in o) { s += k + o[k]; if (k == "x") delete o.y; } return s; },
                (a, b) => { var s = "", o = [a, b, a]; for (var k in o) for (let m in { p: 1, q: 2 }) { if (m == "q") continue; s += k + m; } return s; },
                (a, b) => { var t = "text" + a, f = () => t; return t.slice(2) + t.charAt(0) + t.charCodeAt(1) + f().length; },
                (a, b) => { var t = "ab".repeat(300) + b, f = () => t, n = 0; for (var i = 0; i < 9; i++) n += t.charCodeAt(i); return (() => t.slice(-3) + t.indexOf("b"))() + n; },
            ];
            all.map(f => run(f, values)).join(";")
        "#;
        let run = |after: u32| {
            let mut engine = crate::JsEngine::new();
            engine.vm().native_after = after;
            engine.eval(source).to_js_string()
        };
        let expected = run(u32::MAX);
        assert!(expected.len() > 10_000);
        for after in [0, 1, 40] {
            let actual = run(after);
            for (function, (a, b)) in expected.split(';').zip(actual.split(';')).enumerate() {
                assert_eq!(a, b, "function {function} after {after}");
            }
            assert_eq!(expected, actual);
        }
    }

    #[test]
    fn endless_loops_reach_the_step_limit() {
        let mut engine = crate::JsEngine::new();
        engine.vm().native_after = 0;
        engine.set_step_limit(100_000);
        engine.eval("var i = 0; while (true) { i++; }");
        assert!(engine.vm().steps < 200_000);
    }
}

#[cfg(all(test, target_arch = "x86_64", feature = "host"))]
mod global_tests {
    use crate::{JsEngine, JsValue};

    /// Machine code reads global variables from the window directly.
    #[test]
    fn global_variables_are_always_current() {
        let mut engine = JsEngine::new();
        engine.vm().native_after = 1;
        let window = JsValue::new_object();
        engine.set_global("window", window.clone());
        engine.set_global("globalThis", window);
        let result = engine.eval(
            r#"
            count = 1; var log = [];
            function plus(x) { return x + 1 }
            function read() { let r = 0; for (let i = 0; i < 9; i++) r = plus(count) + r; return r }
            for (let i = 0; i < 40; i++) read();
            log.push(read());
            count = 2; log.push(read());
            window.count = 3; log.push(read());
            plus = x => x * 2; log.push(read());
            for (let i = 0; i < 20; i++) window['later' + i] = i;
            log.push(read());
            delete window.later3; log.push(read());
            Object.defineProperty(window, 'count', { get() { return 5 }, configurable: true });
            log.push(read());
            function missing() { return nowhere }
            for (let i = 0; i < 9; i++) try { missing() } catch (e) { if (i > 7) log.push(e.name) }
            window.nowhere = 'here'; log.push(missing());
            log.join()
            "#,
        );
        assert_eq!(result.to_js_string(), "18,27,36,54,54,54,90,ReferenceError,here");
    }
}
