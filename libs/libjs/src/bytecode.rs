//! JavaScript bytecode definitions.
//!
//! Opcodes for a stack-based virtual machine.

use alloc::boxed::Box;
use alloc::rc::{Rc, Weak};
use crate::name::Name as String;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::value::{JsObject, JsStr};

/// Per-bytecode inline cache slot used by `GetPropNamed`.
///
/// Caches the *holder* (the object on which the named property was last
/// found, which may be the receiver itself or one of its prototypes) so
/// that subsequent reads from receivers with the same `shape_id` can
/// skip the prototype walk and look the property up directly on the
/// cached holder.
///
/// The cache deliberately does **not** snapshot the property *value* —
/// it re-reads `holder.properties.get(name)` on every hit.  That keeps
/// the cache safe against direct `holder.properties.insert(...)` calls
/// elsewhere in the engine that update an existing property's value
/// without going through `JsObject::set` (and therefore without bumping
/// `shape_id`).
///
/// Invariants:
/// - `recv_shape == 0` means "empty / never populated".
/// - `holder` is held as a `Weak` so the cache never keeps an object
///   alive past its natural lifetime.
/// - `holder_shape` snapshots the holder's `shape_id` at cache time so
///   structural changes to the holder (e.g. someone deleted the cached
///   key from it) invalidate the cache.
#[derive(Clone, Debug, Default)]
pub struct PropCache {
    pub recv_shape: u32,
    pub holder_shape: u32,
    pub holder: Option<Weak<RefCell<JsObject>>>,
}

impl PropCache {
    pub const fn empty() -> Self {
        PropCache {
            recv_shape: 0,
            holder_shape: 0,
            holder: None,
        }
    }
}

/// No local variable stands behind a name looked up at run time.
pub const NO_LOCAL: u16 = u16::MAX;

/// A single bytecode instruction. Constants have 32 bits: pages put tables
/// with more than 65536 values into one script.
#[derive(Debug, Clone, Copy)]
pub enum Op {
    // ── Stack Operations ──
    /// Push a constant from the constant pool.
    LoadConst(u32),
    /// Push internal empty-completion sentinel.
    LoadEmpty,
    /// Push undefined.
    LoadUndefined,
    /// Push null.
    LoadNull,
    /// Push true.
    LoadTrue,
    /// Push false.
    LoadFalse,
    /// Pop and discard the top value.
    Pop,
    /// Duplicate the top value.
    Dup,
    /// Duplicate the receiver and key of a computed reference.
    DupPair,

    // ── Variable Operations ──
    /// Load a local variable by slot index.
    LoadLocal(u16),
    /// A local load immediately followed by Update, StoreLocal and (for
    /// postfix) Pop. Non-number values execute the unchanged trailing ops.
    LoadUpdateLocal { slot: u16, increment: bool, postfix: bool },
    /// Initialize a pre-allocated local binding, bypassing TDZ write checks.
    InitLocal(u16),
    /// Bind a local to an export (constant index) of the module on the stack.
    BindImport(u16, u32),
    /// Pop a getter and define it as an export of the object below.
    DefineExport(u32),
    /// Store top of stack into a local variable slot.
    StoreLocal(u16),
    /// Load a global variable by name (constant pool index).
    /// Throws ReferenceError if the variable is not defined.
    LoadGlobal(u32),
    /// Dynamically load a name (with/local/upvalue/global resolution).
    /// Throws ReferenceError if the binding is not defined.
    LoadName(u32, u16), // name, slot of the local behind the object or NO_LOCAL
    /// Load a global variable by name, returning undefined if not defined.
    /// Used by `typeof` to avoid ReferenceError on undeclared variables.
    LoadGlobalSafe(u32),
    /// Dynamically load a name for `typeof` / similar contexts, returning
    /// undefined if no binding exists.
    LoadNameSafe(u32, u16),
    /// Push the object of the `with` scope that holds the name, or undefined.
    LoadNameThis(u32, u16),
    /// Store top of stack into a global variable.
    StoreGlobal(u32),
    /// Store top of stack into a declared global binding without consulting
    /// dynamic `with` environments.
    StoreGlobalDirect(u32),
    /// Dynamically store into a name (with/local/upvalue/global resolution).
    StoreName(u32, u16),
    /// Load from closure (upvalue) — (upvalue_index).
    LoadUpvalue(u16),
    /// Store into closure (upvalue).
    StoreUpvalue(u16),

