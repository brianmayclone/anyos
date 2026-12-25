// SPDX-License-Identifier: MIT
//! Calls without a frame.
//!
//! Many functions only read something, or end by storing one value. Machine
//! code runs them on the operand stack of the caller: the arguments already
//! lie there like local variables. Whatever such code can not do happens
//! before it has changed anything, so the ordinary call begins once more.

use super::*;
use crate::bytecode::{Constant, Op};
use crate::value::FnKind;

/// Longer functions gain little.
const LONGEST: usize = 64;
/// Once this many calls more had to begin again than the others make up for,
/// the function keeps its frame.
const MISSES: u32 = 2000;
const MISS: u32 = 16;

/// Kept with the bytecode of a function.
#[derive(Default)]
pub(super) struct Leaf {
    code: OnceCell<Option<Box<Native>>>,
    /// Address of the code once it can be used, or zero.
    begin: Cell<usize>,
    /// Values it may need on the stack, its variables included.
    room: Cell<usize>,
    misses: Cell<u32>,
}

/// The caller while such a function runs.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Caller {
    locals: *mut LocalSlot,
    cells: *const Rc<CapturedCell>,
    base: *mut JsValue,
    this: *const JsValue,
    callee: *mut JsValue,
    count: usize,
    method: u32,
    next: usize,
    at: usize,
    room: usize,
}

impl Caller {
    pub const NONE: Self = Self {
        locals: core::ptr::null_mut(), cells: core::ptr::null(), base: core::ptr::null_mut(),
        this: core::ptr::null(), callee: core::ptr::null_mut(), count: 0, method: 0, next: 0, at: 0, room: 0,
    };
}

struct Shared(JsValue);
// SAFETY: a value without an owner that nobody changes.
unsafe impl Sync for Shared {}
static NO_RECEIVER: Shared = Shared(JsValue::Undefined);

/// Whether the function changes nothing before its last way back to the
/// interpreter.
pub(super) fn is_leaf(chunk: &Chunk) -> bool {
    use Op::*;
    let from = chunk.call_entry;
    let Some(body) = chunk.code.get(from..) else { return false };
    if from == 0 || body.len() > LONGEST || chunk.special_locals.is_none() || chunk.is_generator || chunk.is_async
        || chunk.is_class_constructor || chunk.pending.is_some() || chunk.captured_locals.contains(&true)
    {
        return false;
    }
    let own = |slot: u16| slot >= chunk.parameter_slots;
    let ends = |mut pc: usize| loop {
        match body.get(pc) {
            Some(Return) => return true,
            Some(LoadUndefined | LoadNull | LoadTrue | LoadFalse | Pop | Nop) => pc += 1,
            Some(&LoadConst(index)) => match chunk.constants.get(index as usize) {
                Some(Constant::Number(_) | Constant::String(_)) => pc += 1,
                _ => return false,
            },
            Some(&Jump(offset)) if offset >= 0 => pc += 1 + offset as usize,
            _ => return false,
        }
    };
    body.iter().enumerate().all(|(pc, &op)| match op {
        Return => true,
        // Only code behind a complete function is left out here.
        _ if !compile::is_supported(chunk, op) => false,
        InitLocal(slot) | StoreLocal(slot) | ResetLocal(slot) | LoadUpdateLocal { slot, .. } => own(slot),
        Jump(offset) | JumpIfTrue(offset) | JumpIfFalse(offset) | JumpIfNullish(offset) => offset >= 0,
        SetPropNamed(_) | SetProp | StoreUpvalue(_) => ends(pc + 1),
        Closure(_) | LoadSelf | CloneLocal(_) | ForInNext | IterNext | TryCatch(..) | TryEnd => false,
        _ => true,
    })
}

impl Slot {
    /// Translate the function for calls without a frame. False if its code
    /// has to wait.
    pub(super) fn prepare_leaf(&self, chunk: &Chunk, arena: &mut Arena, patience: u32) -> bool {
        let code = self.leaf.code.get_or_init(|| {
            if !is_leaf(chunk) {
                return None;
            }
            compile::compile(chunk, &Layout::probe()?, arena, true).map(Box::new)
        });
        let Some(native) = code else { return true };
        match arena.request(&native.code, patience) {
            Some(true) => {
                let offset = native.resume[chunk.call_entry];
                if offset != 0 && self.leaf.misses.get() <= MISSES {
                    self.leaf.room.set(native.depth + chunk.local_count as usize);
                    self.leaf.begin.set(native.code.start as usize + offset as usize);
                }
                true
            }
            Some(false) => false,
            None => true,
        }
    }
}