    // ── Arithmetic ──
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Exp, // **
    Neg, // unary -
    Pos, // unary +

    // ── Bitwise ──
    BitAnd,
    BitOr,
    BitXor,
    BitNot,
    Shl,
    Shr,
    UShr,

    // ── Comparison ──
    Eq,       // ==
    Ne,       // !=
    StrictEq, // ===
    StrictNe, // !==
    Lt,       // <
    Le,       // <=
    Gt,       // >
    Ge,       // >=

    // ── Logical ──
    Not, // !

    // ── Control Flow ──
    /// Unconditional jump (relative offset).
    Jump(i32),
    /// Jump if top of stack is truthy (pops).
    JumpIfTrue(i32),
    /// Jump if top of stack is falsy (pops).
    JumpIfFalse(i32),
    /// Jump if top of stack is nullish (does NOT pop).
    JumpIfNullish(i32),

    // ── Functions ──
    /// Call a function: Call(arg_count). Callee is below args on stack.
    Call(u8),
    /// Method call: CallMethod(arg_count).
    /// Stack: [..., this_obj, method_fn, arg1, ..., argN]
    /// Pops args, method, and this; calls method with this binding.
    CallMethod(u8),
    /// Return from function. Return value is on top of stack.
    Return,
    /// Create a closure from a function prototype (constant pool index).
    Closure(u32),

    // ── Objects and Properties ──
    /// Get property: stack = [..., object, key] → [..., value]
    GetProp,
    /// Lookup on the superclass, passing the current frame's this to accessors.
    /// Stack: [..., base, key] → [..., value]
    GetSuperProp,
    /// Store through the superclass, for the current frame's this.
    /// Stack: [..., base, key, value] → [..., value]
    SetSuperProp,
    /// Set property: stack = [..., object, key, value] → [..., value]
    SetProp,
    /// Get property by name (constant pool index): stack = [..., object] → [..., value]
    GetPropNamed(u32),
    /// Set property by name: stack = [..., object, value] → [..., value]
    SetPropNamed(u32),
    /// Create new empty object.
    NewObject,
    /// New object with the names at this constant: stack = [..., value1..valueN]
    /// → [..., object]
    NewLiteral(u32),
    /// Create new array with N elements from stack.
    NewArray(u32),

    // ── Constructors ──
    /// new Constructor(args): New(arg_count). Constructor is below args.
    New(u8),
    /// `new Constructor(...iterable)` — stack: [..., callee, args_array].
    /// Pops both, expands the argument array, and constructs.
    NewSpread,

    // ── Special ──
    /// typeof operator. Pops value, pushes type string.
    Typeof,
    /// void operator. Pops value, pushes undefined.
    Void,
    /// delete operator on property: stack = [..., object, key] → [..., bool]
    Delete,
    /// instanceof operator: stack = [..., left, right] → [..., bool]
    InstanceOf,
    /// in operator: stack = [..., key, object] → [..., bool]
    In,
    /// Convert top-of-stack value to a property key using ToPropertyKey.
    ToPropertyKey,

    // ── Iteration ──
    /// Get iterator from iterable on top of stack.
    GetIterator,
    /// Advance iterator: pushes { value, done }.
    IterNext,
    /// Collect all remaining values from an iterator into a new array.
    IterCollectRest,
    /// Invoke IteratorClose semantics via `.return()` when present.
    IteratorClose,