impl Slot {
    /// The code for calls without a frame and where it begins.
    #[inline]
    pub(crate) fn leaf(&self) -> Option<(&Native, u32)> {
        let begin = self.leaf.begin.get();
        if begin == 0 {
            return None;
        }
        let native = self.leaf.code.get()?.as_deref()?;
        Some((native, (begin - native.code.start as usize) as u32))
    }
}

/// Begin the function on the operand stack without a frame. None if it has
/// to be called in the ordinary way.
///
/// # Safety
/// As for `call_script`.
#[inline(always)]
pub(crate) unsafe fn enter(
    context: &mut Context, count: usize, method: u32, next: usize, at: usize, room: usize,
) -> Option<usize> {
    let locals = context.sp.sub(count);
    let callee = locals.sub(1);
    let JsValue::Function(function) = &*callee else { return None };
    let function = function.borrow();
    let FnKind::Bytecode(chunk) = &function.kind else { return None };
    let leaf = &chunk.native.leaf;
    let begin = leaf.begin.get();
    if begin == 0 || count > chunk.parameter_slots as usize || !function.bound_args.is_empty()
        || !function.with_scopes.is_empty()
    {
        return None;
    }
    let this: *const JsValue = match &function.this_binding {
        Some(bound) => bound,
        None if method != 0 => callee.sub(1),
        None => &NO_RECEIVER.0,
    };
    let vm = &mut *context.vm;
    let size = chunk.local_count as usize;
    if vm.stack.as_mut_ptr().add(vm.stack.capacity()).offset_from(locals) < leaf.room.get() as isize {
        return None;
    }
    for slot in count..size {
        locals.add(slot).write(JsValue::Undefined);
    }
    for &slot in chunk.special_locals.iter().flat_map(|special| special.iter()) {
        if slot as usize >= count {
            locals.add(slot as usize).write(JsValue::Empty);
        }
    }
    leaf.misses.set(leaf.misses.get().saturating_sub(1));
    context.caller = Caller {
        locals: context.locals, cells: context.cells, base: context.base, this: context.this,
        callee, count, method, next, at, room,
    };
    context.sp = locals.add(size);
    context.base = context.sp;
    context.locals = locals.cast();
    context.cells = function.upvalues.as_ptr();
    // The global object is only looked up by the interpreter.
    context.this = if !chunk.is_arrow && !chunk.strict && (*this).is_nullish() { core::ptr::null() } else { this };
    if method == 0 {
        vm.current_this = JsValue::Undefined;
    }
    vm.last_exception = None;
    vm.control_flow_restored = false;
    Some(begin)
}

/// The code of the function runs on until it jumps to the caller, although
/// the call may have been its last owner.
fn keep_code(vm: &mut Vm, callee: &JsValue) {
    let JsValue::Function(function) = callee else { return };
    if Rc::strong_count(function) == 1 {
        if let FnKind::Bytecode(chunk) = &function.borrow().kind {
            vm.left_leaf = Some(chunk.clone());
        }
    }
}

unsafe fn restore(context: &mut Context) {
    let caller = context.caller;
    context.locals = caller.locals;
    context.cells = caller.cells;
    context.base = caller.base;
    context.this = caller.this;
}

#[inline(always)]
pub(super) unsafe fn release(from: *mut JsValue, to: *mut JsValue) {
    let mut at = from;
    while at < to {
        if !matches!(&*at, JsValue::Empty | JsValue::Undefined | JsValue::Null | JsValue::Bool(_) | JsValue::Number(_)) {
            core::ptr::drop_in_place(at);
        }
        at = at.add(1);
    }
}

/// The value on top of the stack takes the place of the call.
pub(super) unsafe extern "sysv64" fn done(context: *mut Context) -> usize {
    let context = &mut *context;
    let caller = context.caller;
    keep_code(&mut *context.vm, &*caller.callee);
    debug_assert!(context.sp > context.base);
    let last = context.sp.sub(1);
    let value = last.read();
    let bottom = caller.callee.sub(caller.method as usize);
    release(bottom, last);
    bottom.write(value);
    context.sp = bottom.add(1);
    restore(context);
    if caller.at == 0 {
        (*context.vm).frames.last_mut().unwrap().ip = caller.next;
        context.switched = Switched::Stopped;
        return STOPPED;
    }
    caller.at
}