    // ── Exception Handling ──
    /// Set up try-catch: TryCatch(catch_offset, finally_offset).
    /// Offsets are relative to current position. 0 means no catch/finally.
    TryCatch(i32, i32),
    /// End of try/catch/finally block.
    TryEnd,
    /// Throw exception. Value is on top of stack.
    Throw,

    // ── Increment/Decrement ──
    /// Convert and update the top value. For a postfix expression, preserve
    /// its numeric old value below the given number of reference operands.
    Update { increment: bool, postfix: Option<u8> },

    // ── Special Assignments ──
    /// Compound assignment: reads variable, applies op, stores back.
    /// AddAssign etc. are compiled as load + op + store sequences.

    // ── This ──
    /// Push `this` binding.
    LoadThis,

    // ── Spread/Rest ──
    /// Spread array-or-iterable into target array.
    /// Stack before: [..., target_array, value_to_spread]
    /// Stack after:  [..., target_array]  (value's elements appended to target)
    Spread,
    /// Spread an object's own enumerable properties into a target object.
    /// Stack before: [..., target_object, source_object]
    /// Stack after:  [..., target_object]  (source's properties copied to target)
    ObjectSpread,
    /// Push a single value into an array that sits below it on the stack.
    /// Stack before: [..., target_array, value]
    /// Stack after:  [..., target_array]  (value appended to target)
    ArrayPush,
    /// Build an array from all call arguments starting at index `n`.
    /// Stack before: [...] → Stack after: [..., Array(args[n..])]
    LoadArgsArray(u16),
    /// Build an arguments-like object from all call arguments.
    /// Stack before: [...] → Stack after: [..., ArgumentsObject]
    LoadArgumentsObject,
    /// Call a function with arguments supplied as an array on the stack.
    /// Stack before: [..., callee, args_array]
    /// Stack after:  [..., return_value]
    CallSpread,
    /// Call a method with arguments supplied as an array on the stack.
    /// Stack before: [..., this_obj, method_fn, args_array]
    /// Stack after:  [..., return_value]
    CallMethodSpread,
    /// Load the currently-executing function value (for named function expressions).
    LoadSelf,
    /// Suspend generator creation after function instantiation/prologue but
    /// before the first body statement executes.
    GeneratorStart,

    // ── Debugger ──
    Debugger(u32),

    // ── Async ──
    /// Await a value: if it's a fulfilled Promise, push its resolved value.
    /// If it's a rejected Promise, throw the rejection reason.
    /// If it's a non-Promise value, push it back unchanged.
    Await,
    /// One part of `for await`.
    AsyncIteration(AsyncStep),

    /// Yield a value from a generator function.
    /// Suspends execution and returns `{ value, done: false }` to the caller.
    /// When resumed via `.next(v)`, `v` replaces the yield expression result.
    Yield,

    /// Yield delegate: `yield* iterable`.
    /// Delegates to another iterable/generator.
    YieldDelegate,

    /// Create a `for...in` iterator over enumerable property names.
    /// Unlike `GetIterator`, this follows property enumeration semantics
    /// instead of the ordinary iterator protocol.
    GetForInIterator,
    /// Move the next name out of the private for-in snapshot on the stack.
    ForInNext,

    // ── With Statement ──
    /// Enter `with` scope: pops object from stack, pushes it onto with-scope chain.
    EnterWith,
    /// Leave `with` scope: pops the top of the with-scope chain.
    LeaveWith,
    /// Delete a named binding from with-scope or global scope.
    /// Used for `delete ident` inside `with` blocks.
    DeleteName(u32),
    /// Declare a global variable (set to undefined) only if it doesn't already exist.
    /// Used for var hoisting to avoid overwriting existing globals.
    DeclareGlobal(u32),

    // ── No-op ──
    Nop,

    /// Create a rest object from the source object on top of stack by copying all
    /// own enumerable properties except for `n` excluded keys (also on stack).
    /// Stack before: [..., source_obj, key1, ..., keyN]
    /// Stack after:  [..., rest_object]
    ObjectRest(u16),

    /// Create a RegExp object from pattern (const index) and flags (const index).
    /// Stack before: [...]
    /// Stack after:  [..., regexp_object]
    NewRegExp(u32, u32),

    /// Define a getter on an object.
    /// Stack before: [..., object, getter_fn]
    /// Stack after:  [..., object]
    DefineGetter(u32), // name constant index

    /// Define a getter on an object with a computed key.
    /// Stack before: [..., object, key, getter_fn]
    /// Stack after:  [..., object]
    DefineGetterComputed,

    /// Define a setter on an object.
    /// Stack before: [..., object, setter_fn]
    /// Stack after:  [..., object]
    DefineSetter(u32), // name constant index

    /// Define a setter on an object with a computed key.
    /// Stack before: [..., object, key, setter_fn]
    /// Stack after:  [..., object]
    DefineSetterComputed,

    /// Gives a function the name of its key, after "get " (1) or "set " (2).
    /// Stack: [..., key, function], and stays so.
    NameFunction(u8),

    /// Define a method on an object (non-enumerable, writable, configurable).
    /// Like SetPropNamed but creates a non-enumerable property (ES2023 §14.5.14).
    /// Stack before: [..., object, method_fn]
    /// Stack after:  [..., method_fn]
    DefineMethod(u32), // name constant index

    /// Define a class field: CreateDataPropertyOrThrow.
    /// Stack before: [..., object, key, value]
    /// Stack after:  [..., value]
    DefineField,

    /// Replace local slot `slot` with a fresh `Rc<CapturedCell>` cell containing
    /// the same value.  Used for per-iteration `let` binding in `for` loops so that
    /// closures created in each iteration capture their own cell.
    CloneLocal(u16),

    /// Begin a fresh uninitialized lexical binding in a reused block slot.
    ResetLocal(u16),

    /// Push the `new.target` meta-property value.
    /// Inside a constructor call (`new Foo()`), pushes the constructor function.
    /// Outside a constructor, pushes `undefined`.
    NewTarget,
    /// Turn the top value into a string, as inside `${}`. Symbols throw.
    ToText,

    /// Call super constructor: `super(args)` in a derived class constructor.
    /// Stack before: [..., SuperClass, arg1, ..., argN]
    /// Sets `is_constructor = true` and forwards `new.target` from the current frame.
    SuperCall(u8),
    /// Call super constructor with spread arguments: `super(...args)`.
    /// Stack before: [..., SuperClass, args_array]
    /// Unpacks the array and calls the super constructor.
    SuperCallSpread,
    /// Set the super_class field on the top-of-stack Function.
    /// Stack: [..., Constructor, SuperClass] → [..., Constructor]
    SetSuperClass,

    /// ES2023 §7.2.1 RequireObjectCoercible(value).
    /// Throws TypeError if the value on top of stack is null or undefined.
    /// Does not pop the value.
    RequireObjectCoercible,
    /// ReferenceError if the value on top is that of a binding, named by the
    /// constant, before its declaration ran.
    CheckInitialized(u32),
    /// TypeError for an assignment to the constant with this name.
    ThrowConstant(u32),
}

/// The parts of `for await`; the code awaits after Call and Close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsyncStep {
    /// [iterable] → [iterator]
    Start,
    /// [iterator] → [iterator, promise of a result]
    Call,
    /// [result] → [value, has_more]
    Read,
    /// [iterator] → [iterator, promise of return()]
    Close,
}

/// Describes how a compiled function captures one upvalue from its enclosing scope.
#[derive(Debug, Clone)]
pub struct UpvalueRef {
    /// If `true`, capture local slot `index` from the immediately enclosing function's locals.
    /// If `false`, capture upvalue `index` from the immediately enclosing function's upvalue list.
    pub is_local: bool,
    /// Slot index (local or upvalue) in the immediately enclosing function.
    pub index: u16,
}