/// Nothing has happened yet: call the function in the ordinary way.
pub(super) unsafe extern "sysv64" fn failed(context: *mut Context) -> usize {
    let caller = {
        let context = &mut *context;
        let caller = context.caller;
        let end = caller.callee.add(1 + caller.count);
        release(end, context.sp);
        context.sp = end;
        restore(context);
        (*context.vm).getter = None;
        keep_code(&mut *context.vm, &*caller.callee);
        if let JsValue::Function(function) = &*caller.callee {
            if let FnKind::Bytecode(chunk) = &function.borrow().kind {
                let leaf = &chunk.native.leaf;
                leaf.misses.set(leaf.misses.get() + MISS);
                if leaf.misses.get() > MISSES {
                    leaf.begin.set(0);
                }
            }
        }
        caller
    };
    call_with_frame(context, caller.count, caller.method, caller.next, caller.at, caller.room)
}

#[cfg(all(test, target_arch = "x86_64", feature = "host"))]
mod tests {
    use crate::JsEngine;

    /// Every line of the result comes from calls that found their code ready.
    #[test]
    fn small_functions_behave_as_with_a_frame() {
        let mut engine = JsEngine::new();
        engine.vm().native_after = 1;
        engine.eval(
            r#"
            let log = [], calls = 0, shared = 0;
            class P { constructor(x) { this.x = x } get g() { calls++; return this.x * 2 }
                getX() { return this.x } viaGetter() { return this.g } setX(v) { this.x = v }
                sum(a, b) { return this.x + a + b } }
            const p = new P(3);
            const pick = (o, k) => o[k], both = (a, b) => a && b, missing = (a, b) => b === undefined ? a : b;
            const bump = v => { shared = v }, late = c => { let r = 1; if (c) r = c; return r };
            const make = (a, b) => ({ a, b }), sloppy = function () { return this === globalThis };
            const strict = function () { 'use strict'; return this }, nested = (f, v) => f(v);
            const first = { set v(n) { calls++; this.w = n }, w: 0 }, store = (o, n) => { o.v = n };
            function run() {
                let r = [];
                r.push(p.getX(), p.viaGetter(), p.sum(1, 2), p.sum('a', 'b'), pick([1, 2], 1), pick('xyz', 2), pick({ q: 7 }, 'q'));
                r.push(both(0, p), both(1, 'text'), missing(4), missing(4, 5), missing(4, undefined), late(0), late('l'));
                p.setX(p.getX() + 1); bump(p.getX()); store(first, r.length);
                r.push(shared, first.w, make(1, p).b === p, make(p).b, sloppy(), strict(), typeof strict.call(5));
                r.push(nested(late, 9), getX.length, late.apply(null, [8]), getX.call({ x: 1 }));
                try { pick(null, 'a') } catch (e) { r.push(e instanceof TypeError) }
                try { late2() } catch (e) { r.push(e.name) }
                return r.map(String).join();
            }
            const getX = P.prototype.getX, late2 = () => tdz;
            for (let i = 0; i < 40; i++) { p.x = 3; log.push(run()) }
            let tdz = 1;
            log.push(late2());
            "#,
        );
        assert_eq!(engine.eval("new Set(log).size + ' ' + calls").to_js_string(), "2 80");
        assert_eq!(
            engine.eval("log[39]").to_js_string(),
            "3,6,6,3ab,2,z,7,0,text,4,5,4,1,l,4,14,true,undefined,true,undefined,number,9,0,8,1,true,ReferenceError"
        );
    }

    #[test]
    fn values_of_the_caller_survive_and_all_are_released() {
        let mut engine = JsEngine::new();
        engine.vm().native_after = 1;
        engine.eval(
            r#"
            const last = (a, b, c) => c, half = (a) => { let t = a + a; return t.length }, id = x => x;
            let out;
            for (let i = 0; i < 300; i++) {
                const text = 'k' + i;
                out = [text, id(last(id([i]), { i }, text)), i + id(i) * id(2), half(text), id(id(id(text))) + last(1, 2)].join();
            }
            "#,
        );
        assert_eq!(engine.eval("out").to_js_string(), "k299,k299,897,8,k299undefined");
    }
}