/// One copy of each name for all code of an engine. Machine code recognizes
/// names by their address, but functions are compiled one by one.
#[derive(Default)]
pub(crate) struct SharedNames(crate::table::Table<()>);

impl SharedNames {
    /// Text above this length is hardly the name of a property.
    const LONGEST: usize = 64;
    /// Pages with more names than this keep the first ones.
    const MOST: usize = 1 << 16;

    pub fn share(&mut self, name: &mut JsStr) {
        if name.len() > Self::LONGEST {
            return;
        }
        match self.0.stored(name) {
            Some(known) => *name = known.clone(),
            None if self.0.len() < Self::MOST => {
                self.0.insert_key(name.clone(), ());
            }
            None => {}
        }
    }

    /// Use the common names in new code and the functions inside it.
    pub fn adopt(&mut self, chunk: &mut Chunk) {
        for constant in &mut chunk.constants {
            match constant {
                Constant::String(name) => self.share(name),
                Constant::Names(names) => {
                    for name in Rc::get_mut(names).into_iter().flatten() {
                        self.share(name);
                    }
                }
                Constant::Function(inner) => {
                    if let Some(inner) = Rc::get_mut(inner) {
                        self.adopt(inner);
                    }
                }
                _ => {}
            }
        }
    }
}

/// A compiled function / code block.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// Bytecode instructions.
    pub code: Vec<Op>,
    /// Per-instruction inline cache slots, one entry per opcode in `code`.
    ///
    /// Only `Op::LoadGlobal` uses it, so the table stays empty until a global
    /// has been resolved in this chunk.  Stored behind a `RefCell`
    /// because the VM mutates entries during execution while the chunk
    /// itself is borrowed immutably from the call frame.
    pub inline_caches: Rc<RefCell<Vec<PropCache>>>,
    /// Constant pool (strings, numbers, nested functions).
    pub constants: Vec<Constant>,
    /// Number of local variable slots needed.
    pub local_count: u16,
    /// Function.length (parameters before the first default or rest).
    pub param_count: u16,
    /// Number of leading local slots occupied by positional parameters,
    /// including parameters with defaults. The prologue binds rest separately.
    pub parameter_slots: u16,
    /// First instruction for calls that need no copy of the arguments.
    /// Zero keeps the complete prologue for dynamic scopes and rest parameters.
    pub call_entry: usize,
    /// The locals that are captured or start uninitialized. All others begin
    /// as the argument or undefined. Set together with `call_entry` once the
    /// function is complete, `None` before.
    pub special_locals: Option<Box<[u16]>>,
    /// Names that the last object made by this constructor got.
    pub(crate) made: core::cell::Cell<u8>,
    /// Function name (for debugging).
    pub name: Option<JsStr>,
    /// Upvalue capture descriptors — one entry per upvalue the function closes over.
    pub upvalues: Vec<UpvalueRef>,
    /// True if this chunk was compiled under `"use strict"` mode.
    pub strict: bool,
    /// True if this is a generator function (`function*`).
    pub is_generator: bool,
    /// True if this is an arrow function.
    /// Arrow functions lexically capture `this` from their enclosing scope
    /// (ES6 §14.2.16) — they do NOT have their own `this` binding.
    pub is_arrow: bool,
    /// True if this is an async function.
    pub is_async: bool,
    /// True if this is a class constructor (must be called with `new`).
    pub is_class_constructor: bool,
    /// Per-local-slot flag: true if this local is captured by an inner closure.
    /// Slots marked `true` must be stored as `Rc<CapturedCell>` so that
    /// closures can share the mutable cell.  Non-captured locals are stored
    /// as plain `JsValue` (no heap allocation, no borrow overhead).
    pub captured_locals: Vec<bool>,
    /// Per-local-slot flag: true if writes after initialization are allowed.
    pub local_mutable: Vec<bool>,
    /// Per-local-slot flag: true if the slot starts in TDZ/uninitialized state.
    pub local_starts_tdz: Vec<bool>,
    /// Per-local-slot names, used for runtime dynamic lookup inside `with`.
    pub local_names: Vec<String>,
    /// Per-upvalue names, used for runtime dynamic lookup inside `with`.
    pub upvalue_names: Vec<String>,
    /// Per-upvalue mutability propagated from the originating binding.
    pub upvalue_mutable: Vec<bool>,
    /// Per-upvalue flag: true if the captured binding starts in TDZ/uninitialized state.
    pub upvalue_starts_tdz: Vec<bool>,
    /// Names declared at global scope (`var`, `let`, `const`, `function`, `class`).
    /// Used by strict-mode `StoreGlobal` to distinguish declared globals from
    /// implicit global assignments (which are ReferenceErrors in strict mode).
    pub declared_globals: crate::table::Table<()>,
    /// Source line number for each opcode (parallel to `code`).
    /// Used to generate stack traces with line information.
    pub line_map: Vec<u32>,
    /// Current source line (set by the compiler before emitting opcodes).
    pub current_line: u32,
    /// Text of the function, reported by Function.prototype.toString.
    pub source: crate::ast::SourceText,
    /// Set for a function without code, see `Chunk::ready`.
    pub(crate) pending: Option<Rc<Pending>>,
    /// Machine code, once the function has run often enough.
    #[cfg(target_arch = "x86_64")]
    pub(crate) native: crate::native::Slot,
}

/// Where `super.name` begins to search.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SuperBase {
    /// The prototype of the parent class.
    Instance,
    /// The parent class itself.
    Static,
    /// The prototype of the object whose literal holds the method.
    Literal,
}

/// A function that is compiled when it is first called.
pub(crate) struct Pending {
    pub named_expr: bool,
    pub is_strict: bool,
    pub super_base: SuperBase,
    pub compiled: core::cell::OnceCell<Rc<Chunk>>,
}

impl core::fmt::Debug for Pending {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Pending")
    }
}

impl Chunk {
    /// The function with its code, compiled now if this is the first call.
    pub(crate) fn ready(self: &Rc<Self>, names: &mut SharedNames) -> Rc<Chunk> {
        match &self.pending {
            None => self.clone(),
            Some(pending) => pending
                .compiled
                .get_or_init(|| {
                    let mut chunk = crate::compiler::Compiler::compile_pending(self, pending);
                    if let Some(chunk) = Rc::get_mut(&mut chunk) {
                        names.adopt(chunk);
                    }
                    chunk
                })
                .clone(),
        }
    }

    pub(crate) fn is_constructable(&self) -> bool {
        !self.is_async && !self.is_arrow && !self.is_generator
    }

    pub fn new() -> Self {
        Chunk {
            code: Vec::new(),
            inline_caches: Rc::new(RefCell::new(Vec::new())),
            constants: Vec::new(),
            local_count: 0,
            param_count: 0,
            parameter_slots: 0,
            call_entry: 0,
            special_locals: None,
            made: Default::default(),
            name: None,
            upvalues: Vec::new(),
            strict: false,
            is_generator: false,
            is_arrow: false,
            is_async: false,
            is_class_constructor: false,
            captured_locals: Vec::new(),
            local_mutable: Vec::new(),
            local_starts_tdz: Vec::new(),
            local_names: Vec::new(),
            upvalue_names: Vec::new(),
            upvalue_mutable: Vec::new(),
            upvalue_starts_tdz: Vec::new(),
            declared_globals: crate::table::Table::new(),
            line_map: Vec::new(),
            current_line: 0,
            source: Default::default(),
            pending: None,
            #[cfg(target_arch = "x86_64")]
            native: Default::default(),
        }
    }

    /// Append a constant and return its index. The compiler shares equal ones.
    pub fn add_const(&mut self, c: Constant) -> u32 {
        let idx = self.constants.len() as u32;
        self.constants.push(c);
        idx
    }

    /// Emit an instruction and return its index.
    pub fn emit(&mut self, op: Op) -> usize {
        let idx = self.code.len();
        self.code.push(op);
        self.line_map.push(self.current_line);
        idx
    }

    /// Current code offset (next instruction index).
    pub fn offset(&self) -> usize {
        self.code.len()
    }

    /// Patch a jump instruction at `idx` to jump to current offset.
    pub fn patch_jump(&mut self, idx: usize) {
        self.patch_jump_to_pos(idx, self.code.len());
    }

    /// Patch a jump instruction at `idx` to jump to a specific absolute position.
    pub fn patch_jump_to_pos(&mut self, idx: usize, pos: usize) {
        let target = pos as i32 - idx as i32 - 1;
        match &mut self.code[idx] {
            Op::Jump(ref mut off) => *off = target,
            Op::JumpIfTrue(ref mut off) => *off = target,
            Op::JumpIfFalse(ref mut off) => *off = target,
            Op::JumpIfNullish(ref mut off) => *off = target,
            _ => {}
        }
    }
}

/// Text of each part, first with its escapes resolved and then as written.
pub type TemplateTexts = Vec<(String, String)>;

/// Constant pool entry.
#[derive(Debug, Clone)]
pub enum Constant {
    Number(f64),
    String(crate::text::JsStr),
    /// A nested function prototype.
    Function(Rc<Chunk>),
    /// Texts of one tagged template. Each engine makes its own frozen object.
    Template(Rc<TemplateTexts>),
    /// The names of an object literal, all different.
    Names(Rc<[crate::text::JsStr]>),
    /// BigInt literal (decimal string representation).
    BigInt(String),
}

fn hash(seed: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(seed, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

pub(crate) fn name_hash(name: &str) -> u64 {
    hash(0xcbf2_9ce4_8422_2325, name.as_bytes())
}

impl Constant {
    /// Key for deduplication. Functions and template sites are never shared.
    pub(crate) fn pool_hash(&self) -> Option<u64> {
        let (seed, bytes) = match self {
            Constant::Number(n) => return Some(n.to_bits().wrapping_mul(0x9e37_79b9_7f4a_7c15)),
            Constant::String(s) => (0xcbf2_9ce4_8422_2325u64, s.as_bytes()),
            Constant::BigInt(s) => (0x8422_2325_cbf2_9ce4, s.as_bytes()),
            Constant::Function(_) | Constant::Template(_) | Constant::Names(_) => return None,
        };
        Some(hash(seed, bytes))
    }

    pub(crate) fn eq_value(&self, other: &Constant) -> bool {
        match (self, other) {
            (Constant::Number(a), Constant::Number(b)) => a.to_bits() == b.to_bits(),
            (Constant::String(a), Constant::String(b)) => a == b,
            (Constant::BigInt(a), Constant::BigInt(b)) => a == b,
            _ => false,
        }
    }
}

#[test]
fn code_of_one_engine_shares_its_names() {
    let mut engine = crate::JsEngine::new();
    engine.eval("function make() { return { some_name: 1 }; } function other() { return { some_name: 2, more: { some_name: 3 } }; }");
    engine.eval("var a = make(), b = other(), c = JSON.parse('{\"some_name\":4}'), d = new Function('return { some_name: 5 }')();");
    let vm = engine.vm();
    let name = |value: &crate::value::JsValue| match value {
        crate::value::JsValue::Object(object) => object.borrow().properties.get_key_value("some_name").unwrap().0.clone(),
        _ => panic!("no object"),
    };
    let first = name(&vm.get_global("a"));
    for other in [vm.get_global("b"), vm.get_global("b").get_property("more"), vm.get_global("c"), vm.get_global("d")] {
        assert!(first.ptr_eq(&name(&other)));
    }
}
