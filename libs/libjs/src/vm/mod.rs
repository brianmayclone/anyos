//! JavaScript virtual machine — executes bytecode.
//!
//! Stack-based VM with prototype chain support, closures,
//! reference-semantics (Rc<RefCell>) and ECMAScript-compatible semantics.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::{Rc, Weak};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::bytecode::{Chunk, Constant, Op};
use crate::value::*;
pub use lookup::NAMED_TAG;
use lookup::{inherited_data, Found};

const MAX_ENGINE_LOG_MESSAGES: usize = 128;
/// Steps between two looks at cancellation and the step limit.
const STEP_CHECK_INTERVAL: u64 = 1024;

fn dump_exception_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

fn async_await_fulfill_runner(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = args
        .first()
        .map(|v| v.to_number() as usize)
        .unwrap_or(usize::MAX);
    let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    vm.resume_async_continuation(id, value, false);
    JsValue::Undefined
}

fn async_await_reject_runner(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = args
        .first()
        .map(|v| v.to_number() as usize)
        .unwrap_or(usize::MAX);
    let reason = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    vm.resume_async_continuation(id, reason, true);
    JsValue::Undefined
}

/// Take the last frame apart in place. Its named fields become variables, all
/// others are released.
macro_rules! pop_frame {
    ($frames:expr, $keep:ident, $also:ident, [$($field:ident),* $(,)?]) => {
        // Does not compile if a field is missing.
        let _ = |frame: $crate::vm::CallFrame| {
            let $crate::vm::CallFrame { $keep: _, $also: _, $($field: _),* } = frame;
        };
        let frames: &mut Vec<$crate::vm::CallFrame> = &mut $frames;
        let depth = frames.len() - 1;
        // SAFETY: The frame leaves the list first. Then every field is read
        // or released exactly once.
        let ($keep, $also) = unsafe {
            frames.set_len(depth);
            let frame = frames.as_mut_ptr().add(depth);
            let kept = (
                core::ptr::addr_of!((*frame).$keep).read(),
                core::ptr::addr_of!((*frame).$also).read(),
            );
            $(core::ptr::drop_in_place(core::ptr::addr_of_mut!((*frame).$field));)*
            kept
        };
    };
}

/// Append a frame, writing each field in place. Assembling the frame first and
/// copying it takes longer than the rest of a call: the wide copy has to wait
/// for all the small stores.
macro_rules! push_frame {
    ($frames:expr, { $($field:ident : $value:expr),* $(,)? }) => {{
        // Nothing may fail between the first and the last write.
        $(let $field = $value;)*
        // Does not compile if a field is missing.
        let _ = |frame: $crate::vm::CallFrame| { let $crate::vm::CallFrame { $($field: _),* } = frame; };
        let frames: &mut Vec<$crate::vm::CallFrame> = &mut $frames;
        if frames.len() == frames.capacity() {
            frames.reserve(16);
        }
        // SAFETY: There is room for one more frame, and every field is
        // written before the frame becomes part of the list.
        unsafe {
            let depth = frames.len();
            let frame = frames.as_mut_ptr().add(depth);
            $(core::ptr::addr_of_mut!((*frame).$field).write($field);)*
            frames.set_len(depth + 1);
        }
    }};
}

mod async_generator;
pub mod builtins;
pub mod modules;
pub mod call;
pub mod event_loop;
pub(crate) mod fast;
pub(crate) mod fusion;
pub(crate) mod lookup;
#[cfg(feature = "dispatch-profile")]
pub mod profile;
pub mod iter;
pub(crate) mod iterators;
mod builtin_call;
pub(crate) mod quick;
mod dense;
mod legacy_accessors;
mod literals;
pub(crate) mod operands;
mod templates;
pub mod native_array;
mod native_bigint;
pub mod native_console;
pub mod native_date;
mod native_zone;
pub mod native_error;
pub mod native_es2024;
pub mod native_function;
pub mod native_generator;
pub mod native_globals;
mod native_intl;
pub mod native_json;
pub mod native_map;
pub mod native_math;
pub mod native_number;
pub mod native_object;
pub mod native_promise;
pub mod native_proxy;
pub mod native_regexp;
pub mod native_string;
pub mod native_symbol;
pub mod native_timer;
pub mod native_typed_array;
pub mod native_weakref;
mod shape;
pub mod uca;
mod uca_latin_table;

// ── Internal structures ──

/// A local variable slot — either a plain value (fast path, no heap allocation)
/// or a shared cell (required when the local is captured by an inner closure).
#[derive(Clone)]
pub enum LocalSlot {
    /// Non-captured local: stored inline, no Rc/RefCell overhead.
    Direct(JsValue),
    /// Captured local: shared with closures via Rc<RefCell>.
    Cell(Rc<CapturedCell>),
}

impl LocalSlot {
    /// Read the value.
    #[inline(always)]
    pub fn get(&self) -> JsValue {
        match self {
            LocalSlot::Direct(v) => v.clone(),
            LocalSlot::Cell(c) => c.borrow().clone(),
        }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        match self {
            LocalSlot::Direct(value) => matches!(value, JsValue::Empty),
            LocalSlot::Cell(cell) => matches!(*cell.borrow(), JsValue::Empty),
        }
    }

    /// Write a value.
    #[inline(always)]
    pub fn set(&mut self, val: JsValue) {
        match self {
            LocalSlot::Direct(v) => *v = val,
            LocalSlot::Cell(c) => *c.borrow_mut() = val,
        }
    }

    /// Get the shared cell (panics if Direct — caller must know this is captured).
    #[inline(always)]
    pub fn as_cell(&self) -> &Rc<CapturedCell> {
        match self {
            LocalSlot::Cell(c) => c,
            LocalSlot::Direct(_) => panic!("LocalSlot::as_cell on non-captured local"),
        }
    }
}

/// Call frame for function invocations.
#[derive(Clone)]
pub struct CallFrame {
    pub chunk: Rc<Chunk>,
    pub ip: usize,
    pub stack_base: usize,
    /// Local variable slots — a mix of Direct (non-captured) and Cell (captured).
    /// Non-captured locals avoid Rc<RefCell> overhead entirely.
    pub locals: Vec<LocalSlot>,
    /// Upvalue cells captured by this function's closure.
    pub upvalue_cells: Captures,
    /// Active `with`-scope chain for this lexical execution context.
    pub with_scopes: Vec<Rc<RefCell<JsObject>>>,
    /// Prefix length of `with_scopes` captured lexically when the function was
    /// created. Dynamic `EnterWith` scopes are appended after this prefix.
    pub captured_with_scope_len: usize,
    pub this_val: JsValue,
    /// `this` stands for the global object. Few functions called without a
    /// receiver use it, so it is looked up on the first use.
    global_this: bool,
    /// True when this frame was entered via `new Constructor()`.
    /// On Return, if the constructor returned a non-object, `this_val` is used instead.
    pub is_constructor: bool,
    /// Only a super() frame binds its return value to the enclosing this.
    bind_super_receiver: bool,
    /// All arguments passed to this call (used by rest params, `arguments` object, etc.).
    pub all_args: Vec<JsValue>,
    /// The function value currently executing (used by `LoadSelf` for named function exprs).
    pub self_ref: JsValue,
    /// The ECMAScript `new.target` value for constructor frames.
    pub new_target: JsValue,
    /// Where the machine code goes on after the call it made last.
    pub(crate) after: crate::native::After,
}

impl CallFrame {
    pub(crate) fn uses_global_this(&self) -> bool {
        self.global_this
    }
}

/// Exception handler for try-catch.
#[derive(Clone)]
pub struct TryHandler {
    pub catch_ip: usize,
    pub stack_depth: usize,
    pub frame_depth: usize,
}

#[derive(Clone)]
struct AsyncContinuation {
    frame: CallFrame,
    stack_snapshot: Vec<JsValue>,
    try_handlers: Vec<TryHandler>,
    target_promise: JsValue,
}

// ── The VM ──

/// Keep only weak handles to allocations in a disposable realm. Objects
/// that drop naturally are pruned on growth. The next sweep is proportional
/// to the live set, keeping the total work linear even on large documents.
struct RealmAllocationList<T> {
    handles: Vec<Weak<RefCell<T>>>,
    next_sweep: usize,
}

impl<T> RealmAllocationList<T> {
    fn new() -> Self {
        Self { handles: Vec::new(), next_sweep: 4096 }
    }

    fn remember(&mut self, value: &Rc<RefCell<T>>) {
        if self.handles.len() >= self.next_sweep {
            self.handles.retain(|handle| handle.strong_count() != 0);
            self.next_sweep = self.handles.len().saturating_mul(2).max(4096);
        }
        self.handles.push(Rc::downgrade(value));
    }
}

/// The answers of `typeof`, shared by all uses.
pub(crate) struct TypeNames([JsStr; 8]);

impl TypeNames {
    fn new() -> Self {
        Self(["undefined", "object", "boolean", "number", "string", "function", "symbol", "bigint"].map(JsStr::from))
    }

    pub(crate) fn of(&self, value: &JsValue) -> JsStr {
        let name = value.type_of();
        self.0.iter().find(|known| known.as_str() == name).cloned().unwrap_or_else(|| name.into())
    }
}

pub(crate) struct RealmAllocations {
    objects: RealmAllocationList<JsObject>,
    arrays: RealmAllocationList<JsArray>,
    functions: RealmAllocationList<JsFunction>,
}

/// Where a worker keeps its global object. No script can write this name.
const HIDDEN_WINDOW: &str = "\0window";

/// The JavaScript virtual machine.
pub struct Vm {
    /// Set to Some(Default::default()) to begin a per-VM dispatch trace.
    #[cfg(feature = "dispatch-profile")]
    pub profile: Option<profile::DispatchProfile>,
    realm_allocations: Option<RealmAllocations>,
    pub stack: Vec<JsValue>,
    pub frames: Vec<CallFrame>,
    /// Reuse storage across nested calls, never live cells or JS references.
    spare_locals: Vec<Vec<LocalSlot>>,
    pub(crate) names: crate::bytecode::SharedNames,
    /// Compiled scripts of this page and of earlier ones.
    pub(crate) library: Option<crate::library::Handle>,
    templates: templates::Templates,
    /// Room for machine code, and the runs of a function before it gets some.
    #[cfg(target_arch = "x86_64")]
    native_code: crate::native::Arena,
    #[cfg(target_arch = "x86_64")]
    pub(crate) native_after: u32,
    /// What `Symbol.species` of the built-in classes is, and its hidden name.
    species_getter: Option<(JsStr, JsValue)>,
    /// The getter that machine code found when it ended at a property.
    pub(crate) getter: Option<JsValue>,
    /// The function whose machine code gave control away last. It may still
    /// have to run its last instructions after its frame is gone.
    pub(crate) left_code: Option<Rc<Chunk>>,
    /// The same for a function that ran without a frame.
    pub(crate) left_leaf: Option<Rc<Chunk>>,
    /// The browser's global object once machine code has read a variable of
    /// it, for as long as the name `window` stands for it.
    pub(crate) window: JsValue,
    /// Shared by all functions without captured variables.
    no_captures: Captures,
    type_names: TypeNames,
    pub globals: Rc<RefCell<JsObject>>,
    /// Compiled regular expressions by source text.
    patterns: RefCell<native_regexp::Patterns>,
    pub try_handlers: Vec<TryHandler>,
    pub console_output: Vec<String>,
    pub engine_log: Vec<String>,
    pub object_proto: Rc<RefCell<JsObject>>,
    /// A script has created a Proxy, so prototype chains may contain one.
    pub(crate) proxies: bool,
    index_names: Vec<JsStr>,
    /// Some object has an array or a function as its prototype.
    pub(crate) foreign_prototypes: bool,
    pub array_proto: Rc<RefCell<JsObject>>,
    /// Indexed array access may omit prototype lookup only while both
    /// built-in prototypes still have their original property layouts.
    initial_array_shapes: (u32, u32),
    pub string_proto: Rc<RefCell<JsObject>>,
    pub symbol_proto: Rc<RefCell<JsObject>>,
    pub function_proto: Rc<RefCell<JsObject>>,
    /// Prototypes of async functions, generator functions and both at once.
    function_classes: [Option<Rc<RefCell<JsObject>>>; 3],
    pub number_proto: Rc<RefCell<JsObject>>,
    pub bigint_proto: Rc<RefCell<JsObject>>,
    pub boolean_proto: Rc<RefCell<JsObject>>,
    pub error_proto: Rc<RefCell<JsObject>>,
    /// Prototypes of the other error classes, by name.
    error_classes: Vec<(&'static str, Rc<RefCell<JsObject>>)>,
    /// Subject and groups of the newest match, see `RegExp.$1`.
    last_match: Option<(crate::text::JsStr, Vec<Option<(usize, usize)>>)>,
    pub regexp_proto: Rc<RefCell<JsObject>>,
    pub iterator_proto: Rc<RefCell<JsObject>>,
    /// Prototypes of the built-in iterators, see `iterators::Class`.
    iterator_classes: [Rc<RefCell<JsObject>>; 6],
    generators: BTreeMap<u64, native_generator::GeneratorFrame>,
    next_generator_id: u64,
    random_state: u64,
    joining_arrays: Vec<usize>,
    pub generator_proto: Rc<RefCell<JsObject>>,
    pub(super) async_generator_proto: Rc<RefCell<JsObject>>,
    pub typed_array_proto: Rc<RefCell<JsObject>>,
    pub(crate) array_buffer_proto: Rc<RefCell<JsObject>>,
    #[cfg(feature = "host")]
    debug_stack_ops: bool,
    pub step_limit: u64,
    pub(crate) debug_hook: Option<(u32, crate::StatementHook)>,
    cancellation: Option<Arc<AtomicBool>>,
    pub steps: u64,
    /// Number of steps at which to look at cancellation and the limit again.
    next_check: u64,
    pub userdata: *mut u8,
    /// Current `this` binding for the active native call.
    pub current_this: JsValue,
    /// Property name currently being resolved through a native accessor.
    pub current_property_name: JsStr,
    /// Target frame depth for re-entrant run() calls (0 = run to completion).
    pub run_target_depth: usize,
    /// Script of an outer realm is running: this realm's microtasks wait.
    pub microtasks_held: bool,
    /// Runs held microtasks of nested realms once the own queue is empty.
    pub microtask_checkpoint: Option<fn(&mut Vm)>,
    /// Pending exception set by native functions via `throw_native()`.
    /// Checked after every native call and turned into a VM-level throw.
    pub pending_exception: Option<JsValue>,
    /// Last unhandled exception (no try/catch caught it).
    /// Set by `handle_exception` when there is no handler.
    pub last_exception: Option<JsValue>,
    /// Set by a call instruction whose exception no handler of this run took.
    pub(crate) unwinding: bool,
    /// Set when a native call threw and control was already redirected into a
    /// JS catch handler. Internal helpers must stop normal execution in that case.
    pub control_flow_restored: bool,
    /// Pending generator yield: (value, ip, locals, stack_snapshot).
    /// Set by `Op::Yield` handler, consumed by `run_generator_step`.
    pub pending_generator_yield: Option<native_generator::GeneratorResult>,
    /// Pending generator start state captured after prologue/FDI but before the
    /// first body statement executes.
    pub pending_generator_start: Option<(usize, Vec<LocalSlot>, Vec<JsValue>)>,
    /// Event loop for microtask queue and timers.
    pub event_loop: event_loop::EventLoop,
    /// Tracks Rust-level call_value() re-entrancy depth (independent of JS frames).
    pub call_value_depth: usize,
    /// Module registry: maps module specifier → cached namespace object.
    /// Populated by `register_module_source()` / `register_module_object()`.
    /// Used by the `__import__()` built-in.
    pub module_registry: BTreeMap<String, JsValue>,
    /// Module source registry: maps module specifier → JS source text.
    /// When `__import__` is called for a specifier not yet in `module_registry`,
    /// it compiles and executes the source, caches the result, and returns it.
    /// Module source texts, interned behind `Rc`: hosts register the same
    /// module under several textual aliases — sharing one allocation lets
    /// alias lookups compare by pointer instead of re-scanning megabytes of
    /// bundle text on every import.
    pub module_sources: BTreeMap<String, alloc::rc::Rc<String>>,
    /// Base URLs of the modules currently being evaluated (innermost last).
    /// Relative import specifiers (`./x`, `../x`, `/x`) are resolved against
    /// the top entry, mirroring the HTML spec's module-script base URL.
    /// Empty strings mark modules whose absolute URL is unknown.
    /// Prototypes of the browser's NodeList and HTMLCollection arrays.
    pub list_prototypes: [Option<Rc<RefCell<JsObject>>>; 3],
    /// The zone of local times, read when a script needs it.
    time_zone: Option<native_zone::LocalZone>,
    /// Last resort for a global name, before it counts as undefined. The
    /// browser finds elements by their id here.
    pub named_global: Option<fn(&mut Vm, &str) -> Option<JsValue>>,
    /// The same for objects with a prototype marked by `NAMED_TAG`, such as
    /// the fields of a form.
    pub named_property: Option<fn(&mut Vm, &JsValue, &str) -> Option<JsValue>>,
    pub module_base_stack: Vec<String>,
    /// The language's own globals as they were before any script ran.
    pub intrinsics: Vec<(String, JsValue)>,
    /// Asked by `import()` for a module's absolute address. The host answers
    /// with a promise for the namespace when parts have to be loaded first.
    pub module_loader: Option<fn(&mut Vm, &str) -> Option<JsValue>>,
    pub(crate) module_jobs: Vec<Option<modules::Job>>,
    /// For each module being linked, the unfinished ones it imports.
    pub(crate) module_waits: Vec<Vec<JsValue>>,
    /// Text of the last regular expression call, see `Subject`.
    pub(crate) last_subject: Option<Rc<crate::regexp::Subject>>,
    /// The page's import map: specifiers (or prefixes ending in `/`) and
    /// the absolute addresses they stand for. `None` until it was read.
    pub import_map: Option<Vec<(String, String)>>,
    /// `import.meta` of every module that asked for it, by address.
    pub(crate) module_metas: BTreeMap<String, JsValue>,
    /// Nesting depth of active native constructor invocations entered via `new`.
    /// Needed because native built-ins like `String` are callable both as
    /// functions and constructors, so `current_this` alone is not enough.
    pub native_constructor_depth: usize,
    async_continuations: BTreeMap<usize, AsyncContinuation>,
    next_continuation_id: usize,
}

impl Vm {
    /// Named and computed assignments both invoke [[Set]]. A falsy trap
    /// result only becomes a TypeError in strict mode. A thrown error always
    /// propagates at the assignment site.
    fn proxy_assignment_error(
        &mut self,
        proxy: &JsValue,
        key: &str,
        value: &JsValue,
        receiver: &JsValue,
        strict: bool,
    ) -> Option<JsValue> {
        let written = native_proxy::proxy_set_for(self, proxy, key, value, receiver);
        if let Some(error) = self.pending_exception.take() {
            return Some(error);
        }
        match written {
            None => Some(self.make_type_error("Cannot set a property of a revoked proxy")),
            Some(false) if strict => Some(self.make_type_error("Proxy set trap returned false")),
            _ => None,
        }
    }

    /// Opt in before running scripts in an isolated child document. A
    /// callback may capture a vnode that points back to the callback. Once
    /// removed from the tree these cycles cannot be reached from globals.
    pub fn track_realm_allocations(&mut self) {
        self.realm_allocations.get_or_insert_with(|| RealmAllocations {
            objects: RealmAllocationList::new(),
            arrays: RealmAllocationList::new(),
            functions: RealmAllocationList::new(),
        });
    }

    /// Track native objects whose asynchronous results can refer back to them.
    pub fn track_realm_object(&mut self, value: &JsValue) {
        if let (Some(realm), JsValue::Object(object)) = (&mut self.realm_allocations, value) {
            realm.objects.remember(object);
        }
    }

    /// Hand off remaining cycles for unlinking by the owning realm at
    /// destruction. This never invalidates user-visible handles by itself.
    pub fn take_realm_allocations(&mut self, roots: &mut Vec<JsValue>) {
        let Some(allocations) = self.realm_allocations.take() else { return };
        for proto in self.function_classes.iter().flatten() {
            roots.push(JsValue::Object(proto.clone()));
        }
        roots.extend(allocations.objects.handles.into_iter().filter_map(|h| h.upgrade()).map(JsValue::Object));
        roots.extend(allocations.arrays.handles.into_iter().filter_map(|h| h.upgrade()).map(JsValue::Array));
        roots.extend(allocations.functions.handles.into_iter().filter_map(|h| h.upgrade()).map(JsValue::Function));
    }

    pub fn new() -> Self {
        let mut vm = Vm {
            #[cfg(feature = "dispatch-profile")]
            profile: None,
            realm_allocations: None,
            stack: Vec::with_capacity(256),
            frames: Vec::new(),
            spare_locals: Vec::new(),
            getter: None,
            species_getter: None,
            left_code: None,
            left_leaf: None,
            window: JsValue::Undefined,
            names: Default::default(),
            library: None,
            templates: Default::default(),
            #[cfg(target_arch = "x86_64")]
            native_code: Default::default(),
            #[cfg(all(target_arch = "x86_64", not(feature = "host")))]
            native_after: crate::native::WARM,
            #[cfg(all(target_arch = "x86_64", feature = "host"))]
            native_after: std::env::var("LIBJS_NATIVE_AFTER").ok().and_then(|n| n.parse().ok()).unwrap_or(crate::native::WARM),
            no_captures: Captures::default(),
            type_names: TypeNames::new(),
            patterns: Default::default(),
            globals: Rc::new(RefCell::new(JsObject::new())),
            try_handlers: Vec::new(),
            console_output: Vec::new(),
            engine_log: Vec::new(),
            joining_arrays: Vec::new(),
            object_proto: Rc::new(RefCell::new(JsObject::new())),
            proxies: false,
            index_names: Vec::new(),
            foreign_prototypes: false,
            array_proto: Rc::new(RefCell::new(JsObject::new())),
            initial_array_shapes: (0, 0),
            string_proto: Rc::new(RefCell::new(JsObject::new())),
            symbol_proto: Rc::new(RefCell::new(JsObject::new())),
            function_proto: Rc::new(RefCell::new(JsObject::new())),
            function_classes: [None, None, None],
            number_proto: Rc::new(RefCell::new(JsObject::new())),
            bigint_proto: Rc::new(RefCell::new(JsObject::new())),
            boolean_proto: Rc::new(RefCell::new(JsObject::new())),
            error_proto: Rc::new(RefCell::new(JsObject::new())),
            error_classes: Vec::new(),
            last_match: None,
            regexp_proto: Rc::new(RefCell::new(JsObject::new())),
            iterator_proto: Rc::new(RefCell::new(JsObject::new())),
            iterator_classes: core::array::from_fn(|_| Rc::new(RefCell::new(JsObject::new()))),
            generators: BTreeMap::new(),
            next_generator_id: 1,
            random_state: 12345678901234567,
            generator_proto: Rc::new(RefCell::new(JsObject::new())),
            async_generator_proto: Rc::new(RefCell::new(JsObject::new())),
            typed_array_proto: Rc::new(RefCell::new(JsObject::new())),
            array_buffer_proto: Rc::new(RefCell::new(JsObject::new())),
            #[cfg(feature = "host")]
            debug_stack_ops: std::env::var_os("LIBJS_DEBUG_STACK_OPS").is_some(),
            step_limit: u64::MAX,
            debug_hook: None,
            cancellation: None,
            steps: 0,
            next_check: STEP_CHECK_INTERVAL,
            userdata: core::ptr::null_mut(),
            current_this: JsValue::Undefined,
            current_property_name: String::new().into(),
            run_target_depth: 0,
            microtasks_held: false,
            microtask_checkpoint: None,
            pending_exception: None,
            last_exception: None,
            unwinding: false,
            control_flow_restored: false,
            pending_generator_yield: None,
            pending_generator_start: None,
            event_loop: event_loop::EventLoop::new(),
            call_value_depth: 0,
            module_registry: BTreeMap::new(),
            module_sources: BTreeMap::new(),
            list_prototypes: [None, None, None],
            time_zone: None,
            named_global: None,
            named_property: None,
            module_base_stack: Vec::new(),
            import_map: None,
            last_subject: None,
            module_loader: None,
            module_jobs: Vec::new(),
            module_waits: Vec::new(),
            intrinsics: Vec::new(),
            module_metas: BTreeMap::new(),
            native_constructor_depth: 0,
            async_continuations: BTreeMap::new(),
            next_continuation_id: 0,
        };
        vm.init_prototypes();
        vm.init_globals();
        // ES2023 §19: properties of the global object are not enumerable.
        vm.globals.borrow_mut().properties.values_mut().for_each(|p| p.enumerable = false);
        vm.initial_array_shapes = (vm.array_proto.borrow().shape(), vm.object_proto.borrow().shape());
        vm.log_engine("[libjs] VM initialized");
        vm
    }

    /// Discard bytecode work for a document that no longer exists.
    /// No DOM or VM state is accessed by the thread setting the flag.
    pub fn set_cancellation(&mut self, signal: Option<Arc<AtomicBool>>) {
        self.cancellation = signal;
    }

    fn cancelled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    pub fn set_step_limit(&mut self, limit: u64) {
        self.step_limit = limit;
    }

    pub fn is_in_constructor_call(&self) -> bool {
        self.native_constructor_depth > 0
    }

    pub fn make_bound_native_callback(
        name: &str,
        native: fn(&mut Vm, &[JsValue]) -> JsValue,
        bound_args: Vec<JsValue>,
    ) -> JsValue {
        JsValue::Function(Rc::new(RefCell::new(JsFunction {
            name: Some(String::from(name).into()),
            kind: FnKind::Native(native),
            object_proto: None,
            this_binding: None,
            upvalues: Captures::default(),
            prototype: None,
            own_props: Default::default(),
            arity: None,
            extras: crate::value::FunctionExtras::arguments(bound_args),
        })))
    }

    fn register_async_continuation(
        &mut self,
        frame: CallFrame,
        stack_snapshot: Vec<JsValue>,
        try_handlers: Vec<TryHandler>,
        target_promise: JsValue,
    ) -> usize {
        let id = self.next_continuation_id;
        self.next_continuation_id = id.wrapping_add(1);
        self.async_continuations.insert(id, AsyncContinuation {
            frame,
            stack_snapshot,
            try_handlers,
            target_promise,
        });
        id
    }

    fn resume_async_continuation(&mut self, id: usize, value: JsValue, rejected: bool) {
        let Some(mut cont) = self.async_continuations.remove(&id) else {
            return;
        };

        let saved_stack = core::mem::take(&mut self.stack);
        let saved_frames = core::mem::take(&mut self.frames);
        let saved_try_handlers = core::mem::take(&mut self.try_handlers);
        let saved_target = self.run_target_depth;

        cont.frame.stack_base = 0;
        self.stack = cont.stack_snapshot;
        self.try_handlers = cont.try_handlers;
        self.frames.push(cont.frame);
        self.run_target_depth = 0;

        let result = if rejected {
            if self.handle_exception(value) {
                self.run()
            } else {
                let exc = self.last_exception.take().unwrap_or(JsValue::Undefined);
                native_promise::make_rejected_promise(self, exc)
            }
        } else {
            self.stack.push(value);
            self.run()
        };
        native_promise::settle_chained_result(self, &cont.target_promise, result);

        self.stack = saved_stack;
        self.frames = saved_frames;
        self.try_handlers = saved_try_handlers;
        self.run_target_depth = saved_target;
    }

    fn coerce_property_key(&mut self, val: JsValue) -> Option<JsStr> {
        let key_val = match &val {
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
                self.to_primitive_for_op(val, "string")
            }
            _ => val,
        };
        if self.pending_exception.is_some() {
            return None;
        }
        Some(match key_val {
            JsValue::String(s) => s,
            other => other.to_js_string().into(),
        })
    }

    fn property_key_error_hint(val: &JsValue) -> String {
        match val {
            JsValue::Empty => String::new(),
            JsValue::Undefined => String::from("undefined"),
            JsValue::Null => String::from("null"),
            JsValue::Bool(true) => String::from("true"),
            JsValue::Bool(false) => String::from("false"),
            JsValue::Number(n) => format_number(*n),
            JsValue::String(s) => s.clone().into(),
            JsValue::BigInt(bi) => {
                let mut s = bi.to_string_radix(10);
                s.push('n');
                s
            }
            JsValue::Object(_) | JsValue::Array(_) => String::from("[object Object]"),
            JsValue::Function(_) => String::from("[function]"),
        }
    }

    fn mangle_private_name(name: &str) -> String {
        alloc::format!("__private_slot_{}", name)
    }

    fn is_private_name(name: &str) -> bool {
        name.starts_with('#') && name.len() > 1
    }

    fn is_nullish_safe_probe_key(name: &str) -> bool {
        name.starts_with("__symbol__")
            || matches!(
                name,
                "valueOf"
                    | "toString"
                    | "addEventListener"
                    | "removeEventListener"
                    | "attachEvent"
                    | "detachEvent"
                    | "addListener"
                    | "removeListener"
            )
    }

    fn close_iterator_on_abrupt(&mut self, iter: &JsValue, original_exc: JsValue) -> JsValue {
        let return_fn = self.get_property_invoking_getter(iter, "return");
        if let Some(close_exc) = self.last_exception.take() {
            return close_exc;
        }
        if let Some(close_exc) = self.pending_exception.take() {
            return close_exc;
        }
        if matches!(return_fn, JsValue::Undefined | JsValue::Null) {
            return original_exc;
        }
        if !return_fn.is_function() {
            return self.make_type_error("IteratorClose return method is not callable");
        }

        let result = self.call_value(&return_fn, &[], iter.clone());
        let close_threw = self
            .last_exception
            .take()
            .or_else(|| self.pending_exception.take());

        // Per IteratorClose, an original throw completion wins over errors from
        // the return() call itself once return() has been invoked.
        if !matches!(original_exc, JsValue::Undefined) {
            return original_exc;
        }

        if let Some(close_exc) = close_threw {
            return close_exc;
        }
        if !matches!(
            result,
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
        ) {
            return self.make_type_error("IteratorClose return() must return an object");
        }
        original_exc
    }

    fn is_active_iterator_candidate(&self, val: &JsValue) -> bool {
        match val {
            JsValue::Object(obj) => {
                if obj.borrow().internal_tag.as_deref() == Some("__iterator__") {
                    return true;
                }
                self.get_property_with_proto(val, "next").is_function()
            }
            JsValue::Array(_) | JsValue::Function(_) => {
                self.get_property_with_proto(val, "next").is_function()
            }
            _ => false,
        }
    }

    fn close_iterators_in_stack_range(&mut self, start: usize) {
        if start >= self.stack.len() {
            return;
        }
        let values: Vec<JsValue> = self.stack[start..].to_vec();
        for val in values.iter().rev() {
            if !self.is_active_iterator_candidate(val) {
                continue;
            }
            let _ = self.close_iterator_on_abrupt(val, JsValue::Undefined);
            let _ = self.pending_exception.take();
            let _ = self.last_exception.take();
        }
    }

    /// See `Protos::plain_array`.
    #[inline]
    fn plain_array(&self, array: &JsArray) -> bool {
        self.protos().plain_array(array)
    }

    /// NodeList and its relatives are kept as arrays but are none for scripts.
    pub(crate) fn is_list_prototype(&self, proto: &Rc<RefCell<JsObject>>) -> bool {
        let mut at = Some(proto.clone());
        while let Some(object) = at {
            if self.list_prototypes.iter().flatten().any(|list| Rc::ptr_eq(list, &object)) {
                return true;
            }
            at = object.borrow().prototype.clone();
        }
        false
    }

    /// The numeric key must stringify to the same canonical array index.
    /// This admits -0 as 0, excluding fractions, NaN and 2^32 - 1.
    #[inline]
    /// The value of an object literal without properties.
    pub(crate) fn plain_object(prototype: &Rc<RefCell<JsObject>>, realm: &mut Option<RealmAllocations>) -> JsValue {
        let object = JsObject::allocate(Some(prototype.clone()));
        if let Some(realm) = realm {
            realm.objects.remember(&object);
        }
        JsValue::Object(object)
    }

    pub(crate) fn numeric_array_index(key: &JsValue) -> Option<usize> {
        let JsValue::Number(n) = key else { return None };
        let index = *n as usize;
        (index <= MAX_ARRAY_INDEX && index as f64 == *n).then_some(index)
    }

    /// Create a local-slot vector for a chunk.  Non-captured locals get
    /// `LocalSlot::Direct` (zero heap alloc), captured locals get
    /// `LocalSlot::Cell` (shared Rc<RefCell> for closure capture).
    pub fn make_locals(chunk: &Chunk) -> Vec<LocalSlot> {
        let mut locals = Vec::new();
        Self::init_locals(&mut locals, chunk, core::iter::empty());
        locals
    }

    /// Initialize once, moving available arguments into their positional
    /// slots. Extra arguments never overwrite body locals. Captures always
    /// get fresh cells, even when reusing the vector's backing allocation.
    fn init_locals(
        locals: &mut Vec<LocalSlot>,
        chunk: &Chunk,
        mut args: impl Iterator<Item = JsValue>,
    ) {
        debug_assert!(locals.is_empty());
        Self::reserve_locals(locals, chunk.local_count as usize);
        locals.extend((0..chunk.local_count as usize).map(|i| {
            let argument = if i < chunk.parameter_slots as usize {
                args.next()
            } else {
                None
            };
            let initial = argument.unwrap_or_else(|| {
                if chunk.local_starts_tdz.get(i) == Some(&true) {
                    JsValue::Empty
                } else {
                    JsValue::Undefined
                }
            });
            if chunk.captured_locals.get(i) == Some(&true) {
                LocalSlot::Cell(Rc::new(CapturedCell::new(initial)))
            } else {
                LocalSlot::Direct(initial)
            }
        }));
    }

    /// Lists of locals kept for further calls. Components call each other
    /// some dozen levels deep.
    const SPARE_LOCALS: usize = 64;

    /// Make room in a list that later calls will use again, so not for this
    /// function alone.
    #[inline]
    fn reserve_locals(locals: &mut Vec<LocalSlot>, count: usize) {
        if locals.capacity() < count {
            locals.reserve_exact(count.next_multiple_of(16));
        }
    }

    /// Give a captured local its cell and mark one that is not initialized
    /// yet. The slot holds the argument if there are `given` more than `at`.
    #[inline]
    fn begin_special_local(slot: &mut LocalSlot, chunk: &Chunk, at: usize, given: usize) {
        if at >= given && chunk.local_starts_tdz.get(at) == Some(&true) {
            *slot = LocalSlot::Direct(JsValue::Empty);
        }
        if chunk.captured_locals.get(at) == Some(&true) {
            if let LocalSlot::Direct(value) = slot {
                let value = core::mem::replace(value, JsValue::Undefined);
                *slot = LocalSlot::Cell(Rc::new(CapturedCell::new(value)));
            }
        }
    }

    /// Release the values of a finished call. Most own nothing.
    #[inline]
    fn clear_locals(locals: &mut Vec<LocalSlot>) {
        let count = locals.len();
        // SAFETY: Each value is released once, after it left the list.
        unsafe {
            locals.set_len(0);
            let start = locals.as_mut_ptr();
            for at in 0..count {
                let slot = start.add(at);
                if !matches!(&*slot, LocalSlot::Direct(
                    JsValue::Empty | JsValue::Undefined | JsValue::Null | JsValue::Bool(_) | JsValue::Number(_)))
                {
                    core::ptr::drop_in_place(slot);
                }
            }
        }
    }

    /// What to run for this function. Compiles it before its first call.
    fn callable_kind(&mut self, function: &Rc<RefCell<JsFunction>>) -> FnKind {
        let waiting = match &function.borrow().kind {
            FnKind::Bytecode(chunk) if chunk.pending.is_some() => chunk.clone(),
            kind => return kind.clone(),
        };
        let kind = FnKind::Bytecode(waiting.ready(&mut self.names));
        function.borrow_mut().kind = kind.clone();
        kind
    }

    /// The property name of an index. The small ones are made once.
    fn index_name(&mut self, index: usize) -> JsStr {
        if index >= 32 {
            return alloc::format!("{index}").into();
        }
        while self.index_names.len() <= index {
            self.index_names.push(alloc::format!("{}", self.index_names.len()).into());
        }
        self.index_names[index].clone()
    }

    /// Keep a full copy only if the compiler retained the arguments prologue.
    fn call_prologue(chunk: &Chunk, args: &[JsValue]) -> (usize, Vec<JsValue>) {
        if chunk.call_entry == 0 {
            (0, args.to_vec())
        } else {
            (chunk.call_entry, Vec::new())
        }
    }

    /// Extra arguments remain available to `arguments` and rest parameters
    /// via CallFrame::all_args. They must never initialise body locals.
    fn make_call_locals(chunk: &Chunk, args: &[JsValue]) -> Vec<LocalSlot> {
        let mut locals = Vec::new();
        Self::init_locals(&mut locals, chunk, args.iter().cloned());
        locals
    }

    /// As `make_call_locals`, reusing the storage of a finished call.
    fn call_locals(&mut self, chunk: &Chunk, args: &[JsValue]) -> Vec<LocalSlot> {
        let mut locals = self.spare_locals.pop().unwrap_or_default();
        Self::init_locals(&mut locals, chunk, args.iter().cloned());
        locals
    }

    /// Signal an exception from a native Rust function.
    ///
    /// The exception is stored in `pending_exception` and processed by
    /// `invoke_function`/`new_object` after the native call returns.
    pub fn throw_native(&mut self, val: JsValue) {
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_NATIVE_THROW").is_some() {
            let name = val.get_property("name").to_js_string();
            let message = val.get_property("message").to_js_string();
            let callers = self
                .frames
                .iter()
                .rev()
                .take(8)
                .map(|frame| {
                    alloc::format!(
                        "{}@{}",
                        frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()),
                        frame.ip
                    )
                })
                .collect::<Vec<_>>()
                .join(" <- ");
            std::eprintln!(
                "[libjs-debug] native throw: {}: {} this={} stack=[{}]",
                name,
                message,
                self.current_this.to_js_string(),
                callers
            );
        }
        self.pending_exception = Some(val);
    }

    /// Create a `TypeError` object (for use in native function throws).
    pub fn make_syntax_error(&self, message: &str) -> JsValue {
        native_error::make(self, "SyntaxError", message)
    }

    pub fn make_type_error(&self, message: &str) -> JsValue {
        native_error::make(self, "TypeError", message)
    }

    /// Create a generic `Error` object.
    pub fn make_error(&self, message: &str) -> JsValue {
        native_error::make(self, "Error", message)
    }

    /// Create a `RangeError` object.
    pub fn make_range_error(&self, message: &str) -> JsValue {
        native_error::make(self, "RangeError", message)
    }

    /// Create a `URIError` object.
    pub fn make_uri_error(&self, message: &str) -> JsValue {
        native_error::make(self, "URIError", message)
    }

    /// Create a `ReferenceError` object.
    pub fn make_reference_error(&self, message: &str) -> JsValue {
        native_error::make(self, "ReferenceError", message)
    }

    /// Build a V8-style stack trace string from the current call frames.
    fn make_stack_trace(&self, error_name: &str, message: &str) -> String {
        let mut s = format!("{}: {}", error_name, message);
        for frame in self.frames.iter().rev().take(10) {
            let fname = frame.chunk.name.as_ref().map_or("<anonymous>", |n| n.as_str());
            s.push_str("\n    at ");
            s.push_str(fname);
            // Append line number if available from the line_map.
            let ip = if frame.ip > 0 { frame.ip - 1 } else { 0 };
            if let Some(&line) = frame.chunk.line_map.get(ip) {
                if line > 0 {
                    s.push_str(&format!(" (line {})", line));
                }
            }
        }
        s
    }

    fn frame_stack_summary(&self, max_frames: usize) -> String {
        let mut stack_info = String::new();
        for (fi, frame) in self.frames.iter().rev().take(max_frames).enumerate() {
            let fname = frame.chunk.name.as_ref().map_or("(anon)", |n| n.as_str());
            if fi > 0 {
                stack_info.push_str(" <- ");
            }
            stack_info.push_str(fname);
        }
        stack_info
    }

    fn describe_exception(&self, val: &JsValue) -> String {
        match val {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                let name = match o.get("name") {
                    JsValue::String(s) => s,
                    _ => String::from("Error").into(),
                };
                let msg = match o.get("message") {
                    JsValue::String(s) => s,
                    _ => String::from("(no message)").into(),
                };
                if let JsValue::String(stack) = o.get("stack") {
                    let first_stack_line = stack.lines().nth(1).unwrap_or("");
                    if !first_stack_line.is_empty() {
                        return format!("{}: {} [{}]", name, msg, first_stack_line.trim());
                    }
                }
                format!("{}: {}", name, msg)
            }
            JsValue::String(s) => format!("String throw: {}", s),
            JsValue::Bool(_) | JsValue::Number(_) | JsValue::Null => format!("{:?}", val),
            _ => val.to_js_string(),
        }
    }

    pub fn execute(&mut self, mut chunk: Chunk) -> JsValue {
        self.names.adopt(&mut chunk);
        self.execute_shared(Rc::new(chunk))
    }

    /// Run a script whose names are known to the engine.
    pub(crate) fn execute_shared(&mut self, chunk: Rc<Chunk>) -> JsValue {
        self.steps = 0;
        self.next_check = STEP_CHECK_INTERVAL;
        self.last_exception = None;
        self.pending_exception = None;
        let locals = Self::make_locals(&chunk);
        let global_this = self.global_this_value();
        let frame = CallFrame {
            chunk: chunk.clone(),
            ip: 0,
            stack_base: self.stack.len(),
            locals,
            upvalue_cells: self.no_captures.clone(),
            with_scopes: Vec::new(),
            captured_with_scope_len: 0,
            this_val: global_this,
            global_this: false,
            is_constructor: false,
            bind_super_receiver: false,
            all_args: Vec::new(),
            self_ref: JsValue::Undefined,
            new_target: JsValue::Undefined,
            after: Default::default(),
        };
        let stack_base = frame.stack_base;
        let frame_base = self.frames.len();
        let handler_base = self.try_handlers.len();
        let target = core::mem::replace(&mut self.run_target_depth, frame_base);
        self.frames.push(frame);
        let result = self.run();
        self.run_target_depth = target;
        // Return also pushes a copy onto the operand stack for a bytecode
        // caller. The embedding API already owns the result. Release that
        // copy and any interrupted frames before dispatching microtasks.
        self.stack.truncate(stack_base);
        self.frames.truncate(frame_base);
        self.try_handlers.truncate(handler_base);
        // Drain microtask queue after script execution
        self.drain_microtasks();
        result
    }

    /// Drain all pending microtasks (Promise callbacks, queueMicrotask).
    ///
    /// The host can hold them while script of another realm is on the stack,
    /// and joins the queues of nested realms through `microtask_checkpoint`.
    pub fn drain_microtasks(&mut self) {
        if self.microtasks_held {
            return;
        }
        let mut safety = 0u32;
        loop {
            while let Some(task) = self.event_loop.pop_microtask() {
                if self.cancelled() {
                    return;
                }
                // Use call_value (not invoke_function) so bytecode callbacks are
                // executed re-entrantly — invoke_function only pushes a frame
                // without calling run(), which does nothing after the main loop exits.
                self.call_value(&task.callback, &task.args, JsValue::Undefined);
                safety += 1;
                if safety > 10000 {
                    return;
                } // prevent infinite microtask loop
            }
            let Some(checkpoint) = self.microtask_checkpoint else { return };
            checkpoint(self);
            if !self.event_loop.has_microtasks() {
                return;
            }
        }
    }

    /// Enqueue a microtask (called by Promise .then resolution).
    pub fn enqueue_microtask(&mut self, callback: JsValue, args: Vec<JsValue>) {
        self.event_loop.enqueue_microtask(callback, args);
    }

    /// Advance the event loop by `dt_ms` milliseconds.
    ///
    /// Fires any due timers (setTimeout/setInterval) and drains the
    /// microtask queue after each one — implementing the ECMAScript
    /// event loop semantics: one macrotask → drain all microtasks → next
    /// macrotask.
    ///
    /// Returns the number of timer callbacks that fired.
    pub fn tick(&mut self, dt_ms: u32) -> usize {
        let fired = self.event_loop.tick(dt_ms);
        let count = fired.len();
        for task in fired {
            self.call_value(&task.callback, &task.args, JsValue::Undefined);
            self.drain_microtasks();
        }
        count
    }

    /// Run the event loop until no microtasks and no pending timers remain,
    /// or a safety limit is reached.  Useful after `execute()` to let
    /// async code (Promises, setTimeout-based state machines) complete.
    ///
    /// `max_rounds` caps the number of 1ms-tick iterations (default: 10000,
    /// i.e. simulates up to 10 seconds of wall time).
    pub fn run_event_loop(&mut self, max_rounds: u32) {
        for _ in 0..max_rounds {
            self.drain_microtasks();
            if !self.event_loop.has_microtasks() && !self.event_loop.has_pending_timers() {
                break;
            }
            self.tick(1);
        }
        // Final drain.
        self.drain_microtasks();
    }

    pub fn set_global(&mut self, name: &str, value: JsValue) {
        self.window_may_change(name);
        let mut globals = self.globals.borrow_mut();
        // Interface objects are not enumerable (WebIDL §3.7.3).
        let interface = matches!(value, JsValue::Function(_))
            && name.starts_with(|c: char| c.is_ascii_uppercase())
            && !globals.properties.contains_key(name);
        if interface {
            globals.set_hidden(String::from(name), value);
        } else {
            globals.set(String::from(name), value);
        }
    }

    #[inline]
    fn window_may_change(&mut self, name: &str) {
        if name == "window" {
            self.window = JsValue::Undefined;
        }
    }

    /// The browser's global object, which holds its interfaces.
    fn browser_global(&self) -> JsValue {
        let globals = self.globals.borrow();
        let window = globals.properties.get("window").or_else(|| globals.properties.get(HIDDEN_WINDOW));
        window.map_or(JsValue::Undefined, |property| property.value.clone())
    }

    /// Workers have the global object of a browser, but no name `window`.
    /// Natives still find it with [`Vm::get_global`].
    pub fn hide_window(&mut self) {
        self.window = JsValue::Undefined;
        let window = self.browser_global();
        if let JsValue::Object(object) = &window {
            object.borrow_mut().properties.remove("window");
            object.borrow_mut().invalidate_shape();
        }
        let mut globals = self.globals.borrow_mut();
        globals.properties.remove("window");
        globals.set_hidden(String::from(HIDDEN_WINDOW), window);
        globals.invalidate_shape();
    }

    pub fn get_global(&mut self, name: &str) -> JsValue {
        if self.globals.borrow().has(name) {
            return self.globals.borrow().get(name);
        }
        if name == "window" {
            return self.browser_global();
        }
        self.browser_window_global_get(name)
            .unwrap_or(JsValue::Undefined)
    }

    /// Fast path for repeated global reads at one bytecode site.
    ///
    /// Modern JS bundles hit global names constantly.  Without this, every
    /// `LoadGlobal` pays at least one `BTreeMap` lookup and often a full
    /// prototype walk.  The existing per-op IC table is safe to reuse here:
    /// global writes that add/delete names bump the global object's shape, and
    /// value-only writes are observed because the cache re-reads the holder.
    fn try_load_global_ic(&mut self, frame_idx: usize, ip: usize, name: &str) -> Option<JsValue> {
        if Self::is_private_name(name) {
            return None;
        }
        if let Some(value) = self.frames[frame_idx].chunk.inline_caches.borrow().get(ip)
            .and_then(|cache| ic_get_prop_named(cache, &self.globals, name))
        {
            return Some(value);
        }

        let (val, holder_opt) = lookup_property_with_holder(&self.globals, name);
        if let Some(holder) = holder_opt {
            self.update_global_ic(frame_idx, ip, &holder);
            return Some(val);
        }

        // Browser globals often live on `window` rather than directly on the
        // VM global object.  Cache those too, guarded by the global object's
        // shape so a later direct global declaration shadows correctly.
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = window {
            let (val, holder_opt) = lookup_property_with_holder(&window_obj, name);
            if let Some(holder) = holder_opt {
                self.update_global_ic(frame_idx, ip, &holder);
                return Some(val);
            }
        }

        None
    }

    fn update_global_ic(&self, frame_idx: usize, ip: usize, holder: &Rc<RefCell<JsObject>>) {
        let recv_shape = self.globals.borrow().shape();
        let holder_shape = holder.borrow().shape();
        let ic_table = self.frames[frame_idx].chunk.inline_caches.clone();
        let mut slots = ic_table.borrow_mut();
        if slots.is_empty() {
            slots.resize(self.frames[frame_idx].chunk.code.len(), crate::bytecode::PropCache::empty());
        }
        if let Some(slot) = slots.get_mut(ip) {
            slot.recv_shape = recv_shape;
            slot.holder_shape = holder_shape;
            slot.holder = Some(Rc::downgrade(holder));
        }
    }

    fn browser_window_global_has(&self, name: &str) -> bool {
        if matches!(name, "window" | "self" | "globalThis") || Self::is_vm_intrinsic_global(name) {
            return false;
        }
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = window {
            return window_obj.borrow().has(name);
        }
        false
    }

    /// The window and the engine both hold the global variables. Remove what
    /// was deleted from the window here as well.
    pub(crate) fn forget_global(&mut self, object: &JsValue, name: &str, deleted: bool) {
        let (true, JsValue::Object(object)) = (deleted, object) else { return };
        if Self::is_vm_intrinsic_global(name) || matches!(name, "window" | "self" | "globalThis" | "document") {
            return;
        }
        if matches!(self.browser_global(), JsValue::Object(window) if Rc::ptr_eq(&window, object)) {
            self.globals.borrow_mut().delete(name);
        }
    }

    fn browser_window_global_get(&mut self, name: &str) -> Option<JsValue> {
        if matches!(name, "window" | "self" | "globalThis") || Self::is_vm_intrinsic_global(name) {
            return None;
        }
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = &window {
            if window_obj.borrow().has(name) {
                return Some(self.get_property_invoking_getter(&window, name));
            }
        }
        None
    }

    fn find_named_global(&mut self, name: &str) -> Option<JsValue> {
        self.named_global.and_then(|find| find(self, name))
    }

    /// Plain data on the browser's global object, without a `with` scope.
    /// Everything else takes the complete lookup.
    #[inline]
    fn window_global(&self, frame_idx: usize, name_idx: u16) -> Option<JsValue> {
        let frame = &self.frames[frame_idx];
        if !frame.with_scopes.is_empty() {
            return None;
        }
        let Constant::String(name) = &frame.chunk.constants[name_idx as usize] else {
            return None;
        };
        Self::window_data(&self.globals, name)
    }

    #[inline]
    pub(crate) fn window_data(globals: &Rc<RefCell<JsObject>>, name: &JsStr) -> Option<JsValue> {
        let globals = globals.borrow();
        let window = globals.properties.get("window").or_else(|| globals.properties.get(HIDDEN_WINDOW))?;
        let JsValue::Object(window) = &window.value else {
            return None;
        };
        let window = window.borrow();
        let property = window.properties.get_key(name)?;
        if property.is_accessor()
            || matches!(name.as_str(), "window" | "self" | "globalThis")
            || Self::is_vm_intrinsic_global(name)
        {
            return None;
        }
        Some(property.value.clone())
    }

    fn is_vm_intrinsic_global(name: &str) -> bool {
        name.starts_with("__") && matches!(name, "__import__" | "__dynamic_import__" | "__import_from__"
            | "__import_meta__" | "__import_wait__" | "__reexport__" | "__exports__")
    }

    fn browser_window_global_set(&mut self, name: &str, value: &JsValue) {
        if matches!(name, "window" | "self" | "globalThis") {
            return;
        }
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = &window {
            let setter = window_obj.borrow().properties.get(name).and_then(|p| p.setter().cloned());
            if let Some(setter) = setter {
                let outer = core::mem::replace(&mut self.current_property_name, String::from(name).into());
                self.call_value(&setter, &[value.clone()], window.clone());
                self.current_property_name = outer;
                return;
            }
            window_obj
                .borrow_mut()
                .set(String::from(name), value.clone());
        }
    }

    /// `this` of a frame, see `CallFrame::global_this`.
    fn frame_this(&mut self, frame_idx: usize) -> JsValue {
        if self.frames[frame_idx].global_this {
            let global = self.global_this_value();
            let frame = &mut self.frames[frame_idx];
            frame.this_val = global;
            frame.global_this = false;
        }
        self.frames[frame_idx].this_val.clone()
    }

    fn global_this_value(&self) -> JsValue {
        let configured = self.globals.borrow().get("globalThis");
        if !configured.is_undefined() {
            configured
        } else {
            JsValue::Object(self.globals.clone())
        }
    }

    // A with-environment performs HasProperty, including proxy traps, before
    // reading a name. Keep no frame or object borrow across callbacks. A
    // throwing trap must not let resolution fall through to an outer scope.
    fn with_binding(
        &mut self, frame_idx: usize, name: &str, captured: bool,
    ) -> Result<Option<JsValue>, ()> {
        let Some(frame) = self.frames.get(frame_idx) else { return Ok(None) };
        let boundary = frame.captured_with_scope_len;
        let range = if captured { 0..boundary } else { boundary..frame.with_scopes.len() };
        for idx in range.rev() {
            let scope = JsValue::Object(self.frames[frame_idx].with_scopes[idx].clone());
            if !self.has_property(&scope, name).ok_or(())? {
                continue;
            }
            let hidden = self.get_property_invoking_getter(
                &scope, native_symbol::WELL_KNOWN_UNSCOPABLES,
            );
            if self.pending_exception.is_some() {
                return Err(());
            }
            if matches!(hidden, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
                let excluded = self.get_property_invoking_getter(&hidden, name).to_boolean();
                if self.pending_exception.is_some() {
                    return Err(());
                }
                if excluded {
                    continue;
                }
            }
            return Ok(Some(scope));
        }
        Ok(None)
    }

    fn with_scope_get(&mut self, frame_idx: usize, name: &str, captured: bool) -> Option<JsValue> {
        match self.with_binding(frame_idx, name, captured) {
            Ok(Some(scope)) => Some(match self.get_property_invoking_getter(&scope, name) {
                JsValue::Undefined if self.pending_exception.is_none() =>
                    self.find_named_property(&scope, name).unwrap_or(JsValue::Undefined),
                value => value,
            }),
            Ok(None) => None,
            Err(()) => Some(JsValue::Undefined),
        }
    }

    fn with_scope_set(&mut self, frame_idx: usize, name: &str, val: &JsValue, captured: bool) -> bool {
        let scope = match self.with_binding(frame_idx, name, captured) {
            Ok(Some(scope)) => scope,
            Ok(None) => return false,
            Err(()) => return true,
        };
        // A with statement is always non-strict. A false set trap does not
        // throw or create a global binding.
        if matches!(&scope, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG)) {
            native_proxy::proxy_set(self, &scope, name, val);
        } else if let Some(setter) = self.find_setter(&scope, name) {
            let previous = core::mem::replace(&mut self.current_property_name, String::from(name).into());
            self.call_value(&setter, &[val.clone()], scope);
            self.current_property_name = previous;
        } else {
            scope.set_property(String::from(name), val.clone());
        }
        true
    }

    /// The compiler knows the slot of a block binding, whose name is no
    /// longer listed once the block has ended.
    fn local_behind_with(&self, frame_idx: usize, name: &str, hint: u16) -> Option<u16> {
        if hint == crate::bytecode::NO_LOCAL { self.resolve_local_name(frame_idx, name) } else { Some(hint) }
    }

    fn resolve_local_name(&self, frame_idx: usize, name: &str) -> Option<u16> {
        let frame = self.frames.get(frame_idx)?;
        for (i, local_name) in frame.chunk.local_names.iter().enumerate().rev() {
            if local_name == name {
                return Some(i as u16);
            }
        }
        None
    }

    fn resolve_upvalue_name(&self, frame_idx: usize, name: &str) -> Option<u16> {
        let frame = self.frames.get(frame_idx)?;
        for (i, upvalue_name) in frame.chunk.upvalue_names.iter().enumerate() {
            if upvalue_name == name {
                return Some(i as u16);
            }
        }
        None
    }

    pub fn register_native(&mut self, name: &str, func: fn(&mut Vm, &[JsValue]) -> JsValue) {
        let f = JsFunction {
            name: Some(String::from(name).into()),
            kind: FnKind::Native(func),
            object_proto: None,
            this_binding: None,
            upvalues: Captures::default(),
            prototype: None,
            own_props: Default::default(),
            arity: None,
            extras: Default::default(),
        };
        self.set_global(name, JsValue::Function(Rc::new(RefCell::new(f))));
    }

    /// Append a diagnostic message to the engine log.
    pub fn log_engine(&mut self, msg: &str) {
        if self.engine_log.len() >= MAX_ENGINE_LOG_MESSAGES {
            let overflow = self.engine_log.len() + 1 - MAX_ENGINE_LOG_MESSAGES;
            self.engine_log.drain(0..overflow);
        }
        self.engine_log.push(String::from(msg));
    }

    /// Fused operations still count each bytecode step. Fall back at a
    /// polling boundary so the budget and exceptions remain observable
    /// at the same instruction as in single-step execution.
    #[inline]
    fn can_fuse(&self, count: usize) -> bool {
        #[cfg(feature = "host")]
        if self.debug_stack_ops {
            return false;
        }
        self.steps + (count as u64) < self.next_check
    }

    /// The compiler emits Store/Init followed by Pop when a binding update
    /// does not produce an expression value. Move the operand after checking
    /// the binding so a failed assignment still has the original stack.
    #[inline]
    fn assignment_value(&mut self, frame_idx: usize) -> JsValue {
        let frame = &self.frames[frame_idx];
        if self.stack.len() > frame.stack_base
            && matches!(frame.chunk.code.get(frame.ip), Some(Op::Pop))
            && self.can_fuse(1)
        {
            self.frames[frame_idx].ip += 1;
            self.steps += 1;
            self.stack.pop().unwrap()
        } else {
            self.stack.last().cloned().unwrap_or(JsValue::Undefined)
        }
    }

    /// Mutable, initialized number slots need no conversion or user code.
    /// Keep the full sequence for const errors, TDZ, captured cells, BigInt
    /// and object conversion (which can reenter the VM).
    #[inline]
    fn update_local_number(
        &mut self,
        frame_idx: usize,
        slot: usize,
        increment: bool,
        postfix: bool,
    ) -> bool {
        let frame = &self.frames[frame_idx];
        let tail = 2 + usize::from(postfix);
        let discard = matches!(frame.chunk.code.get(frame.ip + tail), Some(Op::Pop));
        let skipped = tail + usize::from(discard);
        if !self.can_fuse(skipped) || frame.chunk.local_mutable.get(slot) == Some(&false) {
            return false;
        }
        let frame = &mut self.frames[frame_idx];
        let Some(LocalSlot::Direct(JsValue::Number(n))) = frame.locals.get_mut(slot) else {
            return false;
        };
        let old = *n;
        *n = if increment { old + 1.0 } else { old - 1.0 };
        if !discard {
            self.stack.push(JsValue::Number(if postfix { old } else { *n }));
        }
        frame.ip += skipped;
        self.steps += skipped as u64;
        true
    }

    // ── Main execution loop ──

    pub fn run(&mut self) -> JsValue {
        loop {
            self.steps += 1;
            // Fused operations already stop at each 1024-step boundary.
            // Avoid an atomic load on every bytecode instruction.
            let check = self.steps >= self.next_check;
            if check {
                self.next_check = self.steps + STEP_CHECK_INTERVAL;
                #[cfg(feature = "host")]
                self.sample_frames();
            }
            if check && self.cancelled() {
                return JsValue::Undefined;
            }
            if check && self.steps > self.step_limit {
                self.log_engine("[libjs] WARN: step limit reached — aborting execution");
                #[cfg(feature = "host")]
                if std::env::var_os("LIBJS_PROFILE_STEPS").is_some() {
                    self.dump_step_limit_profile();
                }
                return JsValue::Undefined;
            }

            if self.frames.is_empty() || self.frames.len() <= self.run_target_depth {
                return self.stack.pop().unwrap_or(JsValue::Undefined);
            }

            // Check the tag before taking the value. Unconditionally taking
            // the option moves and clears a JsValue at every dispatch even
            // when no exception was scheduled (e.g. by generator.throw()).
            if self.pending_exception.is_some() {
                let exc = self.pending_exception.take().unwrap();
                if !self.handle_exception(exc) {
                    return JsValue::Undefined;
                }
                continue;
            }

            self.run_fast();
            // Machine code also makes calls that end in an exception.
            if core::mem::take(&mut self.unwinding) {
                return JsValue::Undefined;
            }
            if self.stopped() {
                continue;
            }
            let frame_idx = self.frames.len() - 1;
            let ip = self.frames[frame_idx].ip;
            if ip >= self.frames[frame_idx].chunk.code.len() {
                if self.frames.len() <= self.run_target_depth + 1 {
                    self.frames.pop();
                    return self.stack.pop().unwrap_or(JsValue::Undefined);
                }
                self.frames.pop();
                continue;
            }

            let op = self.frames[frame_idx].chunk.code[ip];
            self.frames[frame_idx].ip += 1;
            #[cfg(feature = "dispatch-profile")]
            if let Some(profile) = &mut self.profile {
                profile.record(op);
            }

            match op {
                // ── Stack operations ──
                Op::LoadConst(idx) => {
                    let val = self.load_constant(frame_idx, idx);
                    val.push_to(&mut self.stack);
                    #[cfg(feature = "host")]
                    if self.debug_stack_ops {
                        self.debug_stack_op(frame_idx, ip, "LoadConst");
                    }
                }
                Op::LoadEmpty => self.stack.push(JsValue::Empty),
                Op::LoadUndefined => self.stack.push(JsValue::Undefined),
                Op::LoadNull => {
                    if !self.compare_null_local(frame_idx) {
                        JsValue::Null.push_to(&mut self.stack);
                    }
                }
                Op::LoadTrue => self.stack.push(JsValue::Bool(true)),
                Op::LoadFalse => self.stack.push(JsValue::Bool(false)),
                Op::Pop => {
                    let frame_base = self.frames[frame_idx].stack_base;
                    if self.stack.len() > frame_base {
                        self.stack.pop();
                    }
                    #[cfg(feature = "host")]
                    if self.debug_stack_ops {
                        self.debug_stack_op(frame_idx, ip, "Pop");
                    }
                }
                Op::DupPair => {
                    let len = self.stack.len();
                    if len >= self.frames[frame_idx].stack_base + 2 {
                        self.stack.extend_from_within(len - 2..);
                    }
                }
                Op::Dup => {
                    let frame_base = self.frames[frame_idx].stack_base;
                    if self.stack.len() > frame_base {
                        // Short-circuit expressions test a duplicate, leaving the
                        // original value on the stack only on the taken path.
                        // Borrow it directly, keeping jump offsets and step limits.
                        let code = &self.frames[frame_idx].chunk.code;
                        if let Some(branch @ (Op::JumpIfFalse(_) | Op::JumpIfTrue(_))) =
                            code.get(ip + 1).copied()
                        {
                            if self.can_fuse(1) {
                                let (when, offset) = match branch {
                                    Op::JumpIfTrue(n) => (true, n),
                                    Op::JumpIfFalse(n) => (false, n),
                                    _ => unreachable!(),
                                };
                                let next = ip + 2;
                                self.steps += 1;
                                if self.stack.last().unwrap().to_boolean() == when {
                                    self.frames[frame_idx].ip = (next as i32 + offset) as usize;
                                } else if matches!(code.get(next), Some(Op::Pop)) && self.can_fuse(1) {
                                    self.steps += 1;
                                    self.stack.pop();
                                    self.frames[frame_idx].ip = next + 1;
                                } else {
                                    self.frames[frame_idx].ip = next;
                                }
                                continue;
                            }
                        }
                        // Method calls duplicate the receiver before a property
                        // read. String methods stored as plain prototype data
                        // can be loaded directly without copying the receiver.
                        if matches!(self.stack.last(), Some(JsValue::String(text)) if text.len() >= 256) {
                            let chunk = &self.frames[frame_idx].chunk;
                            if let Some(Op::GetPropNamed(index)) = chunk.code.get(ip + 1) {
                                if let Some(Constant::String(key)) = chunk.constants.get(*index as usize) {
                                    let proto = self.string_proto.borrow();
                                    if let Some(prop) = proto.properties.get(key) {
                                        if !prop.is_accessor() && matches!(prop.value, JsValue::Function(_))
                                            && key != "length" && try_parse_index(key).is_none()
                                        {
                                            self.stack.push(prop.value.clone());
                                            self.frames[frame_idx].ip += 1;
                                            continue;
                                        }
                                    }
                                }
                            }
                        }
                        let val = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                        val.push_to(&mut self.stack);
                    }
                    #[cfg(feature = "host")]
                    if self.debug_stack_ops {
                        self.debug_stack_op(frame_idx, ip, "Dup");
                    }
                }

                // ── Variables ──
                Op::LoadLocal(slot) | Op::LoadUpdateLocal { slot, .. } => {
                    if let Op::LoadUpdateLocal { increment, postfix, .. } = op {
                        if self.update_local_number(frame_idx, slot as usize, increment, postfix) {
                            continue;
                        }
                    }
                    let frame = &self.frames[frame_idx];
                    let local = frame.locals.get(slot as usize);
                    let val = match local {
                        Some(LocalSlot::Direct(receiver @ (JsValue::Object(_) | JsValue::Array(_)))) => {
                            if let Some((value, count)) = self.read_local_member(frame_idx, receiver) {
                                value.push_to(&mut self.stack);
                                self.frames[frame_idx].ip += count;
                                self.steps += count as u64;
                                continue;
                            }
                            receiver.clone()
                        }
                        Some(LocalSlot::Direct(JsValue::Number(n))) => {
                            let n = *n;
                            if self.branch_on_number(frame_idx, n) {
                                continue;
                            }
                            JsValue::Number(n)
                        }
                        Some(other) => other.get(),
                        None => JsValue::Undefined,
                    };
                    let starts_tdz = self.frames[frame_idx]
                        .chunk
                        .local_starts_tdz
                        .get(slot as usize)
                        .copied()
                        .unwrap_or(false);
                    if starts_tdz && matches!(val, JsValue::Empty) {
                        let name = self.frames[frame_idx]
                            .chunk
                            .local_names
                            .get(slot as usize)
                            .cloned()
                            .unwrap_or_else(|| format!("<local:{}>", slot).into());
                        let err = self.make_reference_error(&format!(
                            "Cannot access '{}' before initialization",
                            name
                        ));
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    val.push_to(&mut self.stack);
                }
                Op::BindImport(slot, name) => {
                    let name = self.get_const_string(frame_idx, name);
                    let module = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    let binding = self.import_binding(&module, &name);
                    let locals = &mut self.frames[frame_idx].locals;
                    while locals.len() <= slot as usize {
                        locals.push(LocalSlot::Direct(JsValue::Undefined));
                    }
                    locals[slot as usize] = binding;
                }
                Op::DefineExport(name) => {
                    let name = self.get_const_string(frame_idx, name);
                    let getter = self.stack.pop();
                    if let Some(JsValue::Object(exports)) = self.stack.last() {
                        exports.borrow_mut().properties.insert(name.as_str().into(), Property::accessor(getter, None));
                    }
                }
                Op::InitLocal(slot) => {
                    let val = self.assignment_value(frame_idx);
                    let locals = &mut self.frames[frame_idx].locals;
                    while locals.len() <= slot as usize {
                        locals.push(LocalSlot::Direct(JsValue::Undefined));
                    }
                    locals[slot as usize].set(val);
                }
                Op::StoreLocal(slot) => {
                    let mutable = self.frames[frame_idx]
                        .chunk
                        .local_mutable
                        .get(slot as usize)
                        .copied()
                        .unwrap_or(true);
                    let starts_tdz = self.frames[frame_idx]
                        .chunk
                        .local_starts_tdz
                        .get(slot as usize)
                        .copied()
                        .unwrap_or(false);
                    let locals = &mut self.frames[frame_idx].locals;
                    while locals.len() <= slot as usize {
                        locals.push(LocalSlot::Direct(JsValue::Undefined));
                    }
                    // The ordinary assignment path must not clone the old
                    // value (possibly a long string) or the variable name.
                    if starts_tdz || !mutable {
                        let empty = locals[slot as usize].is_empty();
                        if (starts_tdz && empty) || (!mutable && !empty) {
                            let name = self.frames[frame_idx].chunk.local_names
                                .get(slot as usize).map(|name| name.as_str()).unwrap_or("<local>");
                            let err = if empty {
                                self.make_reference_error(&format!(
                                    "Cannot access '{}' before initialization", name
                                ))
                            } else {
                                self.make_type_error(&format!(
                                    "Assignment to constant variable '{}'", name
                                ))
                            };
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                    let val = self.assignment_value(frame_idx);
                    self.frames[frame_idx].locals[slot as usize].set(val);
                }
                Op::LoadName(name_idx, hint) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    if let Some(val) = self.with_scope_get(frame_idx, &name, false) {
                        val.push_to(&mut self.stack);
                    } else if let Some(slot) = self.local_behind_with(frame_idx, &name, hint) {
                        let val = self.frames[frame_idx]
                            .locals
                            .get(slot as usize)
                            .map(|s| s.get())
                            .unwrap_or(JsValue::Undefined);
                        let starts_tdz = self.frames[frame_idx]
                            .chunk
                            .local_starts_tdz
                            .get(slot as usize)
                            .copied()
                            .unwrap_or(false);
                        if starts_tdz && matches!(val, JsValue::Empty) {
                            let err = self.make_reference_error(&format!(
                                "Cannot access '{}' before initialization",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        val.push_to(&mut self.stack);
                    } else if let Some(idx) = self.resolve_upvalue_name(frame_idx, &name) {
                        let val = self.frames[frame_idx]
                            .upvalue_cells
                            .get(idx as usize)
                            .map(|c| c.borrow().clone())
                            .unwrap_or(JsValue::Undefined);
                        let starts_tdz = self.frames[frame_idx]
                            .chunk
                            .upvalue_starts_tdz
                            .get(idx as usize)
                            .copied()
                            .unwrap_or(false);
                        if starts_tdz && matches!(val, JsValue::Empty) {
                            let err = self.make_reference_error(&format!(
                                "Cannot access '{}' before initialization",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.with_scope_get(frame_idx, &name, true) {
                        val.push_to(&mut self.stack);
                    } else if name == "globalThis" {
                        self.stack.push(self.global_this_value());
                    } else if let Some(val) = self.browser_window_global_get(&name) {
                        val.push_to(&mut self.stack);
                    } else if self.globals.borrow().has(&name) {
                        let val = self.globals.borrow().get(&name);
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.find_named_global(&name) {
                        val.push_to(&mut self.stack);
                    } else {
                        let msg = format!("{} is not defined", name);
                        let err = self.make_reference_error(&msg);
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                    }
                }
                Op::LoadGlobal(name_idx) => {
                    if let Some(value) = self.window_global(frame_idx, name_idx) {
                        value.push_to(&mut self.stack);
                        continue;
                    }
                    let name = self.get_const_string(frame_idx, name_idx);
                    if name == "globalThis" {
                        // ES2020: globalThis — return the configured browser global
                        // object when the host has installed one (`window` in browsers),
                        // otherwise fall back to the VM global object.
                        self.stack.push(self.global_this_value());
                    } else if let Some(val) = self.with_scope_get(frame_idx, &name, false) {
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.with_scope_get(frame_idx, &name, true) {
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.browser_window_global_get(&name) {
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.try_load_global_ic(frame_idx, ip, name.as_str())
                    {
                        val.push_to(&mut self.stack);
                    } else if self.globals.borrow().has(&name) {
                        let val = self.globals.borrow().get(&name);
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.find_named_global(&name) {
                        val.push_to(&mut self.stack);
                    } else {
                        if name == "e" {
                            let chunk = &self.frames[frame_idx].chunk;
                            self.log_engine(&format!(
                                "[libjs] DEBUG undefined '{}' via LoadGlobal in chunk {:?} locals={:?} upvalues={:?} ip={}",
                                name,
                                chunk.name,
                                chunk.local_names,
                                chunk.upvalue_names,
                                self.frames[frame_idx].ip
                            ));
                        }
                        let msg = format!("{} is not defined", name);
                        let err = self.make_reference_error(&msg);
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                    }
                    #[cfg(feature = "host")]
                    if self.debug_stack_ops {
                        self.debug_stack_op(frame_idx, ip, "LoadGlobal");
                    }
                }
                Op::LoadNameThis(name_idx, hint) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let mut this = self.with_binding(frame_idx, &name, false).ok().flatten();
                    if this.is_none() && self.pending_exception.is_none()
                        && self.local_behind_with(frame_idx, &name, hint).is_none()
                        && self.resolve_upvalue_name(frame_idx, &name).is_none()
                    {
                        this = self.with_binding(frame_idx, &name, true).ok().flatten();
                    }
                    this.unwrap_or(JsValue::Undefined).push_to(&mut self.stack);
                }
                Op::LoadNameSafe(name_idx, hint) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    if let Some(val) = self.with_scope_get(frame_idx, &name, false) {
                        val.push_to(&mut self.stack);
                    } else if let Some(slot) = self.local_behind_with(frame_idx, &name, hint) {
                        let val = self.frames[frame_idx]
                            .locals
                            .get(slot as usize)
                            .map(|s| s.get())
                            .unwrap_or(JsValue::Undefined);
                        let starts_tdz = self.frames[frame_idx]
                            .chunk
                            .local_starts_tdz
                            .get(slot as usize)
                            .copied()
                            .unwrap_or(false);
                        if starts_tdz && matches!(val, JsValue::Empty) {
                            let err = self.make_reference_error(&format!(
                                "Cannot access '{}' before initialization",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        val.push_to(&mut self.stack);
                    } else if let Some(idx) = self.resolve_upvalue_name(frame_idx, &name) {
                        let val = self.frames[frame_idx]
                            .upvalue_cells
                            .get(idx as usize)
                            .map(|c| c.borrow().clone())
                            .unwrap_or(JsValue::Undefined);
                        let starts_tdz = self.frames[frame_idx]
                            .chunk
                            .upvalue_starts_tdz
                            .get(idx as usize)
                            .copied()
                            .unwrap_or(false);
                        if starts_tdz && matches!(val, JsValue::Empty) {
                            let err = self.make_reference_error(&format!(
                                "Cannot access '{}' before initialization",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.with_scope_get(frame_idx, &name, true) {
                        val.push_to(&mut self.stack);
                    } else if name == "globalThis" {
                        self.stack.push(self.global_this_value());
                    } else if let Some(val) = self.browser_window_global_get(&name) {
                        val.push_to(&mut self.stack);
                    } else {
                        let known = self.globals.borrow().has(&name);
                        let val = if known { None } else { self.find_named_global(&name) };
                        let val = val.unwrap_or_else(|| self.globals.borrow().get(&name));
                        val.push_to(&mut self.stack);
                    }
                }
                Op::LoadGlobalSafe(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    if name == "globalThis" {
                        self.stack.push(self.global_this_value());
                    } else if let Some(val) = self.with_scope_get(frame_idx, &name, false) {
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.with_scope_get(frame_idx, &name, true) {
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.browser_window_global_get(&name) {
                        val.push_to(&mut self.stack);
                    } else if let Some(val) = self.try_load_global_ic(frame_idx, ip, name.as_str())
                    {
                        val.push_to(&mut self.stack);
                    } else {
                        let known = self.globals.borrow().has(&name);
                        let val = if known { None } else { self.find_named_global(&name) };
                        let val = val.unwrap_or_else(|| self.globals.borrow().get(&name));
                        val.push_to(&mut self.stack);
                    }
                }
                Op::StoreGlobal(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let val = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    // Check with-scope first: if the name exists on a with-object, set it there.
                    if self.with_scope_set(frame_idx, &name, &val, false)
                        || self.with_scope_set(frame_idx, &name, &val, true)
                    {
                        // stored in with-scope
                    } else if self.frames[frame_idx].chunk.strict
                        && !self.globals.borrow().properties.contains_key(&name)
                        && !self.browser_window_global_has(&name)
                        && !self.frames[frame_idx]
                            .chunk
                            .declared_globals.contains_key(&name)
                    {
                        if name == "e" {
                            let chunk = &self.frames[frame_idx].chunk;
                            self.log_engine(&format!(
                                "[libjs] DEBUG undefined '{}' via StoreGlobal in chunk {:?} locals={:?} upvalues={:?} ip={}",
                                name,
                                chunk.name,
                                chunk.local_names,
                                chunk.upvalue_names,
                                self.frames[frame_idx].ip
                            ));
                        }
                        let msg = format!("{} is not defined", name);
                        let err = self.make_reference_error(&msg);
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                    } else {
                        self.browser_window_global_set(&name, &val);
                        self.window_may_change(&name);
                        self.globals.borrow_mut().set(name.into(), val);
                    }
                }
                Op::StoreGlobalDirect(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let val = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if self.frames[frame_idx].chunk.strict
                        && !self.globals.borrow().properties.contains_key(&name)
                        && !self.browser_window_global_has(&name)
                        && !self.frames[frame_idx]
                            .chunk
                            .declared_globals.contains_key(&name)
                    {
                        if name == "e" {
                            let chunk = &self.frames[frame_idx].chunk;
                            self.log_engine(&format!(
                                "[libjs] DEBUG undefined '{}' via StoreGlobalDirect in chunk {:?} locals={:?} upvalues={:?} ip={}",
                                name,
                                chunk.name,
                                chunk.local_names,
                                chunk.upvalue_names,
                                self.frames[frame_idx].ip
                            ));
                        }
                        let msg = format!("{} is not defined", name);
                        let err = self.make_reference_error(&msg);
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                    } else {
                        self.browser_window_global_set(&name, &val);
                        self.window_may_change(&name);
                        self.globals.borrow_mut().set(name.into(), val);
                    }
                }
                Op::StoreName(name_idx, hint) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let val = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if self.with_scope_set(frame_idx, &name, &val, false) {
                        // stored in active with-scope
                    } else if let Some(slot) = self.local_behind_with(frame_idx, &name, hint) {
                        let mutable = self.frames[frame_idx]
                            .chunk
                            .local_mutable
                            .get(slot as usize)
                            .copied()
                            .unwrap_or(true);
                        let starts_tdz = self.frames[frame_idx]
                            .chunk
                            .local_starts_tdz
                            .get(slot as usize)
                            .copied()
                            .unwrap_or(false);
                        let locals = &mut self.frames[frame_idx].locals;
                        while locals.len() <= slot as usize {
                            locals.push(LocalSlot::Direct(JsValue::Undefined));
                        }
                        let current = locals[slot as usize].get();
                        if starts_tdz && matches!(current, JsValue::Empty) {
                            let err = self.make_reference_error(&format!(
                                "Cannot access '{}' before initialization",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        if !mutable && !matches!(current, JsValue::Empty) {
                            let err = self.make_type_error(&format!(
                                "Assignment to constant variable '{}'",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        locals[slot as usize].set(val);
                    } else if let Some(idx) = self.resolve_upvalue_name(frame_idx, &name) {
                        let current = self.frames[frame_idx]
                            .upvalue_cells
                            .get(idx as usize)
                            .map(|c| c.borrow().clone())
                            .unwrap_or(JsValue::Undefined);
                        let mutable = self.frames[frame_idx]
                            .chunk
                            .upvalue_mutable
                            .get(idx as usize)
                            .copied()
                            .unwrap_or(true);
                        let starts_tdz = self.frames[frame_idx]
                            .chunk
                            .upvalue_starts_tdz
                            .get(idx as usize)
                            .copied()
                            .unwrap_or(false);
                        if starts_tdz && matches!(current, JsValue::Empty) {
                            let err = self.make_reference_error(&format!(
                                "Cannot access '{}' before initialization",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        if !mutable && !matches!(current, JsValue::Empty) {
                            let err = self.make_type_error(&format!(
                                "Assignment to constant variable '{}'",
                                name
                            ));
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        if let Some(cell) = self.frames[frame_idx].upvalue_cells.get(idx as usize) {
                            *cell.borrow_mut() = val;
                        }
                    } else if self.with_scope_set(frame_idx, &name, &val, true) {
                        // stored in captured with-scope
                    } else if self.frames[frame_idx].chunk.strict
                        && !self.globals.borrow().properties.contains_key(&name)
                        && !self.browser_window_global_has(&name)
                        && !self.frames[frame_idx]
                            .chunk
                            .declared_globals.contains_key(&name)
                    {
                        if name == "e" {
                            let chunk = &self.frames[frame_idx].chunk;
                            self.log_engine(&format!(
                                "[libjs] DEBUG undefined '{}' via StoreName in chunk {:?} locals={:?} upvalues={:?} ip={}",
                                name,
                                chunk.name,
                                chunk.local_names,
                                chunk.upvalue_names,
                                self.frames[frame_idx].ip
                            ));
                        }
                        let msg = format!("{} is not defined", name);
                        let err = self.make_reference_error(&msg);
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                    } else {
                        self.browser_window_global_set(&name, &val);
                        self.window_may_change(&name);
                        self.globals.borrow_mut().set(name.into(), val);
                    }
                }
                Op::EnterWith => {
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj_rc = match obj {
                        JsValue::Object(rc) => rc,
                        JsValue::Null | JsValue::Undefined => {
                            let err =
                                self.make_type_error("Cannot convert undefined or null to object");
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        other => {
                            // ToObject: wrap primitive in object
                            let mut wrapper = JsObject::new();
                            wrapper.set(String::from("__primitiveValue__"), other);
                            Rc::new(RefCell::new(wrapper))
                        }
                    };
                    self.frames[frame_idx].with_scopes.push(obj_rc);
                }
                Op::DeleteName(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let mut deleted = false;
                    let frame = &self.frames[frame_idx];
                    for scope in frame.with_scopes[frame.captured_with_scope_len..]
                        .iter()
                        .rev()
                    {
                        if scope.borrow().has(&name) {
                            scope.borrow_mut().delete(&name);
                            deleted = true;
                            break;
                        }
                    }
                    if !deleted {
                        for scope in frame.with_scopes[..frame.captured_with_scope_len]
                            .iter()
                            .rev()
                        {
                            if scope.borrow().has(&name) {
                                scope.borrow_mut().delete(&name);
                                deleted = true;
                                break;
                            }
                        }
                    }
                    if !deleted {
                        // Try global scope
                        if self.globals.borrow().has(&name) {
                            let window = self.browser_global();
                            deleted = if window.is_object() {
                                let done = window.delete_property(&name);
                                self.forget_global(&window, &name, done);
                                done
                            } else {
                                self.globals.borrow_mut().delete(&name)
                            };
                        } else {
                            deleted = true;
                        }
                    }
                    JsValue::Bool(deleted).push_to(&mut self.stack);
                }
                Op::DeclareGlobal(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let new = !self.browser_window_global_has(&name);
                    if !self.globals.borrow().has(&name) {
                        self.globals
                            .borrow_mut()
                            .set(name.clone().into(), JsValue::Undefined);
                    }
                    if new {
                        self.browser_window_global_set(&name, &JsValue::Undefined);
                        // Declared variables cannot be deleted.
                        if let JsValue::Object(window) = self.browser_global() {
                            if let Some(property) = window.borrow_mut().properties.get_mut(&name) {
                                property.configurable = false;
                            }
                        }
                    }
                }
                Op::LeaveWith => {
                    self.frames[frame_idx].with_scopes.pop();
                }
                Op::LoadUpvalue(idx) => {
                    let val = self.frames[frame_idx]
                        .upvalue_cells
                        .get(idx as usize)
                        .map(|c| c.borrow().clone())
                        .unwrap_or(JsValue::Undefined);
                    let starts_tdz = self.frames[frame_idx]
                        .chunk
                        .upvalue_starts_tdz
                        .get(idx as usize)
                        .copied()
                        .unwrap_or(false);
                    if starts_tdz && matches!(val, JsValue::Empty) {
                        let name = self.frames[frame_idx]
                            .chunk
                            .upvalue_names
                            .get(idx as usize)
                            .cloned()
                            .unwrap_or_else(|| format!("<upvalue:{}>", idx).into());
                        let err = self.make_reference_error(&format!(
                            "Cannot access '{}' before initialization",
                            name
                        ));
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    val.push_to(&mut self.stack);
                }
                Op::StoreUpvalue(idx) => {
                    let empty = self.frames[frame_idx].upvalue_cells.get(idx as usize)
                        .is_some_and(|cell| matches!(*cell.borrow(), JsValue::Empty));
                    let mutable = self.frames[frame_idx]
                        .chunk
                        .upvalue_mutable
                        .get(idx as usize)
                        .copied()
                        .unwrap_or(true);
                    let starts_tdz = self.frames[frame_idx]
                        .chunk
                        .upvalue_starts_tdz
                        .get(idx as usize)
                        .copied()
                        .unwrap_or(false);
                    if starts_tdz && empty {
                        let name = self.frames[frame_idx]
                            .chunk
                            .upvalue_names
                            .get(idx as usize)
                            .cloned()
                            .unwrap_or_else(|| format!("<upvalue:{}>", idx).into());
                        let err = self.make_reference_error(&format!(
                            "Cannot access '{}' before initialization",
                            name
                        ));
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    if !mutable && !empty {
                        let name = self.frames[frame_idx]
                            .chunk
                            .upvalue_names
                            .get(idx as usize)
                            .cloned()
                            .unwrap_or_else(|| format!("<upvalue:{}>", idx).into());
                        let err = self.make_type_error(&format!(
                            "Assignment to constant variable '{}'",
                            name
                        ));
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    let val = self.assignment_value(frame_idx);
                    if let Some(cell) = self.frames[frame_idx].upvalue_cells.get(idx as usize) {
                        *cell.borrow_mut() = val;
                    }
                }

                // ── Arithmetic ──
                Op::Add => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let (JsValue::Number(an), JsValue::Number(bn)) = (&a, &b) {
                        JsValue::Number(an + bn).push_to(&mut self.stack);
                        continue;
                    }

                    let depth_before = self.frames.len();

                    // ToPrimitive(a, "default")
                    let a_prim = if matches!(
                        a,
                        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
                    ) {
                        let result = self.to_primitive_for_op(a, "default");
                        if self.frames.len() < depth_before {
                            continue;
                        }
                        if let Some(exc) = self.pending_exception.take() {
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        result
                    } else {
                        a
                    };

                    // ToPrimitive(b, "default")
                    let b_prim = if matches!(
                        b,
                        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
                    ) {
                        let result = self.to_primitive_for_op(b, "default");
                        if self.frames.len() < depth_before {
                            continue;
                        }
                        if let Some(exc) = self.pending_exception.take() {
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        result
                    } else {
                        b
                    };

                    // Symbol + anything → TypeError (ES2023 §13.15.3)
                    if is_symbol_value(&a_prim) || is_symbol_value(&b_prim) {
                        let err = self.make_type_error("Cannot convert a Symbol value to a number");
                        if !self.handle_exception(err) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }

                    // Perform addition
                    let result = match (a_prim, b_prim) {
                        // BigInt + BigInt
                        (JsValue::BigInt(a), JsValue::BigInt(b)) => JsValue::BigInt(a.add(&b).into()),
                        // BigInt + Number or Number + BigInt → TypeError
                        (JsValue::BigInt(_), JsValue::Number(_))
                        | (JsValue::Number(_), JsValue::BigInt(_)) => {
                            let err = self.make_type_error(
                                "Cannot mix BigInt and other types, use explicit conversions",
                            );
                            if !self.handle_exception(err) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        (JsValue::String(mut text), JsValue::String(tail)) => {
                            crate::units::append(text.make_mut(), &tail);
                            JsValue::String(text)
                        }
                        (JsValue::String(mut text), tail) => {
                            text.make_mut().push_str(&tail.to_js_string());
                            JsValue::String(text)
                        }
                        (head, JsValue::String(tail)) => {
                            let mut text = head.to_js_string();
                            text.push_str(&tail);
                            JsValue::String(text.into())
                        }
                        (a, b) => JsValue::Number(a.to_number() + b.to_number()),
                    };
                    result.push_to(&mut self.stack);
                }
                Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Exp | Op::BitAnd | Op::BitOr
                | Op::BitXor | Op::Shl | Op::Shr | Op::UShr => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let result = match (&a, &b) {
                        (JsValue::Number(a), JsValue::Number(b)) => Ok(number_op(&op, *a, *b)),
                        _ => self.numeric_op(&op, a, b),
                    };
                    match result {
                        Ok(value) => self.stack.push(value),
                        Err(error) => {
                            if !self.handle_exception(error) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                }
                Op::Neg | Op::Pos | Op::BitNot => {
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let (Op::Neg, JsValue::BigInt(bi)) = (&op, &a) {
                        JsValue::BigInt(bi.neg().into()).push_to(&mut self.stack);
                        continue;
                    }
                    if let (Op::BitNot, JsValue::BigInt(bi)) = (&op, &a) {
                        JsValue::BigInt(bi.neg().sub(&JsBigInt::from_i64(1)).into()).push_to(&mut self.stack);
                        continue;
                    }
                    let n = native_array::to_number_vm(self, &a);
                    if let Some(exc) = self.pending_exception.take() {
                        if !self.handle_exception(exc) { return JsValue::Undefined; }
                        continue;
                    }
                    let result = match op {
                        Op::Neg => -n,
                        Op::BitNot => (!native_math::to_uint32(n) as i32) as f64,
                        _ => n,
                    };
                    JsValue::Number(result).push_to(&mut self.stack);
                }

                // ── Comparison ──
                Op::Eq => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    match self.loosely_equal(a, b) {
                        Ok(equal) => self.finish_comparison(frame_idx, equal),
                        Err(error) => {
                            if !self.handle_exception(error) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                }
                Op::Ne => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    match self.loosely_equal(a, b) {
                        Ok(equal) => self.finish_comparison(frame_idx, !equal),
                        Err(error) => {
                            if !self.handle_exception(error) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                }
                Op::StrictEq => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    self.finish_comparison(frame_idx, a.strict_eq(&b));
                }
                Op::StrictNe => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    self.finish_comparison(frame_idx, !a.strict_eq(&b));
                }
                Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let b = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    match self.compare(a, b) {
                        Ok(order) => {
                            // Unordered operands (NaN) make every relation false.
                            let holds = order.is_some_and(|order| match op {
                                Op::Lt => order.is_lt(),
                                Op::Le => order.is_le(),
                                Op::Gt => order.is_gt(),
                                _ => order.is_ge(),
                            });
                            JsValue::Bool(holds).push_to(&mut self.stack);
                        }
                        Err(error) => {
                            if !self.handle_exception(error) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                }

                // ── Logical ──
                Op::Not => {
                    let a = self.stack.pop().unwrap_or(JsValue::Undefined);
                    JsValue::Bool(!a.to_boolean()).push_to(&mut self.stack);
                }

                // ── Control flow ──
                Op::Jump(offset) => {
                    let ip = self.frames[frame_idx].ip as i32 + offset;
                    self.frames[frame_idx].ip = ip as usize;
                }
                Op::JumpIfTrue(offset) => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if val.to_boolean() {
                        let ip = self.frames[frame_idx].ip as i32 + offset;
                        self.frames[frame_idx].ip = ip as usize;
                    }
                }
                Op::JumpIfFalse(offset) => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if !val.to_boolean() {
                        let ip = self.frames[frame_idx].ip as i32 + offset;
                        self.frames[frame_idx].ip = ip as usize;
                    }
                }
                Op::JumpIfNullish(offset) => {
                    let val = self.stack.last().unwrap_or(&JsValue::Undefined).clone();
                    if val.is_nullish() {
                        let ip = self.frames[frame_idx].ip as i32 + offset;
                        self.frames[frame_idx].ip = ip as usize;
                    }
                }

                // ── Functions ──
                Op::Call(argc) => {
                    #[cfg(feature = "host")]
                    if self.debug_stack_ops {
                        self.debug_stack_op(frame_idx, ip, "Call-before");
                    }
                    self.call_function(argc as usize);
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                    #[cfg(feature = "host")]
                    if self.debug_stack_ops {
                        if !self.frames.is_empty() {
                            let current = self.frames.len().saturating_sub(1);
                            self.debug_stack_op(current, self.frames[current].ip, "Call-after");
                        }
                    }
                }
                Op::CallMethod(argc) => {
                    self.call_method(argc as usize);
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }
                Op::Return => {
                    let mut val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if matches!(val, JsValue::Empty) {
                        val = JsValue::Undefined;
                    }
                    // Clean up any try-catch handlers that belong to the
                    // returning frame.  This handles `try { return x; }`
                    // where Op::TryEnd is never reached.
                    let returning_depth = self.frames.len();
                    while let Some(h) = self.try_handlers.last() {
                        if h.frame_depth >= returning_depth {
                            self.try_handlers.pop();
                        } else {
                            break;
                        }
                    }
                    let frame = self.frames.pop().unwrap();
                    let is_async_fn = frame.chunk.is_async && !frame.chunk.is_generator;
                    self.close_iterators_in_stack_range(frame.stack_base);
                    self.stack.truncate(frame.stack_base);
                    // `new` calls: constructor return value semantics (ES2023 §9.2.2 step 13).
                    let ret = if frame.is_constructor
                        && !val.is_object()
                        && !val.is_array()
                        && !matches!(val, JsValue::Function(_))
                    {
                        // Derived class constructor: if return value is not undefined,
                        // throw TypeError (§9.2.2 step 13c).
                        let is_derived = match &frame.self_ref {
                            JsValue::Function(f) => f.borrow().super_class.is_some(),
                            _ => false,
                        };
                        if is_derived && !matches!(val, JsValue::Undefined) {
                            let exc = self.make_type_error(
                                "Derived constructors may only return object or undefined",
                            );
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        // Base class: ignore non-object return, use `this`.
                        frame.this_val
                    } else {
                        val
                    };
                    // The expression result of super() is usually discarded. Bind
                    // the effective receiver before the derived initializer runs.
                    if frame.bind_super_receiver {
                        if let Some(caller) = self.frames.last_mut() {
                            caller.this_val = ret.clone();
                            self.current_this = ret.clone();
                        }
                    }
                    // Async functions always return a Promise, even when the
                    // function body returns a plain object.
                    let ret = if is_async_fn {
                        native_promise::make_resolved_promise(self, ret)
                    } else {
                        ret
                    };
                    if self.frames.is_empty() || self.frames.len() <= self.run_target_depth {
                        self.stack.push(ret.clone());
                        return ret;
                    }
                    // A chain of callbacks used to discard the child's
                    // spare allocation when the parent returned. Keep only
                    // small frames and release every cell before pooling.
                    if self.spare_locals.len() < Self::SPARE_LOCALS && (1..=128).contains(&frame.locals.capacity()) {
                        let mut locals = frame.locals;
                        locals.clear();
                        self.spare_locals.push(locals);
                    }
                    ret.push_to(&mut self.stack);
                }
                Op::Closure(idx) => {
                    let chunk = match &self.frames[frame_idx].chunk.constants[idx as usize] {
                        Constant::Function(c) => match &c.pending {
                            Some(pending) => pending.compiled.get().unwrap_or(c).clone(),
                            None => c.clone(),
                        },
                        _ => Rc::new(Chunk::new()),
                    };
                    // Capture upvalue cells as described by the chunk's upvalue_refs.
                    let mut upvalue_cells = Vec::with_capacity(chunk.upvalues.len());
                    for uv_ref in &chunk.upvalues {
                        let cell = if uv_ref.is_local {
                            // Capture the shared Rc<RefCell> cell of a captured local.
                            match self.frames[frame_idx].locals.get(uv_ref.index as usize) {
                                Some(LocalSlot::Cell(c)) => c.clone(),
                                Some(LocalSlot::Direct(_)) => {
                                    // Fallback: promote Direct → Cell on the fly
                                    // (should not happen if compiler marks correctly,
                                    //  but be safe for edge cases)
                                    let val =
                                        self.frames[frame_idx].locals[uv_ref.index as usize].get();
                                    let c = Rc::new(CapturedCell::new(val));
                                    self.frames[frame_idx].locals[uv_ref.index as usize] =
                                        LocalSlot::Cell(c.clone());
                                    c
                                }
                                None => Rc::new(CapturedCell::new(JsValue::Undefined)),
                            }
                        } else {
                            // Re-capture from this frame's own upvalue cells (upvalue-of-upvalue).
                            self.frames[frame_idx]
                                .upvalue_cells
                                .get(uv_ref.index as usize)
                                .cloned()
                                .unwrap_or_else(|| Rc::new(CapturedCell::new(JsValue::Undefined)))
                        };
                        upvalue_cells.push(cell);
                    }
                    // Arrow functions lexically capture `this` from the enclosing
                    // scope (ES6 §14.2.16).  Regular functions leave this_binding
                    // as None so that the caller determines `this` at call time.
                    let is_arrow = chunk.is_arrow;
                    let this_binding = if is_arrow {
                        Some(self.frame_this(frame_idx))
                    } else {
                        None
                    };
                    let mut slot = Rc::<RefCell<JsFunction>>::new_uninit();
                    let function = RefCell::new(JsFunction {
                        name: chunk.name.clone(),
                        kind: FnKind::Bytecode(chunk.clone()),
                        object_proto: if chunk.is_async || chunk.is_generator {
                            Some(self.function_class(chunk.is_async, chunk.is_generator))
                        } else {
                            None
                        },
                        this_binding,
                        upvalues: if upvalue_cells.is_empty() {
                            self.no_captures.clone()
                        } else {
                            Rc::new(upvalue_cells)
                        },
                        prototype: None,
                        own_props: Default::default(),
                        arity: Some(chunk.param_count as u32),
                        extras: crate::value::FunctionExtras::scopes(&self.frames[frame_idx].with_scopes),
                    });
                    Rc::get_mut(&mut slot).unwrap().write(function);
                    // SAFETY: Written just before.
                    let func_rc = unsafe { slot.assume_init() };
                    // Materialise the prototype only when used (construction,
                    // reflection or reading .prototype). Otherwise an unused
                    // constructor back-link retains every callback's captures.
                    if let Some(realm) = &mut self.realm_allocations {
                        realm.functions.remember(&func_rc);
                    }
                    JsValue::Function(func_rc).push_to(&mut self.stack);
                }

                // ── Objects and Properties ──
                Op::SetSuperProp => {
                    let value = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key = self.stack.pop().unwrap_or(JsValue::Undefined).to_js_string();
                    let base = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let this = self.frame_this(frame_idx);
                    let stored = self.set_for_receiver(&base, &key, &value, &this);
                    let error = self.pending_exception.take().or_else(|| self.last_exception.take()).or_else(|| {
                        (stored == Some(false) && self.frames[frame_idx].chunk.strict)
                            .then(|| self.make_type_error(&alloc::format!("Cannot assign to read only property '{key}'")))
                    });
                    self.stack.push(value);
                    if let Some(error) = error {
                        if !self.handle_exception(error) {
                            return JsValue::Undefined;
                        }
                    }
                }

                Op::GetProp | Op::GetSuperProp => {
                    let key = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let JsValue::Array(array) = &obj {
                        if let Some(index) = Self::numeric_array_index(&key) {
                            let array = array.borrow();
                            if self.plain_array(&array) {
                                self.stack.push(array.get(index));
                                continue;
                            }
                        }
                    }
                    if matches!(obj, JsValue::Null | JsValue::Undefined) {
                        let key_str = Self::property_key_error_hint(&key);
                        if Self::is_nullish_safe_probe_key(&key_str) {
                            JsValue::Undefined.push_to(&mut self.stack);
                            continue;
                        }
                        let msg = alloc::format!(
                            "Cannot read properties of {} (reading '{}')",
                            if matches!(obj, JsValue::Null) {
                                "null"
                            } else {
                                "undefined"
                            },
                            key_str
                        );
                        let exc = self.make_type_error(&msg);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                    } else {
                        let Some(key_str) = self.coerce_property_key(key) else {
                            return JsValue::Undefined;
                        };
                        // Computed keys have already passed ToPropertyKey.
                        // Resolve ordinary descriptors without a separate
                        // getter probe and second walk over the same keys.
                        if let JsValue::Object(receiver) = &obj {
                            let o = receiver.borrow();
                            if o.internal_tag.is_none() {
                                if let Some(prop) = o.properties.get_key(&key_str) {
                                    if !prop.is_accessor() {
                                        self.stack.push(prop.value.clone());
                                        continue;
                                    }
                                } else if let Some(value) = inherited_data(&o, &key_str, key_str.key_hash()) {
                                    value.push_to(&mut self.stack);
                                    continue;
                                }
                            }
                        }
                        if matches!(&obj, JsValue::Object(o)
                            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG))
                        {
                            if self.enter_proxy_get(&obj, &key_str.clone().into(), &obj) {
                                continue;
                            }
                            let val = native_proxy::proxy_get(self, &obj, &key_str)
                                .unwrap_or(JsValue::Undefined);
                            val.push_to(&mut self.stack);
                        } else if let Some(proxy) = self.inherited_proxy(&obj, &key_str) {
                            let val = native_proxy::proxy_get_for(self, &proxy, &key_str, &obj)
                                .unwrap_or(JsValue::Undefined);
                            val.push_to(&mut self.stack);
                        } else if let Some(getter) = self.find_getter(&obj, &key_str) {
                            let previous_property_name =
                                core::mem::replace(&mut self.current_property_name, key_str.into());
                            let receiver = if matches!(op, Op::GetSuperProp) {
                                self.frame_this(frame_idx)
                            } else {
                                obj
                            };
                            self.invoke_function(&getter, &[], receiver);
                            self.current_property_name = previous_property_name;
                            if core::mem::take(&mut self.unwinding) {
                                return JsValue::Undefined;
                            }
                        } else {
                            let val = self.get_or_named(&obj, &key_str);
                            val.push_to(&mut self.stack);
                        }
                    }
                }
                Op::SetProp => {
                    let mut val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let JsValue::Array(array) = &obj {
                        if let Some(index) = Self::numeric_array_index(&key) {
                            let mut array = array.borrow_mut();
                            if self.plain_array(&array) {
                                array.set(index, val.clone());
                                val.push_to(&mut self.stack);
                                continue;
                            }
                        }
                    }
                    let Some(key_str) = self.coerce_property_key(key) else {
                        return JsValue::Undefined;
                    };
                    if self.converts_store(&obj, &val) {
                        let Some(text) = self.string_of(&val) else {
                            let exc = self.pending_exception.take().unwrap_or(JsValue::Undefined);
                            val.push_to(&mut self.stack);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        };
                        val = JsValue::String(text.into());
                    }
                    if let Some(stored) = native_typed_array::assign_element(self, &obj, &key_str, &val) {
                        val.push_to(&mut self.stack);
                        if !stored {
                            let exc = self.pending_exception.take().unwrap_or(JsValue::Undefined);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                        }
                        continue;
                    }
                    if let JsValue::Object(receiver) = &obj {
                        if fusion::store_computed(receiver, &key_str, &mut val.clone())
                            || key_str != "__proto__" && receiver.borrow_mut().update_own_data(&key_str, &val)
                        {
                            val.push_to(&mut self.stack);
                            continue;
                        }
                    }
                    // Strict mode: TypeError when setting property on primitive.
                    if self.frames[frame_idx].chunk.strict {
                        if matches!(obj, JsValue::Undefined | JsValue::Null) {
                            let msg = alloc::format!(
                                "Cannot set properties of {} (setting '{}')",
                                if matches!(obj, JsValue::Null) {
                                    "null"
                                } else {
                                    "undefined"
                                },
                                key_str
                            );
                            let exc = self.make_type_error(&msg);
                            val.push_to(&mut self.stack);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        if let JsValue::Object(ref o) = obj {
                            let is_non_writable = {
                                let ob = o.borrow();
                                ob.properties
                                    .get(&key_str)
                                    .map(|p| !p.writable && !p.is_accessor())
                                    .unwrap_or(false)
                            };
                            if is_non_writable {
                                let msg = alloc::format!(
                                    "Cannot assign to read only property '{}'",
                                    key_str
                                );
                                let exc = self.make_type_error(&msg);
                                val.push_to(&mut self.stack);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                        }
                    }
                    // `__proto__` assignment updates the actual prototype chain.
                    if key_str == "__proto__" {
                        if let JsValue::Object(obj_rc) = &obj {
                            // Per ES B.2.2.1: route Proxy receivers through the
                            // setPrototypeOf trap so handler exceptions propagate.
                            let is_proxy = obj_rc.borrow().internal_tag.as_deref()
                                == Some(native_proxy::PROXY_TAG);
                            if is_proxy && matches!(val, JsValue::Object(_) | JsValue::Null) {
                                let _ = native_proxy::proxy_set_prototype_of(self, &obj, &val);
                                if let Some(exc) = self.pending_exception.take() {
                                    val.push_to(&mut self.stack);
                                    if !self.handle_exception(exc) {
                                        return JsValue::Undefined;
                                    }
                                    continue;
                                }
                            } else {
                                match &val {
                                    JsValue::Object(proto_rc) => {
                                        if !native_object::set_prototype_of_internal(
                                            self,
                                            obj_rc,
                                            Some(proto_rc.clone()),
                                        ) {
                                            let exc = self.make_type_error("Cannot set prototype");
                                            val.push_to(&mut self.stack);
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            continue;
                                        }
                                    }
                                    JsValue::Null => {
                                        if !native_object::set_prototype_of_internal(
                                            self, obj_rc, None,
                                        ) {
                                            let exc = self.make_type_error("Cannot set prototype");
                                            val.push_to(&mut self.stack);
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            continue;
                                        }
                                    }
                                    JsValue::Array(_) | JsValue::Function(_) => {
                                        native_object::object_set_prototype_of(self, &[obj.clone(), val.clone()]);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    } else if let Some(proxy) = native_proxy::is_proxy(&obj)
                        .then(|| obj.clone())
                        .or_else(|| self.inherited_proxy(&obj, &key_str))
                    {
                        let strict = self.frames[frame_idx].chunk.strict;
                        if let Some(exc) = self.proxy_assignment_error(&proxy, &key_str, &val, &obj, strict) {
                            if !self.handle_exception(exc) { return JsValue::Undefined; }
                            continue;
                        }
                    } else if let Some(setter) = self.find_setter(&obj, &key_str) {
                        let previous_property_name =
                            core::mem::replace(&mut self.current_property_name, key_str.clone().into());
                        let result = self.call_value(&setter, &[val.clone()], obj.clone());
                        self.current_property_name = previous_property_name;
                        // A native throw already installed the catch value on the stack.
                        if matches!(result, JsValue::Empty) {
                            continue;
                        }
                        if let Some(exc) = self.last_exception.take() {
                            val.push_to(&mut self.stack);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    } else if self.assignment_target_rejects_set(&obj, &key_str) {
                        if self.frames[frame_idx].chunk.strict {
                            let msg =
                                alloc::format!("Cannot assign to read only property '{}'", key_str);
                            let exc = self.make_type_error(&msg);
                            val.push_to(&mut self.stack);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    } else {
                        obj.set_property(key_str.into(), val.clone());
                    }
                    val.push_to(&mut self.stack);
                }
                Op::GetPropNamed(name_idx) => {
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);

                    if let JsValue::Array(array) = &obj {
                        let chunk = &self.frames[frame_idx].chunk;
                        if matches!(&chunk.constants[name_idx as usize], Constant::String(key) if key == "length") {
                            let array = array.borrow();
                            if self.plain_array(&array) {
                                JsValue::Number(array.len() as f64).push_to(&mut self.stack);
                                continue;
                            }
                        }
                    }

                    if let Constant::String(key) = &self.frames[frame_idx].chunk.constants[name_idx as usize] {
                        if !Self::is_private_name(key) {
                            match self.find_key(&obj, key) {
                                Found::Value(value) => {
                                    value.push_to(&mut self.stack);
                                    continue;
                                }
                                Found::Getter(getter) => {
                                    let name = key.clone();
                                    let previous =
                                        core::mem::replace(&mut self.current_property_name, name.into());
                                    self.invoke_function(&getter, &[], obj);
                                    self.current_property_name = previous;
                                    if core::mem::take(&mut self.unwinding) {
                                        return JsValue::Undefined;
                                    }
                                    continue;
                                }
                                Found::Unknown => {}
                            }
                        }
                    }

                    let name = self.get_const_string(frame_idx, name_idx);
                    if matches!(obj, JsValue::Null | JsValue::Undefined) {
                        if Self::is_nullish_safe_probe_key(&name) {
                            JsValue::Undefined.push_to(&mut self.stack);
                            continue;
                        }
                        #[cfg(feature = "host")]
                        if (name == "prototype"
                            && std::env::var_os("LIBJS_DEBUG_PROTOTYPE").is_some())
                            || std::env::var("LIBJS_DEBUG_NULLISH_PROP")
                                .map(|filter| filter.is_empty() || filter == name)
                                .unwrap_or(false)
                        {
                            let mut ctx = String::new();
                            let frame = &self.frames[frame_idx];
                            let max_back = ip.min(10);
                            for back in 1..=max_back {
                                let check_ip = ip - back;
                                if !ctx.is_empty() {
                                    ctx.push_str(" <- ");
                                }
                                match &frame.chunk.code[check_ip] {
                                    crate::bytecode::Op::LoadGlobal(ci)
                                    | crate::bytecode::Op::GetPropNamed(ci)
                                    | crate::bytecode::Op::SetPropNamed(ci) => {
                                        if let Some(crate::bytecode::Constant::String(s)) =
                                            frame.chunk.constants.get(*ci as usize)
                                        {
                                            ctx.push_str(&alloc::format!(
                                                "{:?}({})",
                                                frame.chunk.code[check_ip],
                                                s
                                            ));
                                        } else {
                                            ctx.push_str(&alloc::format!(
                                                "{:?}",
                                                frame.chunk.code[check_ip]
                                            ));
                                        }
                                    }
                                    op => ctx.push_str(&alloc::format!("{:?}", op)),
                                }
                            }
                            let local0 = self.frames[frame_idx]
                                .locals
                                .get(0)
                                .map(|v| v.get().to_js_string())
                                .unwrap_or_else(|| String::from("<none>"));
                            let local2 = self.frames[frame_idx]
                                .locals
                                .get(2)
                                .map(|v| v.get().type_of())
                                .unwrap_or("<none>");
                            let locals = self.frames[frame_idx]
                                .locals
                                .iter()
                                .enumerate()
                                .take(8)
                                .map(|(idx, v)| {
                                    let val = v.get();
                                    alloc::format!(
                                        "{}:{}={}",
                                        idx,
                                        val.type_of(),
                                        val.to_js_string()
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            let callers = self
                                .frames
                                .iter()
                                .enumerate()
                                .rev()
                                .take(6)
                                .map(|(depth, f)| {
                                    let op =
                                        f.ip.checked_sub(1)
                                            .and_then(|i| f.chunk.code.get(i).copied())
                                            .map(|op| self.describe_frame_op(f, op))
                                            .unwrap_or_else(|| String::from("<entry>"));
                                    let ctx = {
                                        let mut s = String::new();
                                        let start = f.ip.saturating_sub(5);
                                        let end = (f.ip + 4).min(f.chunk.code.len());
                                        for i in start..end {
                                            if !s.is_empty() {
                                                s.push_str(";");
                                            }
                                            let marker = if i + 1 == f.ip { "*" } else { "" };
                                            s.push_str(&alloc::format!(
                                                "{}{}:{}",
                                                marker,
                                                i,
                                                self.describe_frame_op(f, f.chunk.code[i])
                                            ));
                                        }
                                        s
                                    };
                                    let local_preview = f
                                        .locals
                                        .iter()
                                        .enumerate()
                                        .take(5)
                                        .map(|(idx, v)| {
                                            let val = v.get();
                                            alloc::format!("{}:{}", idx, val.type_of())
                                        })
                                        .collect::<Vec<_>>()
                                        .join(",");
                                    alloc::format!(
                                        "#{}:{}@{} len={} {} locals=[{}] ops=[{}]",
                                        depth,
                                        f.chunk.name.as_ref().map_or("<script>", |n| n.as_str()),
                                        f.ip,
                                        f.chunk.code.len(),
                                        op,
                                        local_preview,
                                        ctx
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" <- ");
                            std::eprintln!(
                                "[libjs-debug] nullish.{} frame={} ip={} context: {} local0={} local2={} locals=[{}] callers=[{}]",
                                name,
                                frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()),
                                ip,
                                ctx,
                                local0,
                                local2,
                                locals,
                                callers
                            );
                            self.log_engine(&alloc::format!("nullish.{} context: {}", name, ctx));
                        }
                        let msg = alloc::format!(
                            "Cannot read properties of {} (reading '{}')",
                            if matches!(obj, JsValue::Null) {
                                "null"
                            } else {
                                "undefined"
                            },
                            name
                        );
                        let exc = self.make_type_error(&msg);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                    // Private member brand check (ES2023 §7.3.29 PrivateGet)
                    } else if Self::is_private_name(&name) {
                        let private_name = Self::mangle_private_name(&name);
                        let has_private = self.has_private_member(&obj, &private_name);
                        if has_private {
                            if let Some(getter) = self.find_getter(&obj, &private_name) {
                                let previous_property_name = core::mem::replace(
                                    &mut self.current_property_name,
                                    private_name.clone().into(),
                                );
                                self.invoke_function(&getter, &[], obj.clone());
                                self.current_property_name = previous_property_name;
                                if core::mem::take(&mut self.unwinding) {
                                    return JsValue::Undefined;
                                }
                            } else {
                                let val = self.get_property_with_proto(&obj, &private_name);
                                val.push_to(&mut self.stack);
                            }
                        } else {
                            // Check prototype for private method/accessor (installed on proto)
                            let proto_val = self.get_property_with_proto(&obj, &private_name);
                            if !matches!(proto_val, JsValue::Undefined) {
                                // Private getter without getter on this brand
                                if let Some(getter) = self.find_getter(&obj, &private_name) {
                                    let previous_property_name = core::mem::replace(
                                        &mut self.current_property_name,
                                        private_name.clone().into(),
                                    );
                                    self.invoke_function(&getter, &[], obj.clone());
                                    self.current_property_name = previous_property_name;
                                    if core::mem::take(&mut self.unwinding) {
                                        return JsValue::Undefined;
                                    }
                                } else {
                                    proto_val.push_to(&mut self.stack);
                                }
                            } else {
                                let msg = alloc::format!(
                                    "Cannot read private member {} from an object whose class did not declare it",
                                    name
                                );
                                let exc = self.make_type_error(&msg);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                            }
                        }
                    } else if let Some(proxy) = self.inherited_proxy(&obj, &name) {
                        let val = native_proxy::proxy_get_for(self, &proxy, &name, &obj)
                            .unwrap_or(JsValue::Undefined);
                        val.push_to(&mut self.stack);
                    } else if let JsValue::Object(ref o) = obj {
                        if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                            if self.enter_proxy_get(&obj, &name, &obj) {
                                continue;
                            }
                            let val = native_proxy::proxy_get(self, &obj, &name)
                                .unwrap_or(JsValue::Undefined);
                            val.push_to(&mut self.stack);
                        } else if let Some(getter) = self.find_getter(&obj, &name) {
                            let previous_property_name =
                                core::mem::replace(&mut self.current_property_name, name.clone());
                            self.invoke_function(&getter, &[], obj.clone());
                            self.current_property_name = previous_property_name;
                            if core::mem::take(&mut self.unwinding) {
                                return JsValue::Undefined;
                            }
                        } else {
                            let (val, holder) = lookup_property_with_holder(o, name.as_str());
                            if holder.is_some() {
                                val.push_to(&mut self.stack);
                            } else if name == "_DumpException" {
                                self.stack
                                    .push(native_fn("_DumpException", dump_exception_noop));
                            } else {
                                // Fall back to the full slow path for the
                                // edge cases (`primitive_value` String wrapper,
                                // typed-array index access, etc.) that the IC
                                // helper does not understand.
                                let val = self.get_or_named(&obj, name.as_str());
                                val.push_to(&mut self.stack);
                            }
                        }
                    } else if let Some(getter) = self.find_getter(&obj, &name) {
                        let previous_property_name =
                            core::mem::replace(&mut self.current_property_name, name.clone());
                        self.invoke_function(&getter, &[], obj.clone());
                        self.current_property_name = previous_property_name;
                        if core::mem::take(&mut self.unwinding) {
                            return JsValue::Undefined;
                        }
                    } else {
                        let val = self.get_or_named(&obj, &name);
                        val.push_to(&mut self.stack);
                    }
                }
                Op::SetPropNamed(name_idx) => {
                    let mut val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(receiver) = &obj {
                        let constants = &self.frames[frame_idx].chunk.constants;
                        if let Constant::String(key) = &constants[name_idx as usize] {
                            if key != "__proto__" && !Self::is_private_name(key) {
                                let frame = &self.frames[frame_idx];
                                if matches!(frame.chunk.code.get(frame.ip), Some(Op::Pop))
                                    && self.can_fuse(1)
                                    && self.store_discarded(receiver, key, &mut val)
                                {
                                    self.frames[frame_idx].ip += 1;
                                    self.steps += 1;
                                    continue;
                                }
                                if fusion::store_kept(receiver, key, &val) {
                                    val.push_to(&mut self.stack);
                                    continue;
                                }
                            }
                        }
                    }
                    if self.converts_store(&obj, &val) {
                        let Some(text) = self.string_of(&val) else {
                            let exc = self.pending_exception.take().unwrap_or(JsValue::Undefined);
                            val.push_to(&mut self.stack);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        };
                        val = JsValue::String(text.into());
                    }
                    let name = self.get_const_string(frame_idx, name_idx);
                    // TypeError: setting property on null/undefined.
                    if matches!(obj, JsValue::Null | JsValue::Undefined) {
                        let msg = alloc::format!(
                            "Cannot set properties of {} (setting '{}')",
                            if matches!(obj, JsValue::Null) {
                                "null"
                            } else {
                                "undefined"
                            },
                            name
                        );
                        let exc = self.make_type_error(&msg);
                        val.push_to(&mut self.stack);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    // Private member write check (ES2023 §7.3.30 PrivateSet)
                    if Self::is_private_name(&name) {
                        let private_name = Self::mangle_private_name(&name);
                        // Check if the target has this private name
                        let has_own = self.has_private_member(&obj, &private_name);
                        if has_own {
                            // Field exists on own object — check if it's a method (not writable)
                            let is_method = match &obj {
                                JsValue::Object(o) => {
                                    matches!(o.borrow().get(&private_name), JsValue::Function(_))
                                        && !o
                                            .borrow()
                                            .properties
                                            .get(&private_name)
                                            .map_or(false, |p| p.writable)
                                }
                                JsValue::Function(f) => {
                                    let func = f.borrow();
                                    matches!(
                                        func.own_props.get(&private_name),
                                        Some(JsValue::Function(_))
                                    ) && !func
                                        .own_props
                                        .contains_key(&alloc::format!("__set_{}", private_name))
                                }
                                _ => false,
                            };
                            if is_method {
                                let msg =
                                    alloc::format!("Private method '{}' is not writable", name);
                                let exc = self.make_type_error(&msg);
                                val.push_to(&mut self.stack);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                            // Check for setter (accessor property)
                            if let Some(setter) = self.find_setter(&obj, &private_name) {
                                let result = self.call_value(&setter, &[val.clone()], obj.clone());
                                // A native throw already installed the catch value on the stack.
                                if matches!(result, JsValue::Empty) {
                                    continue;
                                }
                                if let Some(exc) = self.last_exception.take() {
                                    val.push_to(&mut self.stack);
                                    if !self.handle_exception(exc) {
                                        return JsValue::Undefined;
                                    }
                                    continue;
                                }
                            } else {
                                obj.set_property(private_name.clone(), val.clone());
                            }
                        } else {
                            // Check prototype for private method/accessor
                            let proto_val = self.get_property_with_proto(&obj, &private_name);
                            if matches!(proto_val, JsValue::Function(_)) {
                                // Trying to write to a private method — TypeError
                                let msg =
                                    alloc::format!("Private method '{}' is not writable", name);
                                let exc = self.make_type_error(&msg);
                                val.push_to(&mut self.stack);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                            // Check for setter on prototype
                            if let Some(setter) = self.find_setter(&obj, &private_name) {
                                let result = self.call_value(&setter, &[val.clone()], obj.clone());
                                // A native throw already installed the catch value on the stack.
                                if matches!(result, JsValue::Empty) {
                                    continue;
                                }
                                if let Some(exc) = self.last_exception.take() {
                                    val.push_to(&mut self.stack);
                                    if !self.handle_exception(exc) {
                                        return JsValue::Undefined;
                                    }
                                    continue;
                                }
                            } else {
                                let msg = alloc::format!(
                                    "Cannot write private member {} to an object whose class did not declare it",
                                    name
                                );
                                let exc = self.make_type_error(&msg);
                                val.push_to(&mut self.stack);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                        }
                        val.push_to(&mut self.stack);
                        continue;
                    }
                    // `__proto__` assignment updates the actual prototype chain.
                    if name == "__proto__" {
                        if let JsValue::Object(obj_rc) = &obj {
                            // Per ES B.2.2.1: route Proxy receivers through the
                            // setPrototypeOf trap so handler exceptions propagate.
                            let is_proxy = obj_rc.borrow().internal_tag.as_deref()
                                == Some(native_proxy::PROXY_TAG);
                            if is_proxy && matches!(val, JsValue::Object(_) | JsValue::Null) {
                                let _ = native_proxy::proxy_set_prototype_of(self, &obj, &val);
                                if let Some(exc) = self.pending_exception.take() {
                                    val.push_to(&mut self.stack);
                                    if !self.handle_exception(exc) {
                                        return JsValue::Undefined;
                                    }
                                    continue;
                                }
                            } else {
                                match &val {
                                    JsValue::Object(proto_rc) => {
                                        if !native_object::set_prototype_of_internal(
                                            self,
                                            obj_rc,
                                            Some(proto_rc.clone()),
                                        ) {
                                            let exc = self.make_type_error("Cannot set prototype");
                                            val.push_to(&mut self.stack);
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            continue;
                                        }
                                    }
                                    JsValue::Null => {
                                        if !native_object::set_prototype_of_internal(
                                            self, obj_rc, None,
                                        ) {
                                            let exc = self.make_type_error("Cannot set prototype");
                                            val.push_to(&mut self.stack);
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            continue;
                                        }
                                    }
                                    JsValue::Array(_) | JsValue::Function(_) => {
                                        native_object::object_set_prototype_of(self, &[obj.clone(), val.clone()]);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    } else if let Some(proxy) = native_proxy::is_proxy(&obj)
                        .then(|| obj.clone())
                        .or_else(|| self.inherited_proxy(&obj, &name))
                    {
                        let strict = self.frames[frame_idx].chunk.strict;
                        if let Some(exc) = self.proxy_assignment_error(&proxy, &name, &val, &obj, strict) {
                            if !self.handle_exception(exc) { return JsValue::Undefined; }
                            continue;
                        }
                    } else {
                        // Check for setter (accessor property)
                        if let Some(setter) = self.find_setter(&obj, &name) {
                            let previous_property_name =
                                core::mem::replace(&mut self.current_property_name, name.clone());
                            let result = self.call_value(&setter, &[val.clone()], obj.clone());
                            self.current_property_name = previous_property_name;
                            // A native throw already installed the catch value on the stack.
                            if matches!(result, JsValue::Empty) {
                                continue;
                            }
                            if let Some(exc) = self.last_exception.take() {
                                val.push_to(&mut self.stack);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                        } else if self.assignment_target_rejects_set(&obj, &name) {
                            if self.frames[frame_idx].chunk.strict {
                                let msg = alloc::format!(
                                    "Cannot assign to read only property '{}'",
                                    name
                                );
                                let exc = self.make_type_error(&msg);
                                val.push_to(&mut self.stack);
                                if !self.handle_exception(exc) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                        } else {
                            obj.set_property(name.into(), val.clone());
                        }
                    }
                    val.push_to(&mut self.stack);
                }
                Op::NewObject => {
                    Self::plain_object(&self.object_proto, &mut self.realm_allocations).push_to(&mut self.stack);
                }
                Op::NewArray(count) => {
                    let start = self.stack.len().saturating_sub(count as usize);
                    let elements: Vec<JsValue> = self.stack.drain(start..).collect();
                    Self::literal_array(&mut self.realm_allocations, elements).push_to(&mut self.stack);
                }
                Op::NewLiteral(names) => {
                    let Constant::Names(names) = &self.frames[frame_idx].chunk.constants[names as usize] else {
                        unreachable!("the compiler adds the names of a literal")
                    };
                    let start = self.stack.len().saturating_sub(names.len());
                    let object = Self::literal_object(
                        &self.object_proto, &mut self.realm_allocations, names, self.stack.drain(start..),
                    );
                    object.push_to(&mut self.stack);
                }

                // ── Constructors ──
                Op::New(argc) => {
                    self.new_object(argc as usize);
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }
                Op::NewSpread => {
                    // Stack: [..., callee, args_array]
                    let args_val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let args: Vec<JsValue> = match &args_val {
                        JsValue::Array(arr) => arr.borrow().to_dense_vec(),
                        _ => Vec::new(),
                    };
                    // Push expanded args back onto the stack and dispatch as
                    // a normal `new` call. The callee is already in place.
                    for arg in &args {
                        self.stack.push(arg.clone());
                    }
                    self.new_object(args.len());
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }
                Op::SuperCall(argc) => {
                    self.super_call(argc as usize);
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }
                Op::SuperCallSpread => {
                    // Stack: [..., SuperClass, args_array]
                    let args_val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let args: Vec<JsValue> = match &args_val {
                        JsValue::Array(arr) => arr.borrow().to_dense_vec(),
                        _ => Vec::new(),
                    };
                    // Push super class + expanded args back, then call super_call.
                    // super_call expects: [..., SuperClass, arg1, ..., argN]
                    // SuperClass is already on the stack.
                    for arg in &args {
                        self.stack.push(arg.clone());
                    }
                    self.super_call(args.len());
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }

                Op::SetSuperClass => {
                    // Stack: [..., Constructor, SuperClass]
                    let super_val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    // ES2023 §15.7.11 ClassDefinitionEvaluation:
                    // SuperClass must be null or a constructable function.
                    if !matches!(super_val, JsValue::Null) {
                        let is_ctor = matches!(super_val, JsValue::Function(_))
                            || self.is_constructable_value(&super_val);
                        if !is_ctor {
                            let exc = self.make_type_error(
                                "Class extends value is not a constructor or null",
                            );
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        // SuperClass.prototype must be an object or null.
                        let proto = self.get_property_invoking_getter(&super_val, "prototype");
                        if !matches!(
                            proto,
                            JsValue::Object(_) | JsValue::Null | JsValue::Function(_)
                        ) && !proto.is_array()
                        {
                            // Undefined prototype means bound function without prototype — TypeError
                            let exc = self.make_type_error(
                                "Class extends value does not have valid prototype property",
                            );
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                    if let Some(JsValue::Function(ref ctor_fn)) = self.stack.last() {
                        // A subclass inherits both instance properties through
                        // its prototype and static members through the constructor.
                        let mut ctor = ctor_fn.borrow_mut();
                        if !super_val.is_null() {
                            ctor.object_proto = Some(super_val.clone());
                        }
                        ctor.super_class = Some(super_val);
                    }
                }

                // ── Special operators ──
                Op::Typeof => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    JsValue::String(self.type_names.of(&val)).push_to(&mut self.stack);
                }
                Op::Void => {
                    self.stack.pop();
                    JsValue::Undefined.push_to(&mut self.stack);
                }
                Op::Delete => {
                    let key = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    // ES2023 §13.5.1.2: ToObject on null/undefined throws TypeError
                    if matches!(obj, JsValue::Null | JsValue::Undefined) {
                        let type_str = if matches!(obj, JsValue::Null) {
                            "null"
                        } else {
                            "undefined"
                        };
                        let msg = alloc::format!("Cannot convert {} to object", type_str);
                        let exc = self.make_type_error(&msg);
                        JsValue::Bool(false).push_to(&mut self.stack);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    let Some(key_str) = self.coerce_property_key(key) else {
                        return JsValue::Undefined;
                    };
                    let success = if native_proxy::is_proxy(&obj) {
                        let deleted = native_proxy::proxy_delete(self, &obj, &key_str);
                        if let Some(exc) = self.pending_exception.take() {
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        deleted.unwrap_or(false)
                    } else {
                        let deleted = obj.delete_property(&key_str);
                        self.forget_global(&obj, &key_str, deleted);
                        deleted
                    };
                    // Strict mode: TypeError when deleting non-configurable property.
                    if !success && self.frames[frame_idx].chunk.strict {
                        let msg = alloc::format!(
                            "Cannot delete property '{}' of {}",
                            key_str,
                            if matches!(obj, JsValue::Object(_)) {
                                "#<Object>"
                            } else {
                                "value"
                            }
                        );
                        let exc = self.make_type_error(&msg);
                        JsValue::Bool(false).push_to(&mut self.stack);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    JsValue::Bool(success).push_to(&mut self.stack);
                }
                Op::InstanceOf => {
                    let right = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let left = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let decider = self.instance_decider(&right);
                    if decider.is_some() || self.pending_exception.is_some() {
                        let result = decider.map_or(JsValue::Undefined, |method| {
                            self.call_value(&method, core::slice::from_ref(&left), right.clone())
                        });
                        if let Some(error) = self.last_exception.take().or_else(|| self.pending_exception.take()) {
                            if !self.handle_exception(error) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                        JsValue::Bool(result.to_boolean()).push_to(&mut self.stack);
                        continue;
                    }
                    // ES2023 §13.10.2: TypeError if right side is not callable.
                    if !right.is_function() {
                        let exc =
                            self.make_type_error("Right-hand side of instanceof is not callable");
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    let result = self.instance_of(&left, &right);
                    JsValue::Bool(result).push_to(&mut self.stack);
                }
                Op::In => {
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key = self.stack.pop().unwrap_or(JsValue::Undefined);
                    // ES2023 §13.10.2: TypeError if right side is not an object.
                    if !matches!(
                        obj,
                        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
                    ) {
                        let key_text = self.coerce_property_key(key.clone()).unwrap_or_default();
                        let msg = alloc::format!(
                            "Cannot use 'in' operator to search for '{}' in {}",
                            key_text,
                            obj.type_of()
                        );
                        let exc = self.make_type_error(&msg);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    let Some(key_str) = self.coerce_property_key(key) else {
                        return JsValue::Undefined;
                    };
                    let result = self.has_property(&obj, &key_str).unwrap_or(false);
                    if let Some(error) = self.pending_exception.take() {
                        if !self.handle_exception(error) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    JsValue::Bool(result).push_to(&mut self.stack);
                }
                Op::ToPropertyKey => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key = match &val {
                        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
                            let prim = self.to_primitive_for_op(val, "string");
                            if let Some(error) = self.pending_exception.take() {
                                if !self.handle_exception(error) {
                                    return JsValue::Undefined;
                                }
                                continue;
                            }
                            JsValue::String(prim.to_js_string().into())
                        }
                        _ => JsValue::String(val.to_js_string().into()),
                    };
                    key.push_to(&mut self.stack);
                }

                // ── Iteration ──
                Op::GetIterator => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let iter_obj = self.create_iterator(&val);
                    if matches!(iter_obj, JsValue::Empty) {
                        continue;
                    }
                    if let Some(exc) = self.pending_exception.take() {
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    iter_obj.push_to(&mut self.stack);
                }
                Op::GetForInIterator => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    // This snapshot never escapes the operand stack. Unlike
                    // for-of, for-in has no .next() or .return() protocol.
                    let keys = self.collect_for_in_keys(&val);
                    if let Some(exc) = self.pending_exception.take() {
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    self.stack.push(if keys.is_empty() {
                        JsValue::Undefined
                    } else {
                        fast::key_list(keys, &val)
                    });
                }
                Op::ForInNext => {
                    // Move each key once instead of cloning it and rewriting
                    // an internal iterator object's index property every time.
                    let key = self.stack.last().and_then(fast::next_key);
                    let more = key.is_some();
                    self.stack.push(key.unwrap_or(JsValue::Undefined));
                    JsValue::Bool(more).push_to(&mut self.stack);
                }
                Op::IterNext => {
                    // Pop the iterator, advance it, push it back + value + has_more.
                    let iter = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let (value, has_more) = self.iter_next_for(&iter);
                    if matches!(value, JsValue::Empty) {
                        continue;
                    }
                    if let Some(exc) = self.pending_exception.take() {
                        let exc = self.close_iterator_on_abrupt(&iter, exc);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    iter.push_to(&mut self.stack);
                    value.push_to(&mut self.stack);
                    JsValue::Bool(has_more).push_to(&mut self.stack);
                }
                Op::IterCollectRest => {
                    let iter = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let mut items = Vec::new();
                    let mut resumed_via_exception = false;
                    loop {
                        let (value, has_more) = self.iter_next_for(&iter);
                        if matches!(value, JsValue::Empty) {
                            resumed_via_exception = true;
                            break;
                        }
                        if let Some(exc) = self.pending_exception.take() {
                            let exc = self.close_iterator_on_abrupt(&iter, exc);
                            if !self.handle_exception(exc) {
                                return JsValue::Undefined;
                            }
                            resumed_via_exception = true;
                            break;
                        }
                        if !has_more {
                            break;
                        }
                        items.push(value);
                    }
                    if resumed_via_exception {
                        continue;
                    }
                    iter.push_to(&mut self.stack);
                    JsValue::new_array(items).push_to(&mut self.stack);
                }
                Op::IteratorClose => {
                    let iter = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    let return_fn = self.get_property_invoking_getter(&iter, "return");
                    if let Some(exc) = self.last_exception.take() {
                        self.pending_exception = Some(exc);
                    }
                    if matches!(return_fn, JsValue::Undefined | JsValue::Null) {
                        continue;
                    }
                    if !return_fn.is_function() {
                        self.pending_exception = Some(
                            self.make_type_error("IteratorClose return method is not callable"),
                        );
                    } else {
                        let result = self.call_value(&return_fn, &[], iter.clone());
                        if let Some(exc) = self.last_exception.take() {
                            self.pending_exception = Some(exc);
                        } else if !matches!(
                            result,
                            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
                        ) {
                            self.pending_exception =
                                Some(self.make_type_error(
                                    "IteratorClose return() must return an object",
                                ));
                        }
                    }
                    if let Some(exc) = self.pending_exception.take() {
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                    }
                }

                // ── Exception handling ──
                Op::TryCatch(catch_off, _finally_off) => {
                    let catch_ip = (self.frames[frame_idx].ip as i32 + catch_off) as usize;
                    self.try_handlers.push(TryHandler {
                        catch_ip,
                        stack_depth: self.stack.len(),
                        frame_depth: self.frames.len(),
                    });
                }
                Op::TryEnd => {
                    self.try_handlers.pop();
                }
                Op::Throw => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let detail = self.describe_exception(&val);
                    let stack_info = self.frame_stack_summary(6);
                    // Log with extra detail for non-Error thrown values (like `false`)
                    if matches!(&val, JsValue::Bool(_) | JsValue::Number(_) | JsValue::Null) {
                        self.log_engine(&format!(
                            "[libjs] exception thrown NON-ERROR: {:?} [{}]",
                            val, stack_info
                        ));
                    } else {
                        self.log_engine(&format!(
                            "[libjs] exception thrown: {} [{}]",
                            detail, stack_info
                        ));
                    }
                    if !self.handle_exception(val) {
                        return JsValue::Undefined;
                    }
                }

                // ── Inc/Dec ──
                Op::Update { increment, postfix } => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let prim = self.to_primitive_for_op(val, "number");
                    if self.pending_exception.is_some() {
                        continue;
                    }
                    let (old, next) = if let JsValue::BigInt(n) = prim {
                        let delta = JsBigInt::from_i64(if increment {1} else {-1});
                        let next = n.add(&delta);
                        (JsValue::BigInt(n), JsValue::BigInt(next.into()))
                    } else {
                        let n = native_array::to_number_vm(self, &prim);
                        if self.pending_exception.is_some() {
                            continue;
                        }
                        (JsValue::Number(n), JsValue::Number(if increment {n + 1.0} else {n - 1.0}))
                    };
                    if let Some(size) = postfix {
                        let index = self.stack.len().saturating_sub(size as usize);
                        self.stack.insert(index, old);
                    }
                    next.push_to(&mut self.stack);
                }

                // ── This ──
                Op::LoadThis => {
                    let this_val = self.frame_this(frame_idx);
                    this_val.push_to(&mut self.stack);
                }

                // ── Spread / ArrayPush ──
                Op::Spread => {
                    // Stack: [..., target_array, value_to_spread]
                    // Pop both, extend target with elements of value, push target back.
                    let src = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let tgt = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let JsValue::Array(tgt_rc) = &tgt {
                        match &src {
                            JsValue::Array(src_rc) => {
                                let src_a = src_rc.borrow();
                                let mut tgt_a = tgt_rc.borrow_mut();
                                tgt_a.extend_from(&src_a);
                            }
                            JsValue::String(s) => {
                                for ch in s.chars() {
                                    let mut cs = String::new();
                                    cs.push(ch);
                                    tgt_rc.borrow_mut().push(JsValue::String(cs.into()));
                                }
                            }
                            JsValue::Object(src_rc) => {
                                if src_rc.borrow().internal_tag.as_deref() == Some("__arguments__")
                                {
                                    let len =
                                        src.get_property("length").to_number().max(0.0) as usize;
                                    let mut tgt_a = tgt_rc.borrow_mut();
                                    for idx in 0..len {
                                        let name = self.index_name(idx);
                                        tgt_a.push(src.get_property(&name));
                                    }
                                    drop(tgt_a);
                                    tgt.push_to(&mut self.stack);
                                    continue;
                                }
                                // Use Symbol.iterator protocol
                                let depth_before = self.frames.len();
                                let sym_iter_key = native_symbol::WELL_KNOWN_ITERATOR;
                                let iter_fn = self.get_property_invoking_getter(&src, sym_iter_key);
                                if let Some(exc) = self.pending_exception.take().or_else(|| self.last_exception.take()) {
                                    if !self.handle_exception(exc) {
                                        return JsValue::Undefined;
                                    }
                                    continue;
                                }
                                let mut spread_exc_handled = false;
                                if iter_fn.is_function() {
                                    let iterator = self.call_value(&iter_fn, &[], src.clone());
                                    if self.frames.len() < depth_before {
                                        tgt.push_to(&mut self.stack);
                                        continue;
                                    }
                                    // Propagate unhandled exceptions from call_value
                                    if let Some(exc) = self.last_exception.take() {
                                        self.pending_exception = Some(exc);
                                    }
                                    if let Some(exc) = self.pending_exception.take() {
                                        if !self.handle_exception(exc) {
                                            return JsValue::Undefined;
                                        }
                                        // handle_exception already set up the stack for the catch block
                                        continue;
                                    }
                                    // ES spec 7.4.1: if iterator is not an object, throw TypeError
                                    if !matches!(iterator, JsValue::Object(_) | JsValue::Array(_)) {
                                        let err = self.make_type_error(
                                            "Result of the Symbol.iterator method is not an object",
                                        );
                                        if !self.handle_exception(err) {
                                            return JsValue::Undefined;
                                        }
                                        continue;
                                    }
                                    // Call next() repeatedly
                                    loop {
                                        let next_fn =
                                            self.get_property_with_proto(&iterator, "next");
                                        if !next_fn.is_function() {
                                            break;
                                        }
                                        let next_result =
                                            self.call_value(&next_fn, &[], iterator.clone());
                                        if self.frames.len() < depth_before {
                                            break;
                                        }
                                        // Propagate unhandled exceptions from call_value
                                        if let Some(exc) = self.last_exception.take() {
                                            self.pending_exception = Some(exc);
                                        }
                                        if let Some(exc) = self.pending_exception.take() {
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            // handle_exception already set up the stack for the catch block
                                            spread_exc_handled = true;
                                            break;
                                        }
                                        let done =
                                            self.get_property_invoking_getter(&next_result, "done");
                                        if let Some(exc) = self.pending_exception.take() {
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            spread_exc_handled = true;
                                            break;
                                        }
                                        if done.to_boolean() {
                                            break;
                                        }
                                        let value = self
                                            .get_property_invoking_getter(&next_result, "value");
                                        if let Some(exc) = self.pending_exception.take() {
                                            if !self.handle_exception(exc) {
                                                return JsValue::Undefined;
                                            }
                                            spread_exc_handled = true;
                                            break;
                                        }
                                        tgt_rc.borrow_mut().push(value);
                                    }
                                }
                                if spread_exc_handled {
                                    continue;
                                }
                            }
                            _ => {}
                        }
                    }
                    tgt.push_to(&mut self.stack);
                }
                Op::ObjectSpread => {
                    // Stack: [..., target_object, source_object]
                    // CopyDataProperties: copy all own enumerable properties of source into target.
                    // Getters must be invoked (ES2023 §7.3.25 CopyDataProperties).
                    let src = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let tgt = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(target) = &tgt {
                        self.copy_data_properties(target, &src, &[]);
                        if let Some(error) = self.pending_exception.take() {
                            if !self.handle_exception(error) {
                                return JsValue::Undefined;
                            }
                            continue;
                        }
                    }
                    // target_object already on top of stack; nothing to push
                }
                Op::ArrayPush => {
                    // Stack: [..., target_array, value]
                    // Pop both, push value to target, push target back.
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let tgt = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let JsValue::Array(tgt_rc) = &tgt {
                        if matches!(val, JsValue::Empty) {
                            tgt_rc.borrow_mut().length += 1;
                        } else {
                            tgt_rc.borrow_mut().push(val);
                        }
                    }
                    tgt.push_to(&mut self.stack);
                }
                Op::LoadArgsArray(start) => {
                    // Create an Array containing all call arguments from index `start` onward.
                    let all = &self.frames[frame_idx].all_args;
                    let elems = all.get(start as usize..).unwrap_or_default().to_vec();
                    JsValue::new_array(elems).push_to(&mut self.stack);
                }
                Op::LoadArgumentsObject => {
                    let all = self.frames[frame_idx].all_args.clone();
                    let obj = JsValue::new_object();
                    if let JsValue::Object(obj_rc) = &obj {
                        let mut o = obj_rc.borrow_mut();
                        o.internal_tag = Some(String::from("__arguments__"));
                        o.prototype = Some(self.object_proto.clone());
                        o.set_hidden(String::from("length"), JsValue::Number(all.len() as f64));
                        if !self.frames[frame_idx].chunk.strict {
                            o.set_hidden(String::from("callee"), self.frames[frame_idx].self_ref.clone());
                        }
                        for (idx, arg) in all.into_iter().enumerate() {
                            o.properties.insert_key(self.index_name(idx), Property::data(arg));
                        }
                    }
                    obj.push_to(&mut self.stack);
                }
                Op::LoadSelf => {
                    let self_val = self.frames[frame_idx].self_ref.clone();
                    self_val.push_to(&mut self.stack);
                }
                Op::ToText => {
                    if matches!(self.stack.last(), Some(JsValue::String(text)) if !text.starts_with("__symbol_")) {
                        continue;
                    }
                    let value = self.stack.pop().unwrap_or(JsValue::Undefined);
                    match native_string::arg_to_text_checked(self, &value) {
                        Some(text) => JsValue::String(text).push_to(&mut self.stack),
                        None => {
                            let error = self.pending_exception.take().unwrap_or(JsValue::Undefined);
                            if !self.handle_exception(error) { return JsValue::Undefined; }
                        }
                    }
                }
                Op::NewTarget => {
                    // Walk up call frames to find the nearest constructor call.
                    // Arrow functions lexically inherit new.target (ES2023 §15.3).
                    let mut target = JsValue::Undefined;
                    for fi in (0..self.frames.len()).rev() {
                        let f = &self.frames[fi];
                        if f.is_constructor {
                            target = f.new_target.clone();
                            break;
                        }
                        // Check if this frame is an arrow function — arrows inherit new.target.
                        let is_arrow_frame = if let JsValue::Function(ref func_rc) = f.self_ref {
                            let borrowed = func_rc.borrow();
                            if let FnKind::Bytecode(ref ch) = borrowed.kind {
                                ch.is_arrow
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if !is_arrow_frame {
                            break; // Non-arrow, non-constructor → new.target is undefined
                        }
                    }
                    target.push_to(&mut self.stack);
                }
                Op::CallSpread => {
                    let count = self.unpack_arguments();
                    self.call_function(count);
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }
                Op::CallMethodSpread => {
                    // Stack: [..., this_obj, method_fn, args_array]
                    let count = self.unpack_arguments();
                    self.call_method(count);
                    if core::mem::take(&mut self.unwinding) {
                        return JsValue::Undefined;
                    }
                }

                // ── Async ──
                Op::Await if self.frames[frame_idx].chunk.is_generator => {
                    let value = self.stack.pop().unwrap_or(JsValue::Undefined);
                    self.suspend_generator(value, native_generator::Pause::Await);
                    return JsValue::Undefined;
                }
                Op::AsyncIteration(step) => self.async_iteration(step),
                Op::Await => {
                    let value = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let promise = native_promise::promise_resolve(self, &[value]);
                    // The script runner has no asynchronous module evaluation
                    // record. Preserve its direct result for settled top-level
                    // expressions without running arbitrary jobs in this frame.
                    if !self.frames[frame_idx].chunk.is_async {
                        let value = promise.get_property("__value");
                        if promise.get_property("__state").to_js_string() == "rejected" {
                            self.pending_exception = Some(value);
                        } else {
                            value.push_to(&mut self.stack);
                        }
                        continue;
                    }

                    // Even an already-fulfilled promise resumes in a later job.
                    // Running sibling jobs here recursively enters the renderer
                    // and can exhaust the call stack on a flat list of items.
                    let target = native_promise::make_pending_promise(self);
                    let mut frame = self.frames.pop().unwrap();
                    let stack = self.stack.split_off(frame.stack_base);
                    let base = self.try_handlers.partition_point(|h| h.frame_depth <= frame_idx);
                    let mut handlers = self.try_handlers.split_off(base);
                    for handler in &mut handlers {
                        handler.frame_depth = 1;
                        handler.stack_depth -= frame.stack_base;
                    }
                    frame.stack_base = 0;
                    let id = self.register_async_continuation(frame, stack, handlers, target.clone());
                    let id = JsValue::Number(id as f64);
                    let fulfilled = Self::make_bound_native_callback(
                        "__async_await_fulfill__", async_await_fulfill_runner, vec![id.clone()],
                    );
                    let rejected = Self::make_bound_native_callback(
                        "__async_await_reject__", async_await_reject_runner, vec![id],
                    );
                    // Await uses the internal reaction operation, independent
                    // of user changes to Promise.prototype.then.
                    let saved_this = core::mem::replace(&mut self.current_this, promise);
                    native_promise::promise_then(self, &[fulfilled, rejected]);
                    self.current_this = saved_this;
                    if self.frames.len() <= self.run_target_depth {
                        return target;
                    }
                    target.push_to(&mut self.stack);
                }

                Op::Yield | Op::YieldDelegate => {
                    let value = self.stack.pop().unwrap_or(JsValue::Undefined);
                    use native_generator::{Delegate, Pause, Step};
                    let (value, pause) = if !matches!(op, Op::YieldDelegate) {
                        (value, Pause::Yield)
                    } else if self.frames[frame_idx].chunk.is_async {
                        (value, Pause::Delegate(None))
                    } else {
                        match Delegate::start(self, value) {
                            Ok((delegate, Step::Yield(result))) => (result, Pause::Delegate(Some(delegate))),
                            Ok((_, Step::Done(value))) => {
                                value.push_to(&mut self.stack);
                                continue;
                            }
                            Err(error) => {
                                self.pending_exception = Some(error);
                                continue;
                            }
                        }
                    };
                    self.suspend_generator(value, pause);
                    return JsValue::Undefined;
                }

                Op::GeneratorStart => {
                    let start_ip = self.frames[frame_idx].ip;
                    let start_locals = self.frames[frame_idx].locals.clone();
                    let stack_base = self.frames[frame_idx].stack_base;
                    let start_stack: Vec<JsValue> = self.stack[stack_base..].to_vec();
                    self.frames.pop();
                    self.stack.truncate(stack_base);
                    self.pending_generator_start = Some((start_ip, start_locals, start_stack));
                    JsValue::Undefined.push_to(&mut self.stack);
                    return self.stack.pop().unwrap_or(JsValue::Undefined);
                }

                Op::Debugger(script) => {
                    if let Some((target, hook)) = &mut self.debug_hook {
                        if *target == script {
                            hook(self.frames[frame_idx].chunk.line_map[ip], frame_idx);
                            if self.cancelled() { return JsValue::Undefined; }
                        }
                    }
                }
                Op::Nop => {}

                Op::CheckInitialized(name) => {
                    if matches!(self.stack.last(), Some(JsValue::Empty)) {
                        let name = self.get_const_string(frame_idx, name);
                        let error = self.make_reference_error(&format!(
                            "Cannot access '{}' before initialization", name
                        ));
                        if !self.handle_exception(error) {
                            return JsValue::Undefined;
                        }
                    }
                }
                Op::ThrowConstant(name) => {
                    let name = self.get_const_string(frame_idx, name);
                    let error = self.make_type_error(&format!(
                        "Assignment to constant variable '{}'", name
                    ));
                    if !self.handle_exception(error) {
                        return JsValue::Undefined;
                    }
                }
                Op::RequireObjectCoercible => {
                    let val = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if matches!(val, JsValue::Null | JsValue::Undefined) {
                        let type_str = if matches!(val, JsValue::Null) {
                            "null"
                        } else {
                            "undefined"
                        };
                        let msg =
                            format!("Cannot destructure '{}' as it is {}.", type_str, type_str);
                        let exc = self.make_type_error(&msg);
                        if !self.handle_exception(exc) {
                            return JsValue::Undefined;
                        }
                    }
                }

                Op::ObjectRest(count) => {
                    // Stack: [..., source, key 1 ... key n] -> [..., object with the other properties]
                    let taken = self.stack.split_off(self.stack.len() - count as usize);
                    let taken: Vec<JsStr> = taken.iter().map(JsValue::to_js_string).map(JsStr::from).collect();
                    let source = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let rest = JsValue::new_object();
                    if let JsValue::Object(rest) = &rest {
                        self.copy_data_properties(rest, &source, &taken);
                    }
                    if let Some(error) = self.pending_exception.take() {
                        if !self.handle_exception(error) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    rest.push_to(&mut self.stack);
                }

                Op::CloneLocal(slot) | Op::ResetLocal(slot) => {
                    let reset = matches!(op, Op::ResetLocal(_));
                    if let Some(local) = self.frames[frame_idx].locals.get_mut(slot as usize) {
                        // Only allocate another cell if a closure still points
                        // at the previous one. Direct slots never need a clone.
                        if let LocalSlot::Cell(cell) = local {
                            if Rc::strong_count(cell) > 1 {
                                let value = if reset { JsValue::Empty } else { cell.borrow().clone() };
                                *cell = Rc::new(CapturedCell::new(value));
                                continue;
                            }
                        }
                        if reset {local.set(JsValue::Empty);}
                    }
                }
                Op::NewRegExp(pattern_idx, flags_idx) => {
                    let pattern = self.get_const_string(frame_idx, pattern_idx);
                    let flags = self.get_const_string(frame_idx, flags_idx);
                    if let Err(message) = native_regexp::check(self, &pattern, &flags) {
                        let error = self.make_syntax_error(&message);
                        if !self.handle_exception(error) {
                            return JsValue::Undefined;
                        }
                        continue;
                    }
                    let regexp = native_regexp::create_regexp_object(self, &pattern, &flags);
                    regexp.push_to(&mut self.stack);
                }
                Op::DefineGetter(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let getter_fn = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(obj_rc) = &obj {
                        let mut o = obj_rc.borrow_mut();
                        let existing_setter =
                            o.properties.get(&name).and_then(|p| p.setter().cloned());
                        o.define_descriptor(name.into(), Property::accessor(Some(getter_fn), existing_setter));
                    } else if let JsValue::Function(fn_rc) = &obj {
                        // Static getters on class constructors (which are Functions).
                        let mut f = fn_rc.borrow_mut();
                        f.own_props.insert(name.clone().into(), JsValue::Undefined); // placeholder
                        drop(f);
                        // Store getter in the accessor system via a wrapper object.
                        // For now, use own_props with a special accessor-aware lookup.
                        // Actually: Functions store properties in own_props as plain values.
                        // We need to use the object-like property system.
                        // Workaround: store getter as __get_<name> and patch find_getter.
                        let mut f = fn_rc.borrow_mut();
                        f.own_props.remove(&name);
                        f.own_props
                            .insert(alloc::format!("__get_{}", name), getter_fn);
                        f.own_props.insert(
                            alloc::format!("__desc_enumerable_{}", name),
                            JsValue::Bool(false),
                        );
                        f.own_props.insert(
                            alloc::format!("__desc_configurable_{}", name),
                            JsValue::Bool(true),
                        );
                    }
                }
                Op::DefineGetterComputed => {
                    let getter_fn = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key_val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let Some(name) = self.coerce_property_key(key_val) else {
                        return JsValue::Undefined;
                    };
                    let obj = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(obj_rc) = &obj {
                        let mut o = obj_rc.borrow_mut();
                        let existing_setter =
                            o.properties.get(&name).and_then(|p| p.setter().cloned());
                        o.define_descriptor(name.into(), Property::accessor(Some(getter_fn), existing_setter));
                    } else if let JsValue::Function(fn_rc) = &obj {
                        let mut f = fn_rc.borrow_mut();
                        f.own_props.remove(&name);
                        f.own_props
                            .insert(alloc::format!("__get_{}", name), getter_fn);
                        f.own_props.insert(
                            alloc::format!("__desc_enumerable_{}", name),
                            JsValue::Bool(false),
                        );
                        f.own_props.insert(
                            alloc::format!("__desc_configurable_{}", name),
                            JsValue::Bool(true),
                        );
                    }
                }
                Op::DefineSetter(name_idx) => {
                    let name = self.get_const_string(frame_idx, name_idx);
                    let setter_fn = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(obj_rc) = &obj {
                        let mut o = obj_rc.borrow_mut();
                        let existing_getter =
                            o.properties.get(&name).and_then(|p| p.getter().cloned());
                        o.define_descriptor(name.into(), Property::accessor(existing_getter, Some(setter_fn)));
                    } else if let JsValue::Function(fn_rc) = &obj {
                        let mut f = fn_rc.borrow_mut();
                        f.own_props
                            .insert(alloc::format!("__set_{}", name), setter_fn);
                        f.own_props.insert(
                            alloc::format!("__desc_enumerable_{}", name),
                            JsValue::Bool(false),
                        );
                        f.own_props.insert(
                            alloc::format!("__desc_configurable_{}", name),
                            JsValue::Bool(true),
                        );
                    }
                }
                Op::DefineSetterComputed => {
                    let setter_fn = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key_val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let Some(name) = self.coerce_property_key(key_val) else {
                        return JsValue::Undefined;
                    };
                    let obj = self.stack.last().cloned().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(obj_rc) = &obj {
                        let mut o = obj_rc.borrow_mut();
                        let existing_getter =
                            o.properties.get(&name).and_then(|p| p.getter().cloned());
                        o.define_descriptor(name.into(), Property::accessor(existing_getter, Some(setter_fn)));
                    } else if let JsValue::Function(fn_rc) = &obj {
                        let mut f = fn_rc.borrow_mut();
                        f.own_props
                            .insert(alloc::format!("__set_{}", name), setter_fn);
                        f.own_props.insert(
                            alloc::format!("__desc_enumerable_{}", name),
                            JsValue::Bool(false),
                        );
                        f.own_props.insert(
                            alloc::format!("__desc_configurable_{}", name),
                            JsValue::Bool(true),
                        );
                    }
                }
                Op::DefineField => {
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let key = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let done = match self.coerce_property_key(key) {
                        Some(key) => self.define_field(&obj, key, val.clone()),
                        None => false,
                    };
                    val.push_to(&mut self.stack);
                    if !done {
                        let error = self.pending_exception.take().unwrap_or(JsValue::Undefined);
                        if !self.handle_exception(error) {
                            return JsValue::Undefined;
                        }
                    }
                }
                Op::DefineMethod(name_idx) => {
                    // Like SetPropNamed but non-enumerable (for class methods per ES2023 §14.5.14).
                    let name = self.get_const_string(frame_idx, name_idx);
                    let val = self.stack.pop().unwrap_or(JsValue::Undefined);
                    let obj = self.stack.pop().unwrap_or(JsValue::Undefined);
                    if let JsValue::Object(obj_rc) = &obj {
                        let mut o = obj_rc.borrow_mut();
                        o.properties.insert(
                            name.into(),
                            Property {
                                order: 0,
                                value: val.clone(),
                                writable: true,
                                enumerable: false,
                                configurable: true,
                                accessors: None,
                            },
                        );
                    } else if let JsValue::Function(fn_rc) = &obj {
                        // Static methods on class constructors.
                        let mut f = fn_rc.borrow_mut();
                        f.own_props.insert(name.clone().into(), val.clone());
                        f.own_props.insert(
                            alloc::format!("__desc_writable_{}", name),
                            JsValue::Bool(true),
                        );
                        f.own_props.insert(
                            alloc::format!("__desc_enumerable_{}", name),
                            JsValue::Bool(false),
                        );
                        f.own_props.insert(
                            alloc::format!("__desc_configurable_{}", name),
                            JsValue::Bool(true),
                        );
                    }
                    val.push_to(&mut self.stack);
                }
            }
        }
    }

    /// `LIBJS_SAMPLE=<ms>` prints the running functions at that interval.
    #[cfg(feature = "host")]
    fn sample_frames(&self) {
        use std::sync::{Mutex, OnceLock};
        use std::time::{Duration, Instant};
        static INTERVAL: OnceLock<Option<Duration>> = OnceLock::new();
        static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
        let interval = INTERVAL.get_or_init(|| std::env::var("LIBJS_SAMPLE").ok()?.parse().ok().map(Duration::from_millis));
        let Some(interval) = *interval else { return };
        let Ok(mut next) = NEXT.lock() else { return };
        let now = Instant::now();
        if next.is_some_and(|next| now < next) {
            return;
        }
        *next = Some(now + interval);
        let frames: Vec<String> = self.frames.iter().rev().take(10).map(|frame| {
            let name = frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str());
            let text = frame.chunk.source.text().unwrap_or("");
            alloc::format!("{name}@{} `{}`", frame.ip, text.chars().take(160).collect::<String>().replace('\n', " "))
        }).collect();
        std::eprintln!("[libjs-sample] {}", frames.join(" <- "));
    }

    #[cfg(feature = "host")]
    fn dump_step_limit_profile(&self) {
        std::eprintln!(
            "[libjs-profile] step_limit={} steps={} frames={} stack={}",
            self.step_limit,
            self.steps,
            self.frames.len(),
            self.stack.len()
        );
        for (depth, frame) in self.frames.iter().enumerate().rev().take(8) {
            let chunk = &frame.chunk;
            let ip = frame.ip.min(chunk.code.len());
            let name = chunk.name.as_ref().map_or("<script>", |n| n.as_str());
            let line = if ip == 0 {
                chunk.line_map.get(0).copied().unwrap_or(0)
            } else {
                chunk
                    .line_map
                    .get(ip.saturating_sub(1))
                    .copied()
                    .unwrap_or(0)
            };
            std::eprintln!(
                "[libjs-profile] frame depth={} name={} ip={}/{} line={} locals={} base={}",
                depth,
                name,
                ip,
                chunk.code.len(),
                line,
                frame.locals.len(),
                frame.stack_base
            );
            let start = ip.saturating_sub(8);
            let end = (ip + 8).min(chunk.code.len());
            for idx in start..end {
                let marker = if idx == ip { "=>" } else { "  " };
                let line = chunk.line_map.get(idx).copied().unwrap_or(0);
                std::eprintln!(
                    "[libjs-profile] {} {:06} line={} {}",
                    marker,
                    idx,
                    line,
                    self.describe_frame_op(frame, chunk.code[idx])
                );
            }
        }
    }

    #[cfg(feature = "host")]
    fn debug_stack_op(&self, frame_idx: usize, ip: usize, label: &str) {
        let Some(frame) = self.frames.get(frame_idx) else {
            return;
        };
        let code = &frame.chunk.code;
        let start = ip.saturating_sub(4);
        let end = (ip + 5).min(code.len());
        let interesting = (start..end).any(|idx| match code[idx] {
            Op::LoadGlobal(ci) => {
                matches!(frame.chunk.constants.get(ci as usize), Some(Constant::String(s)) if s == "__import__" || s == "__dynamic_import__")
            }
            Op::LoadConst(ci) => {
                matches!(frame.chunk.constants.get(ci as usize), Some(Constant::String(s)) if s.contains("chunk-BTZNkQMO") || s.contains("chunk-D2EXcC4W") || s.contains("chunk-C07D3bSM"))
            }
            _ => false,
        });
        if !interesting {
            return;
        }
        let op = code.get(ip).copied().unwrap_or(Op::Nop);
        let tail = self
            .stack
            .iter()
            .enumerate()
            .rev()
            .take(8)
            .map(|(idx, value)| {
                alloc::format!("{}:{}:{}", idx, value.type_of(), value.to_js_string())
            })
            .collect::<Vec<_>>()
            .join(",");
        std::eprintln!(
            "[libjs-stack] {} frame={} ip={} base={} len={} op={} tail=[{}]",
            label,
            frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()),
            ip,
            frame.stack_base,
            self.stack.len(),
            self.describe_frame_op(frame, op),
            tail
        );
    }

    #[cfg(feature = "host")]
    fn describe_frame_op(&self, frame: &CallFrame, op: Op) -> String {
        match op {
            Op::LoadLocal(slot) => {
                return format!(
                    "LoadLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            Op::InitLocal(slot) => {
                return format!(
                    "InitLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            Op::StoreLocal(slot) => {
                return format!(
                    "StoreLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            Op::CloneLocal(slot) => {
                return format!(
                    "CloneLocal({}) {}",
                    slot,
                    frame
                        .chunk
                        .local_names
                        .get(slot as usize)
                        .map(|s| s.as_str())
                        .unwrap_or("<unnamed>")
                );
            }
            _ => {}
        }
        self.describe_op(&frame.chunk, op)
    }

    #[cfg(feature = "host")]
    fn describe_op(&self, chunk: &Chunk, op: Op) -> String {
        let const_str = |idx: u16| -> Option<&str> {
            match chunk.constants.get(idx as usize) {
                Some(Constant::String(s)) => Some(s.as_str()),
                _ => None,
            }
        };
        match op {
            Op::LoadConst(idx) => match chunk.constants.get(idx as usize) {
                Some(Constant::String(s)) => format!("LoadConst({}) \"{}\"", idx, s),
                Some(Constant::Number(n)) => format!("LoadConst({}) {}", idx, n),
                Some(Constant::Function(f)) => {
                    format!(
                        "LoadConst({}) <fn {}>",
                        idx,
                        f.name.as_ref().map_or("<anon>", |n| n.as_str())
                    )
                }
                Some(_) => format!("LoadConst({}) <const>", idx),
                None => format!("LoadConst({}) <missing>", idx),
            },
            Op::LoadGlobal(idx) => format!(
                "LoadGlobal({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::LoadGlobalSafe(idx) => format!(
                "LoadGlobalSafe({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::StoreGlobal(idx) => format!(
                "StoreGlobal({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::StoreGlobalDirect(idx) => format!(
                "StoreGlobalDirect({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::GetPropNamed(idx) => format!(
                "GetPropNamed({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::SetPropNamed(idx) => format!(
                "SetPropNamed({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::LoadUpvalue(idx) => format!(
                "LoadUpvalue({}) {}",
                idx,
                chunk
                    .upvalue_names
                    .get(idx as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("<unnamed>")
            ),
            Op::StoreUpvalue(idx) => format!(
                "StoreUpvalue({}) {}",
                idx,
                chunk
                    .upvalue_names
                    .get(idx as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("<unnamed>")
            ),
            Op::DefineMethod(idx) => format!(
                "DefineMethod({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::DefineGetter(idx) => format!(
                "DefineGetter({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::DefineSetter(idx) => format!(
                "DefineSetter({}) {}",
                idx,
                const_str(idx).unwrap_or("<non-string>")
            ),
            Op::NewRegExp(pattern, flags) => format!(
                "NewRegExp({},{}) /{}/{}",
                pattern,
                flags,
                const_str(pattern).unwrap_or("<non-string>"),
                const_str(flags).unwrap_or("<non-string>")
            ),
            _ => format!("{:?}", op),
        }
    }

    // ── Helpers ──

    pub fn load_constant(&self, frame_idx: usize, idx: u16) -> JsValue {
        match &self.frames[frame_idx].chunk.constants[idx as usize] {
            Constant::Number(n) => JsValue::Number(*n),
            Constant::Template(texts) => self.templates.object(texts),
            Constant::String(s) => JsValue::String(s.clone()),
            // Only `NewLiteral` refers to them.
            Constant::Names(_) => JsValue::Undefined,
            Constant::BigInt(s) => {
                JsValue::BigInt(native_bigint::parse(s).unwrap_or_else(JsBigInt::zero).into())
            }
            Constant::Function(chunk) => {
                let func = JsFunction {
                    name: chunk.name.clone(),
                    kind: FnKind::Bytecode(chunk.clone()),
                    object_proto: None,
                    this_binding: None,
                    upvalues: self.no_captures.clone(),
                    prototype: None,
                    own_props: Default::default(),
                    arity: Some(chunk.param_count as u32),
                    extras: Default::default(),
                };
                JsValue::Function(Rc::new(RefCell::new(func)))
            }
        }
    }

    pub fn get_const_string(&self, frame_idx: usize, idx: u16) -> JsStr {
        match &self.frames[frame_idx].chunk.constants[idx as usize] {
            Constant::String(s) => s.clone(),
            Constant::Number(n) => format_number(*n).into(),
            _ => JsStr::default(),
        }
    }

    /// Get a property value, automatically invoking getters if the property is an accessor.
    /// Unlike `get_property_with_proto` which returns the getter function, this method
    /// calls the getter and returns its result. Exceptions from getters are propagated
    /// via `pending_exception` / `last_exception`.
    pub fn get_property_invoking_getter(&mut self, obj: &JsValue, key: &str) -> JsValue {
        self.get_for_receiver(obj, key, obj)
    }

    /// `O.[[Get]](key, receiver)`.
    pub fn get_for_receiver(&mut self, obj: &JsValue, key: &str, receiver: &JsValue) -> JsValue {
        if let Found::Value(value) = self.find_named(obj, key) {
            return value;
        }
        if native_proxy::is_proxy(obj) {
            // A direct access reports the proxy itself to its trap.
            return native_proxy::proxy_get_for(self, obj, key, receiver).unwrap_or(JsValue::Undefined);
        }
        if let Some(proxy) = self.inherited_proxy(obj, key) {
            return native_proxy::proxy_get_for(self, &proxy, key, receiver).unwrap_or(JsValue::Undefined);
        }
        if let Some(getter) = self.find_getter(obj, key) {
            let previous_property_name =
                core::mem::replace(&mut self.current_property_name, String::from(key).into());
            let result = self.call_value(&getter, &[], receiver.clone());
            self.current_property_name = previous_property_name;
            // Propagate unhandled exceptions from getter call
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            result
        } else {
            self.get_or_named(obj, key)
        }
    }

    /// `O.[[Set]](key, value, receiver)`. None leaves an exception pending.
    pub fn set_for_receiver(
        &mut self,
        obj: &JsValue,
        key: &str,
        value: &JsValue,
        receiver: &JsValue,
    ) -> Option<bool> {
        if let Some(proxy) = native_proxy::is_proxy(obj)
            .then(|| obj.clone())
            .or_else(|| self.inherited_proxy(obj, key))
        {
            return native_proxy::proxy_set_for(self, &proxy, key, value, receiver);
        }
        if let Some(setter) = self.find_setter(obj, key) {
            let previous = core::mem::replace(&mut self.current_property_name, String::from(key).into());
            self.call_value(&setter, &[value.clone()], receiver.clone());
            self.current_property_name = previous;
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            return self.pending_exception.is_none().then_some(true);
        }
        if self.assignment_target_rejects_set(obj, key) {
            return Some(false);
        }
        // Integer-indexed objects swallow writes outside their bounds.
        if let (JsValue::Object(o), Some(index)) = (obj, try_parse_index(key)) {
            let o = o.borrow();
            if o.internal_tag.as_deref() == Some(native_typed_array::TYPED_ARRAY_TAG)
                && native_typed_array::typed_array_get_index(&o, index).is_none_or(|v| v.is_undefined())
            {
                return Some(true);
            }
        }
        // The property is created on the receiver. A receiving proxy without
        // a defineProperty trap stores it on its target.
        let mut target = receiver.clone();
        while let Some(next) = native_proxy::proxy_target(&target) {
            target = next;
        }
        if !matches!(target, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
            return Some(false);
        }
        if Self::refuses_own_value(&target, key) {
            return Some(false);
        }
        target.set_property(String::from(key), value.clone());
        Some(true)
    }

    /// Whether the object itself, without its prototypes, can not take a
    /// value under this name.
    fn refuses_own_value(target: &JsValue, key: &str) -> bool {
        let refuses = |properties: &crate::table::Table<Property>, exists: bool| match properties.get(key) {
            Some(own) => own.is_accessor() || !own.writable,
            None => !exists && properties.has(&crate::table::NON_EXTENSIBLE),
        };
        match target {
            JsValue::Object(object) => refuses(&object.borrow().properties, false),
            JsValue::Array(array) => {
                let array = array.borrow();
                let exists = key == "length" || try_parse_index(key).is_some_and(|index| array.has(index));
                refuses(&array.properties, exists)
            }
            JsValue::Function(function) => {
                let own = &function.borrow().own_props;
                !own.contains_key(key) && matches!(own.get("__non_extensible__"), Some(JsValue::Bool(true)))
            }
            _ => true,
        }
    }

    /// The Proxy that takes over a lookup of `key` in the prototype chain,
    /// unless an object before it owns the key.
    pub(crate) fn inherited_proxy(&self, obj: &JsValue, key: &str) -> Option<JsValue> {
        if !self.proxies {
            return None;
        }
        let mut current = obj.clone();
        for _ in 0..1024 {
            let next = match &current {
                JsValue::Object(o) => {
                    let o = o.borrow();
                    if o.internal_tag.as_deref() == Some(native_proxy::PROXY_TAG)
                        || o.properties.contains_key(key)
                    {
                        return None;
                    }
                    JsValue::Object(o.prototype.clone()?)
                }
                JsValue::Array(a) => {
                    let a = a.borrow();
                    if key == "length"
                        || a.properties.contains_key(key)
                        || try_parse_index(key).is_some_and(|index| a.has(index))
                    {
                        return None;
                    }
                    native_array::array_effective_proto_value(self, &a)
                }
                JsValue::Function(f) => {
                    let f = f.borrow();
                    if native_object::function_has_own(&f, key) {
                        return None;
                    }
                    f.object_proto.clone()?
                }
                _ => return None,
            };
            if native_proxy::is_proxy(&next) {
                return Some(next);
            }
            current = next;
        }
        None
    }

    /// Whether a list of the document that computes its entries has the one
    /// with this index. None for everything else.
    pub(crate) fn lists_index(&mut self, obj: &JsValue, key: &str) -> Option<bool> {
        let JsValue::Object(list) = obj else { return None };
        if !matches!(list.borrow().internal_tag.as_deref(), Some("StyleSheetList" | "CSSRuleList")) {
            return None;
        }
        let index = try_parse_index(key)?;
        Some((index as f64) < self.get_property_invoking_getter(obj, "length").to_number())
    }

    pub fn has_property(&mut self, obj: &JsValue, key: &str) -> Option<bool> {
        Some(self.has_ordinary_property(obj, key)?
            || self.pending_exception.is_none() && self.find_named_property(obj, key).is_some())
    }

    fn has_ordinary_property(&mut self, obj: &JsValue, key: &str) -> Option<bool> {
        if let Some(listed) = self.lists_index(obj, key) {
            return Some(listed);
        }
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return native_proxy::proxy_has(self, obj, key);
            }
        }
        if let Some(proxy) = self.inherited_proxy(obj, key) {
            return native_proxy::proxy_has(self, &proxy, key);
        }
        if let Some(foreign) = native_object::foreign_prototype(self, obj) {
            let own = matches!(obj, JsValue::Object(o) if o.borrow().has(key));
            return if own { Some(true) } else { self.has_ordinary_property(&foreign, key) };
        }
        let has = match obj {
            JsValue::Object(o) => {
                let borrowed = o.borrow();
                if borrowed.internal_tag.as_deref()
                    == Some(crate::vm::native_typed_array::TYPED_ARRAY_TAG)
                {
                    if let Some(idx) = try_parse_index(key) {
                        crate::vm::native_typed_array::typed_array_get_index(&borrowed, idx)
                            .is_some()
                            || borrowed.has(key)
                    } else {
                        borrowed.has(key)
                    }
                } else {
                    borrowed.has(key)
                }
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if let Some(idx) = try_parse_index(key) {
                    a.has(idx)
                        || a.properties.contains_key(key)
                        || !crate::vm::native_array::array_effective_proto_value(self, &a)
                            .get_property(key)
                            .is_undefined()
                } else {
                    key == "length"
                        || a.properties.contains_key(key)
                        || !crate::vm::native_array::array_effective_proto_value(self, &a)
                            .get_property(key)
                            .is_undefined()
                }
            }
            JsValue::Function(f) => {
                // A static accessor exists even when its getter returns
                // undefined. Inspect descriptors without running user code.
                let mut current = f.clone();
                for _ in 0..1024 {
                    let parent = {
                        let func = current.borrow();
                        if native_object::function_has_own(&func, key) {
                            return Some(true);
                        }
                        func.object_proto.clone()
                    };
                    match parent {
                        Some(JsValue::Function(next)) => current = next,
                        Some(parent) => return self.has_ordinary_property(&parent, key),
                        None => return Some(self.function_proto.borrow().has(key)),
                    }
                }
                false
            }
            JsValue::String(s) => {
                key == "length" || try_parse_index(key).is_some_and(|idx| idx < s.unit_len())
            }
            _ => false,
        };
        Some(has)
    }

    pub fn set_property_or_throw(&mut self, obj: &JsValue, key: &str, value: JsValue) -> bool {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return match native_proxy::proxy_set(self, obj, key, &value) {
                    Some(true) => true,
                    Some(false) => {
                        let err = self.make_type_error("Cannot assign to property");
                        self.throw_native(err);
                        false
                    }
                    None => false,
                };
            }
        }

        if let Some(proxy) = self.inherited_proxy(obj, key) {
            return match native_proxy::proxy_set_for(self, &proxy, key, &value, obj) {
                Some(true) => true,
                Some(false) => {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    false
                }
                None => false,
            };
        }
        if let Some(setter) = self.find_setter(obj, key) {
            let previous_property_name =
                core::mem::replace(&mut self.current_property_name, String::from(key).into());
            let _ = self.call_value(&setter, &[value], obj.clone());
            self.current_property_name = previous_property_name;
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            return self.pending_exception.is_none();
        }

        match obj {
            JsValue::Object(o) => {
                if let Some(prim) = o.borrow().primitive_value.as_deref() {
                    if let JsValue::String(s) = prim {
                        let is_index =
                            try_parse_index(key).is_some_and(|idx| idx < s.unit_len());
                        if key == "length" || is_index {
                            let err = self.make_type_error("Cannot assign to property");
                            self.throw_native(err);
                            return false;
                        }
                    }
                }
                let borrowed = o.borrow();
                let exists = borrowed.properties.contains_key(key);
                let accessor_without_setter = borrowed
                    .properties
                    .get(key)
                    .map(|p| p.is_accessor() && p.setter().is_none())
                    .unwrap_or(false);
                let readonly = borrowed
                    .properties
                    .get(key)
                    .map(|p| !p.writable && !p.is_accessor())
                    .unwrap_or(false);
                let non_extensible = borrowed.properties.has(&crate::table::NON_EXTENSIBLE);
                drop(borrowed);
                if accessor_without_setter || readonly || (!exists && non_extensible) {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
            }
            JsValue::Array(arr) => {
                let borrowed = arr.borrow();
                let exists = if let Some(idx) = try_parse_index(key) {
                    borrowed.has(idx) || borrowed.properties.contains_key(key)
                } else {
                    key == "length" || borrowed.properties.contains_key(key)
                };
                let accessor_without_setter = borrowed
                    .properties
                    .get(key)
                    .map(|p| p.is_accessor() && p.setter().is_none())
                    .unwrap_or(false);
                let readonly = borrowed
                    .properties
                    .get(key)
                    .map(|p| !p.writable && !p.is_accessor())
                    .unwrap_or(false);
                let non_extensible = borrowed.properties.has(&crate::table::NON_EXTENSIBLE);
                drop(borrowed);
                if accessor_without_setter || readonly || (!exists && non_extensible) {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
            }
            JsValue::Function(f) => {
                let borrowed = f.borrow();
                if key == "length" && !borrowed.own_props.contains_key("length") {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
                let exists = borrowed.own_props.contains_key(key)
                    || key == "name"
                    || key == "length"
                    || (key == "prototype" && !borrowed.kind.is_arrow());
                let non_extensible = matches!(
                    borrowed.own_props.get("__non_extensible__"),
                    Some(JsValue::Bool(true))
                );
                drop(borrowed);
                if !exists && non_extensible {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
            }
            _ => {}
        }

        obj.set_property(String::from(key), value);
        true
    }

    /// A class field becomes an own property. Setters and read-only values of
    /// the prototypes do not matter. False leaves an exception pending.
    fn define_field(&mut self, obj: &JsValue, key: JsStr, value: JsValue) -> bool {
        if let JsValue::Object(object) = obj {
            let mut object = object.borrow_mut();
            if object.internal_tag.is_none()
                && object.primitive_value.is_none()
                && !object.properties.contains_key(&key)
                && !object.properties.has(&crate::table::NON_EXTENSIBLE)
            {
                object.properties.insert(key.into(), crate::value::Property::data(value));
                return true;
            }
            if object.internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                drop(object);
                return self.create_data_property_or_throw(obj, &key, value);
            }
        }
        let descriptor = JsValue::new_object();
        descriptor.set_property("value".into(), value);
        for name in ["writable", "enumerable", "configurable"] {
            descriptor.set_property(name.into(), JsValue::Bool(true));
        }
        native_object::object_define_property(self, &[obj.clone(), JsValue::String(key), descriptor]);
        self.pending_exception.is_none()
    }

    /// Implements the `CreateDataPropertyOrThrow(O, P, V)` abstract operation.
    /// For Proxy receivers this dispatches the `defineProperty` trap so that
    /// rejections from user-defined handlers propagate.
    pub fn create_data_property_or_throw(
        &mut self,
        obj: &JsValue,
        key: &str,
        value: JsValue,
    ) -> bool {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                // Build a minimal data descriptor object for the trap.
                let desc = JsValue::new_object();
                desc.set_property(alloc::string::String::from("value"), value);
                desc.set_property(alloc::string::String::from("writable"), JsValue::Bool(true));
                desc.set_property(
                    alloc::string::String::from("enumerable"),
                    JsValue::Bool(true),
                );
                desc.set_property(
                    alloc::string::String::from("configurable"),
                    JsValue::Bool(true),
                );
                return match native_proxy::proxy_define_property(self, obj, key, &desc) {
                    Some(true) => true,
                    Some(false) => {
                        let err = self.make_type_error("Cannot define property");
                        self.throw_native(err);
                        false
                    }
                    None => false,
                };
            }
        }
        // Non-proxy: defining a brand-new own data property is equivalent to a
        // simple set for our model.
        obj.set_property(alloc::string::String::from(key), value);
        true
    }

    /// CopyDataProperties (ECMAScript 7.3.25). An error is left pending.
    fn copy_data_properties(&mut self, target: &Rc<RefCell<JsObject>>, source: &JsValue, excluded: &[JsStr]) {
        if is_symbol_value(source) {
            return;
        }
        if let JsValue::Object(from) = source {
            if !Rc::ptr_eq(from, target) && from.borrow().is_record() {
                target.borrow_mut().copy_record(&from.borrow(), excluded);
                return;
            }
        }
        // A proxy is asked about one key at a time.
        let proxy = native_proxy::is_proxy(source);
        let keys = if proxy {
            native_proxy::proxy_own_keys(self, source).unwrap_or_default()
        } else {
            native_object::enumerable_own(self, source, true)
        };
        for key in keys.into_iter().filter(|key| !excluded.contains(key)) {
            if self.pending_exception.is_some() {
                return;
            }
            if proxy {
                let descriptor = native_proxy::proxy_descriptor(self, source, &key);
                if self.pending_exception.is_some() {
                    return;
                }
                if !descriptor.get_property("enumerable").to_boolean() {
                    continue;
                }
            }
            let value = self.get_property_invoking_getter(source, &key);
            if self.pending_exception.is_some() {
                return;
            }
            target.borrow_mut().set_key(key, value);
        }
    }

    /// Implements the `?O.[[OwnPropertyKeys]]()` operation, dispatching to
    /// the `ownKeys` proxy trap when applicable. Propagates trap exceptions.
    pub fn own_property_keys(&mut self, obj: &JsValue) -> alloc::vec::Vec<JsStr> {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return native_proxy::proxy_own_keys(self, obj).unwrap_or_default();
            }
            return o.borrow().keys();
        }
        if let JsValue::Array(arr) = obj {
            let a = arr.borrow();
            let mut keys: alloc::vec::Vec<JsStr> =
                (0..a.length).map(|i| alloc::format!("{}", i).into()).collect();
            for k in a.properties.keys() {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
            return keys;
        }
        alloc::vec::Vec::new()
    }

    pub fn delete_property_or_throw(&mut self, obj: &JsValue, key: &str) -> bool {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return match native_proxy::proxy_delete(self, obj, key) {
                    Some(true) => true,
                    Some(false) => {
                        let err = self.make_type_error("Cannot delete property");
                        self.throw_native(err);
                        false
                    }
                    None => false,
                };
            }
        }
        let ok = obj.delete_property(key);
        self.forget_global(obj, key, ok);
        if !ok {
            let err = self.make_type_error("Cannot delete property");
            self.throw_native(err);
        }
        ok
    }

    fn has_private_member(&self, val: &JsValue, key: &str) -> bool {
        match val {
            JsValue::Object(obj) => obj.borrow().has(key),
            JsValue::Function(fn_rc) => {
                let f = fn_rc.borrow();
                f.own_props.contains_key(key)
                    || f.own_props.contains_key(&alloc::format!("__get_{}", key))
                    || f.own_props.contains_key(&alloc::format!("__set_{}", key))
            }
            _ => false,
        }
    }

    /// Get property with prototype chain lookup.
    /// Check for a getter in an object's property and return it (without invoking).
    /// Returns `Some(getter_fn)` if found, `None` if it's a data property or not found.
    pub fn find_getter(&self, val: &JsValue, key: &str) -> Option<JsValue> {
        if let JsValue::String(text) = val {
            // String exotic objects own length and in-bounds indices.
            // A prototype accessor must run with the original receiver
            // before a following method call evaluates its arguments.
            if key == "length" || try_parse_index(key).is_some_and(|i| i < text.unit_len()) {
                return None;
            }
            return self.find_getter(&JsValue::Object(self.string_proto.clone()), key);
        }
        if let JsValue::Object(obj) = val {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(key) {
                if prop.is_accessor() {
                    return prop.getter().cloned();
                }
                return None; // data property found, no getter
            }
            if matches!(o.internal_tag.as_deref(), Some(crate::value::HTML_DDA_TAG | "StyleSheetList" | "CSSRuleList" | "CSSStyleDeclaration"))
                && try_parse_index(key).is_some()
            {
                return o.properties.get("\0index").map(|p| p.value.clone());
            }
            // Walk prototype chain
            if let Some(ref proto) = o.prototype {
                let proto_val = JsValue::Object(proto.clone());
                drop(o);
                return self.find_getter(&proto_val, key);
            }
            // Natives create plain objects without a link; data properties
            // fall back to Object.prototype and accessors have to as well.
            if !Rc::ptr_eq(obj, &self.object_proto) && !o.properties.has(&crate::table::NULL_PROTO) {
                drop(o);
                return self.find_getter(&JsValue::Object(self.object_proto.clone()), key);
            }
        }
        if let JsValue::Array(arr) = val {
            let a = arr.borrow();
            if let Some(prop) = a.properties.get(key) {
                if prop.is_accessor() {
                    return prop.getter().cloned();
                }
                return None;
            }
            let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
            drop(a);
            if !proto.is_null() {
                return self.find_getter(&proto, key);
            }
            return None;
        }
        // Static getters on Function objects (class constructors).
        if let JsValue::Function(fn_rc) = val {
            let f = fn_rc.borrow();
            if let Some(getter) = f.own_props.getter(key) {
                return Some(getter.clone());
            }
            if f.own_props.contains_key(key) || matches!(key, "name" | "length" | "prototype") {
                return None;
            }
            let proto_val = f.object_proto.clone()
                .unwrap_or_else(|| JsValue::Object(self.function_proto.clone()));
            drop(f);
            return self.find_getter(&proto_val, key);
        }
        None
    }

    /// Check for a setter in an object's property chain.
    /// Check if the prototype chain has a read-only data property or
    /// an accessor property without a setter for the given key.
    fn proto_has_readonly_or_setter_undef(&self, val: &JsValue, key: &str) -> bool {
        if let JsValue::Object(obj) = val {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(key) {
                if prop.is_accessor() && prop.setter().is_none() {
                    return true;
                }
                if !prop.is_accessor() && !prop.writable {
                    return true;
                }
                return false;
            }
            if let Some(ref proto) = o.prototype {
                let proto_val = JsValue::Object(proto.clone());
                drop(o);
                return self.proto_has_readonly_or_setter_undef(&proto_val, key);
            }
        }
        false
    }

    /// Ordinary [[Set]] rejection cases shared by bytecode assignment ops.
    ///
    /// In sloppy mode these writes are ignored but the assignment expression
    /// still evaluates to the right-hand side. In strict mode the caller turns
    /// the rejection into a TypeError. This matters for inherited accessor
    /// descriptors: assigning through a prototype getter without a setter must
    /// not create a shadowing own property.
    fn assignment_target_rejects_set(&self, val: &JsValue, key: &str) -> bool {
        match val {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                if let Some(JsValue::String(text)) = o.primitive_value.as_deref() {
                    if key == "length" || try_parse_index(key).is_some_and(|index| index < text.unit_len()) {
                        return true;
                    }
                }
                if let Some(prop) = o.properties.get(key) {
                    return prop.is_accessor() || !prop.writable;
                }
                if o.properties.has(&crate::table::NON_EXTENSIBLE) {
                    return true;
                }
                if let Some(ref proto) = o.prototype {
                    let proto_val = JsValue::Object(proto.clone());
                    drop(o);
                    return self.proto_has_readonly_or_setter_undef(&proto_val, key);
                }
                false
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if let Some(prop) = a.properties.get(key) {
                    return prop.is_accessor() || !prop.writable;
                }
                a.properties.has(&crate::table::NON_EXTENSIBLE)
            }
            JsValue::Function(func) => {
                let f = func.borrow();
                if key == "name" || key == "length" {
                    return !f.own_props.contains_key(key);
                }
                false
            }
            _ => false,
        }
    }

    pub fn find_setter(&self, val: &JsValue, key: &str) -> Option<JsValue> {
        if let JsValue::Object(obj) = val {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(key) {
                if prop.is_accessor() {
                    return prop.setter().cloned();
                }
                return None;
            }
            if let Some(ref proto) = o.prototype {
                let proto_val = JsValue::Object(proto.clone());
                drop(o);
                return self.find_setter(&proto_val, key);
            }
            // Natives create plain objects without a link; data properties
            // fall back to Object.prototype and accessors have to as well.
            if !Rc::ptr_eq(obj, &self.object_proto) && !o.properties.has(&crate::table::NULL_PROTO) {
                drop(o);
                return self.find_setter(&JsValue::Object(self.object_proto.clone()), key);
            }
        }
        if let JsValue::Array(arr) = val {
            let a = arr.borrow();
            if let Some(prop) = a.properties.get(key) {
                if prop.is_accessor() {
                    return prop.setter().cloned();
                }
                return None;
            }
            let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
            drop(a);
            if !proto.is_null() {
                return self.find_setter(&proto, key);
            }
            return None;
        }
        // Static setters on Function objects (class constructors).
        if let JsValue::Function(fn_rc) = val {
            let f = fn_rc.borrow();
            let setter_key = alloc::format!("__set_{}", key);
            if let Some(setter) = f.own_props.get(&setter_key) {
                return Some(setter.clone());
            }
            if f.own_props.contains_key(key) || matches!(key, "name" | "length" | "prototype") {
                return None;
            }
            let proto_val = f.object_proto.clone()
                .unwrap_or_else(|| JsValue::Object(self.function_proto.clone()));
            drop(f);
            return self.find_setter(&proto_val, key);
        }
        None
    }

    pub fn get_property_with_proto(&self, val: &JsValue, key: &str) -> JsValue {
        match val {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                if let Some(idx) = try_parse_index(key) {
                    if let Some(value) =
                        crate::vm::native_typed_array::typed_array_get_index(&o, idx)
                    {
                        return value;
                    }
                }
                if let Some(prop) = o.properties.get(key) {
                    if prop.is_accessor() {
                        // Getter needs to be invoked by caller (VM run loop)
                        // Return undefined here; the VM will detect and call the getter
                        return prop.getter().cloned().unwrap_or(JsValue::Undefined);
                    }
                    return prop.value.clone();
                }
                if let Some(prim) = &o.primitive_value {
                    if let JsValue::String(s) = prim.as_ref() {
                        if key == "length" {
                            return JsValue::Number(s.unit_len() as f64);
                        }
                        if let Some(idx) = try_parse_index(key) {
                            if let Some(unit) = s.char_at(idx) {
                                return JsValue::String(unit.into());
                            }
                            return JsValue::Undefined;
                        }
                    }
                }
                let proto_override = o.properties.get("__proto__").map(|p| p.value.clone());
                let proto_obj = o.prototype.clone();
                let has_null_proto = matches!(
                    o.properties.get("__null_proto__").map(|p| &p.value),
                    Some(JsValue::Bool(true))
                );
                drop(o);
                if let Some(proto) = proto_override {
                    return if proto.is_null() {
                        JsValue::Undefined
                    } else {
                        self.get_property_with_proto(&proto, key)
                    };
                }
                if let Some(proto_rc) = proto_obj {
                    let found = get_proto_prop_rc(&proto_rc, key);
                    return match native_object::foreign_prototype(self, val) {
                        Some(foreign) if found.is_undefined() => self.get_property_with_proto(&foreign, key),
                        _ => found,
                    };
                }
                if has_null_proto {
                    JsValue::Undefined
                } else {
                    get_proto_prop_rc(&self.object_proto, key)
                }
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if key == "length" {
                    return JsValue::Number(a.len() as f64);
                }
                if let Some(idx) = try_parse_index(key) {
                    if let Some(prop) = a.properties.get(key) {
                        if prop.is_accessor() {
                            return prop.getter().cloned().unwrap_or(JsValue::Undefined);
                        }
                        return prop.value.clone();
                    }
                    if a.has(idx) {
                        return a.get(idx);
                    }
                    let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
                    drop(a);
                    return if proto.is_null() {
                        JsValue::Undefined
                    } else {
                        self.get_property_with_proto(&proto, key)
                    };
                }
                if let Some(prop) = a.properties.get(key) {
                    if prop.is_accessor() {
                        return prop.getter().cloned().unwrap_or(JsValue::Undefined);
                    }
                    return prop.value.clone();
                }
                let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
                drop(a);
                if proto.is_null() {
                    JsValue::Undefined
                } else {
                    self.get_property_with_proto(&proto, key)
                }
            }
            JsValue::String(s) => {
                if is_symbol_value(val) && key == "description" {
                    return native_symbol::symbol_description_from_raw(s);
                }
                if key == "length" {
                    return JsValue::Number(s.unit_len() as f64);
                }
                if let Some(idx) = try_parse_index(key) {
                    if let Some(unit) = s.char_at(idx) {
                                return JsValue::String(unit.into());
                            }
                }
                get_proto_prop_rc(&self.string_proto, key)
            }
            JsValue::Number(_) => get_proto_prop_rc(&self.number_proto, key),
            JsValue::Bool(_) => get_proto_prop_rc(&self.boolean_proto, key),
            JsValue::Function(f) => {
                let func = f.borrow();
                let constructable = match &func.kind {
                    FnKind::Bytecode(chunk) => chunk.is_constructable(),
                    FnKind::Native(_) => matches!(
                        func.own_props.get("__constructable__"),
                        Some(JsValue::Bool(true))
                    ),
                };
                let builtin_deleted = |name: &str| {
                    matches!(
                        func.own_props
                            .get(&alloc::format!("__deleted_builtin_{}", name)),
                        Some(JsValue::Bool(true))
                    )
                };
                // Check own properties first (static methods etc.)
                if let Some(v) = func.own_props.get(key) {
                    return v.clone();
                }
                if key == "name" && !builtin_deleted("name") {
                    return func
                        .name
                        .as_ref()
                        .map(|n| JsValue::String(n.clone().into()))
                        .unwrap_or(JsValue::String(String::new().into()));
                }
                if key == "length" && !builtin_deleted("length") {
                    let len = func.arity.map_or(func.params.len(), |n| n as usize);
                    return JsValue::Number(len as f64);
                }
                if key == "prototype" && !builtin_deleted("prototype") {
                    let generator = match &func.kind {
                        FnKind::Bytecode(chunk) if chunk.is_generator => Some(chunk.is_async),
                        _ => None,
                    };
                    if !constructable && generator.is_none() {
                        return JsValue::Undefined;
                    }
                    // Arrow functions have no .prototype (ES2023 §14.2.17)
                    if func.kind.is_arrow() {
                        return JsValue::Undefined;
                    }
                    // Bound functions have no own .prototype (ES2023 §10.4.1.3)
                    if func.this_binding.is_some() && func.prototype.is_none() {
                        drop(func);
                        return get_proto_prop_rc(&self.function_proto, key);
                    }
                    // Return the stored prototype object (shared across new calls).
                    if let Some(ref proto) = func.prototype {
                        return JsValue::Object(proto.clone());
                    }
                    // Create and cache a new prototype on first access.
                    // Set constructor back to the function (ES2023 §10.2.4).
                    drop(func);
                    let proto = Rc::new(RefCell::new(JsObject::new()));
                    proto.borrow_mut().prototype = Some(match generator {
                        Some(true) => self.async_generator_proto.clone(),
                        Some(false) => self.generator_proto.clone(),
                        None => self.object_proto.clone(),
                    });
                    if generator.is_none() {
                        proto
                            .borrow_mut()
                            .set_hidden(String::from("constructor"), JsValue::Function(f.clone()));
                    }
                    f.borrow_mut().prototype = Some(proto.clone());
                    return JsValue::Object(proto);
                }
                drop(func);
                if let Some(proto) = f.borrow().object_proto.clone() {
                    self.get_property_with_proto(&proto, key)
                } else {
                    get_proto_prop_rc(&self.function_proto, key)
                }
            }
            JsValue::BigInt(_) => get_proto_prop_rc(&self.bigint_proto, key),
            _ => JsValue::Undefined,
        }
    }

    fn converts_store(&self, target: &JsValue, value: &JsValue) -> bool {
        matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))
            && matches!(target, JsValue::Object(object) if object.borrow().stores_text)
    }

    /// ToString as host interfaces need it: objects convert themselves.
    /// `None` leaves the exception of the page pending.
    pub fn string_of(&mut self, value: &JsValue) -> Option<String> {
        native_string::arg_to_string_checked(self, value)
    }

    /// ES Abstract ToPrimitive(val, hint) — converts objects to primitives.
    /// Returns the primitive value, or Undefined if an exception was set in pending_exception.
    pub fn to_primitive_for_op(&mut self, val: JsValue, hint: &str) -> JsValue {
        // Already a primitive?
        if !matches!(
            val,
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
        ) {
            return val;
        }

        // Date objects override ToPrimitive: "default" hint becomes "string"
        // (per ES2023 §21.4.4.45 Date.prototype[@@toPrimitive])
        let effective_hint = if hint == "default" {
            if let JsValue::Object(obj) = &val {
                if obj.borrow().internal_tag.as_deref() == Some("__date__") {
                    "string"
                } else {
                    hint
                }
            } else {
                hint
            }
        } else {
            hint
        };

        // Check for Symbol.toPrimitive method
        // get_property_with_proto returns the getter function for accessor properties,
        // so we need to check if the property is an accessor and invoke the getter.
        let sym_to_prim_key = native_symbol::WELL_KNOWN_TO_PRIMITIVE;
        let raw_prop = self.get_property_with_proto(&val, sym_to_prim_key);
        let to_prim_fn = if raw_prop.is_function() {
            // Could be a getter or the actual toPrimitive function.
            // Check if the property is defined as an accessor on the object.
            let is_getter = if let JsValue::Object(obj) = &val {
                let o = obj.borrow();
                o.properties
                    .get(sym_to_prim_key)
                    .map(|p| p.is_accessor())
                    .unwrap_or(false)
            } else {
                false
            };
            if is_getter {
                // Invoke the getter to get the actual toPrimitive value
                let getter_result = self.call_value(&raw_prop, &[], val.clone());
                if let Some(exc) = self.last_exception.take() {
                    self.pending_exception = Some(exc);
                    return JsValue::Undefined;
                }
                if self.pending_exception.is_some() {
                    return JsValue::Undefined;
                }
                getter_result
            } else {
                raw_prop
            }
        } else {
            raw_prop
        };
        if to_prim_fn.is_function() {
            let hint_val = JsValue::String(alloc::string::String::from(effective_hint).into());
            let result = self.call_value(&to_prim_fn, &[hint_val], val.clone());
            if self.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
                return JsValue::Undefined;
            }
            // If result is still an object, throw TypeError
            if matches!(
                result,
                JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
            ) {
                let err = self.make_type_error("Cannot convert object to primitive value");
                self.pending_exception = Some(err);
                return JsValue::Undefined;
            }
            return result;
        } else if !matches!(to_prim_fn, JsValue::Undefined | JsValue::Null) {
            let err = self.make_type_error("@@toPrimitive is not callable");
            self.pending_exception = Some(err);
            return JsValue::Undefined;
        }

        // No Symbol.toPrimitive — use valueOf/toString
        // "string" hint: toString first, then valueOf
        // "number" and "default" hints: valueOf first, then toString
        let methods: &[&str] = if effective_hint == "string" {
            &["toString", "valueOf"]
        } else {
            &["valueOf", "toString"]
        };

        for &method_name in methods {
            let method = self.get_property_invoking_getter(&val, method_name);
            if self.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if method.is_function() {
                let result = self.call_value(&method, &[], val.clone());
                if self.pending_exception.is_some() {
                    return JsValue::Undefined;
                }
                // If the called function threw (unhandled → last_exception),
                // propagate it as pending_exception for the caller to handle.
                if let Some(exc) = self.last_exception.take() {
                    self.pending_exception = Some(exc);
                    return JsValue::Undefined;
                }
                // Primitive result — use it
                if !matches!(
                    result,
                    JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
                ) {
                    return result;
                }
                // Object/Function result — try next method
            }
        }

        // Both methods failed to return a primitive
        let err = self.make_type_error("Cannot convert object to primitive value");
        self.pending_exception = Some(err);
        JsValue::Undefined
    }

    pub fn op_add(&self, a: &JsValue, b: &JsValue) -> JsValue {
        match (a, b) {
            (JsValue::String(sa), _) => {
                let mut result = sa.clone();
                crate::units::append(result.make_mut(), &b.to_js_string());
                JsValue::String(result)
            }
            (_, JsValue::String(sb)) => {
                let mut result = a.to_js_string();
                crate::units::append(&mut result, sb);
                JsValue::String(result.into())
            }
            _ => JsValue::Number(a.to_number() + b.to_number()),
        }
    }

    /// ToPrimitive for operators, with a thrown exception as the error.
    fn operand(&mut self, value: JsValue, hint: &str) -> Result<JsValue, JsValue> {
        if !is_object_like(&value) {
            return Ok(value);
        }
        let primitive = self.to_primitive_for_op(value, hint);
        self.pending_exception.take().map_or(Ok(primitive), Err)
    }

    /// ToNumeric (ES2023 §7.1.3): a Number or a BigInt.
    fn to_numeric(&mut self, value: JsValue) -> Result<JsValue, JsValue> {
        let primitive = self.operand(value, "number")?;
        if matches!(primitive, JsValue::Number(_) | JsValue::BigInt(_)) {
            return Ok(primitive);
        }
        let number = native_array::to_number_vm(self, &primitive);
        self.pending_exception.take().map_or(Ok(JsValue::Number(number)), Err)
    }

    /// ApplyStringOrNumericBinaryOperator (§13.15.3) without addition.
    fn numeric_op(&mut self, op: &Op, a: JsValue, b: JsValue) -> Result<JsValue, JsValue> {
        let a = self.to_numeric(a)?;
        let b = self.to_numeric(b)?;
        match (&a, &b) {
            (JsValue::Number(a), JsValue::Number(b)) => Ok(number_op(op, *a, *b)),
            (JsValue::BigInt(a), JsValue::BigInt(b)) => {
                let zero = b.digits.is_empty();
                Ok(JsValue::BigInt(match op {
                    Op::Sub => a.sub(b).into(),
                    Op::Mul => a.mul(b).into(),
                    Op::Div | Op::Mod if zero => return Err(self.make_range_error("Division by zero")),
                    Op::Div => a.div(b).into(),
                    Op::Mod => a.rem(b).into(),
                    Op::Exp if b.negative => {
                        return Err(self.make_range_error("Exponent must be non-negative"))
                    }
                    Op::Exp => match a.pow(b) {
                        Some(power) => power.into(),
                        None => return Err(self.make_range_error("Maximum BigInt size exceeded")),
                    },
                    Op::BitAnd => a.bitwise(b, |a, b| a & b).into(),
                    Op::BitOr => a.bitwise(b, |a, b| a | b).into(),
                    Op::BitXor => a.bitwise(b, |a, b| a ^ b).into(),
                    Op::Shl | Op::Shr => match a.shift(b, matches!(op, Op::Shl)) {
                        Some(shifted) => shifted.into(),
                        None => return Err(self.make_range_error("Maximum BigInt size exceeded")),
                    },
                    _ => {
                        return Err(self.make_type_error("BigInts have no unsigned right shift, use >> instead"))
                    }
                }))
            }
            _ => Err(self.make_type_error("Cannot mix BigInt and other types, use explicit conversions")),
        }
    }

    /// IsLessThan (§7.2.13) as an ordering. None for unordered operands.
    fn compare(&mut self, a: JsValue, b: JsValue) -> Result<Option<core::cmp::Ordering>, JsValue> {
        if let (JsValue::Number(a), JsValue::Number(b)) = (&a, &b) {
            return Ok(a.partial_cmp(b));
        }
        let a = self.operand(a, "number")?;
        let b = self.operand(b, "number")?;
        if let (JsValue::String(left), JsValue::String(right)) = (&a, &b) {
            if !is_symbol_value(&a) && !is_symbol_value(&b) {
                return Ok(Some(if left.is_ascii() || right.is_ascii() {
                    left.as_str().cmp(right.as_str())
                } else {
                    crate::units::units(left).cmp(crate::units::units(right))
                }));
            }
        }
        let a = self.to_numeric(a)?;
        let b = self.to_numeric(b)?;
        Ok(match (&a, &b) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => Some(a.cmp_val(b)),
            _ => a.to_number().partial_cmp(&b.to_number()),
        })
    }

    /// IsLooselyEqual (§7.2.14). Only an object against a primitive runs code.
    fn loosely_equal(&mut self, a: JsValue, b: JsValue) -> Result<bool, JsValue> {
        let (left, right) = (is_object_like(&a), is_object_like(&b));
        if left == right || a.is_nullish() || b.is_nullish() {
            return Ok(a.abstract_eq(&b));
        }
        let a = self.operand(a, "default")?;
        let b = self.operand(b, "default")?;
        Ok(a.abstract_eq(&b))
    }

    fn handle_exception(&mut self, val: JsValue) -> bool {
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_TRACE_EXCEPTIONS").is_some() {
            let callers = self.frames.iter().rev().take(12).map(|frame| {
                alloc::format!("{}@{}", frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()), frame.ip)
            }).collect::<Vec<_>>().join(" <- ");
            eprintln!("[libjs] exception {} [{callers}]", self.describe_exception(&val));
            if std::env::var_os("LIBJS_TRACE_EXCEPTIONS").is_some_and(|mode| mode == "code") {
                for frame in self.frames.iter().rev().take(6) {
                    let text = frame.chunk.source.text().unwrap_or("");
                    eprintln!("    {}", text.chars().take(400).collect::<String>().replace('\n', " "));
                }
            }
        }
        // Log boolean/null/number exceptions — unusual and likely a bug indicator
        if matches!(&val, JsValue::Bool(_) | JsValue::Null) {
            let stack_info = self.frame_stack_summary(8);
            self.log_engine(&format!(
                "[libjs] UNUSUAL exception: {:?} [{}]",
                val, stack_info
            ));
        }
        // Only use try handlers that belong to the current run scope.
        // The saved depth is the caller's frame count. A handler at exactly
        // that depth must wait until the native bridge returns and propagates
        // the exception, or its catch value gets overwritten by the result.
        if let Some(handler) = self.try_handlers.last() {
            if handler.frame_depth > self.run_target_depth {
                #[cfg(feature = "host")]
                {
                    if std::env::var_os("LIBJS_DEBUG_CAUGHT").is_some() {
                        use std::sync::atomic::{AtomicUsize, Ordering};
                        static CAUGHT_DEBUG_COUNT: AtomicUsize = AtomicUsize::new(0);
                        if CAUGHT_DEBUG_COUNT.fetch_add(1, Ordering::Relaxed) < 32 {
                            let detail = self.describe_exception(&val);
                            let stack_info = self.frame_stack_summary(8);
                            self.log_engine(&format!(
                                "[libjs] DEBUG caught exception: {} [{}]",
                                detail, stack_info
                            ));
                        }
                    }
                }
                let handler = self.try_handlers.pop().unwrap();
                self.close_iterators_in_stack_range(handler.stack_depth);
                self.last_exception = None;
                self.stack.truncate(handler.stack_depth);
                while self.frames.len() > handler.frame_depth {
                    self.frames.pop();
                }
                if let Some(frame) = self.frames.last_mut() {
                    frame.ip = handler.catch_ip;
                }
                val.push_to(&mut self.stack);
                return true;
            }
        }

        if self.frames.last().is_some_and(|frame| frame.chunk.is_async && !frame.chunk.is_generator) {
            let frame_depth = self.frames.len();
            let stack_base = self
                .frames
                .last()
                .map(|frame| frame.stack_base)
                .unwrap_or(0);
            self.close_iterators_in_stack_range(stack_base);
            while let Some(handler) = self.try_handlers.last() {
                if handler.frame_depth >= frame_depth {
                    self.try_handlers.pop();
                } else {
                    break;
                }
            }
            self.frames.pop();
            self.last_exception = None;
            self.stack.truncate(stack_base);
            self.stack.push(native_promise::make_rejected_promise(self, val));
            return true;
        }

        let detail = self.describe_exception(&val);
        let stack_info = self.frame_stack_summary(8);
        if let Some(frame) = self.frames.last() {
            self.close_iterators_in_stack_range(frame.stack_base);
        }
        self.log_engine(&format!(
            "[libjs] WARN: unhandled exception: {} [{}]",
            detail, stack_info
        ));
        self.last_exception = Some(val);
        false
    }

    /// Leaves the running generator body so that it can go on later.
    fn suspend_generator(&mut self, value: JsValue, pause: native_generator::Pause) {
        let depth = self.frames.len();
        let frame = self.frames.pop().unwrap();
        let stack = self.stack.split_off(frame.stack_base);
        // A suspended generator can resume at a different stack depth. Its
        // handlers must not catch errors in the caller.
        let mut handlers = Vec::new();
        while self.try_handlers.last().is_some_and(|h| h.frame_depth >= depth) {
            let mut handler = self.try_handlers.pop().unwrap();
            handler.stack_depth -= frame.stack_base;
            handlers.push(handler);
        }
        self.pending_generator_yield = Some(native_generator::GeneratorResult::Suspended {
            value, pause, ip: frame.ip, locals: frame.locals, stack, handlers,
        });
    }

    /// Run a generator function's bytecode from a saved state until Yield or Return.
    /// Uses the main `run()` loop by pushing a frame and using `run_target_depth`.
    pub fn run_generator_step(
        &mut self,
        chunk: Rc<Chunk>,
        start_ip: usize,
        locals: Vec<LocalSlot>,
        upvalue_cells: Captures,
        this_val: JsValue,
        stack_snapshot: Vec<JsValue>,
        send_value: JsValue,
        handlers: Vec<TryHandler>,
    ) -> native_generator::GeneratorResult {
        // Push the send_value onto the snapshot stack (result of `yield` expression)
        let stack_base = self.stack.len();
        for v in &stack_snapshot {
            self.stack.push(v.clone());
        }
        if start_ip > 0 {
            // Not the first call — push the sent value as the yield expression result
            send_value.push_to(&mut self.stack);
        }

        let frame = CallFrame {
            chunk,
            ip: start_ip,
            stack_base,
            locals,
            upvalue_cells,
            with_scopes: Vec::new(),
            captured_with_scope_len: 0,
            this_val,
            global_this: false,
            is_constructor: false,
            bind_super_receiver: false,
            all_args: Vec::new(),
            self_ref: JsValue::Undefined,
            new_target: JsValue::Undefined,
            after: Default::default(),
        };
        let frame_depth = self.frames.len();
        self.frames.push(frame);

        let handler_base = self.try_handlers.len();
        for mut handler in handlers.into_iter().rev() {
            handler.frame_depth = frame_depth + 1;
            handler.stack_depth += stack_base;
            self.try_handlers.push(handler);
        }

        // Use the main run loop
        let saved_target = self.run_target_depth;
        self.run_target_depth = frame_depth;
        let result = self.run();
        self.run_target_depth = saved_target;

        self.try_handlers.truncate(handler_base);
        self.frames.truncate(frame_depth);
        if let Some(suspended) = self.pending_generator_yield.take() {
            return suspended;
        }

        if let Some(exc) = self.pending_exception.take() {
            self.stack.truncate(stack_base);
            return native_generator::GeneratorResult::Threw(exc);
        }

        if let Some(exc) = self.last_exception.take() {
            self.stack.truncate(stack_base);
            return native_generator::GeneratorResult::Threw(exc);
        }

        // Normal return or exception
        self.stack.truncate(stack_base);
        native_generator::GeneratorResult::Returned(result)
    }

    pub fn run_generator_prologue(
        &mut self,
        chunk: Rc<Chunk>,
        locals: Vec<LocalSlot>,
        upvalue_cells: Captures,
        this_val: JsValue,
        callee: JsValue,
        all_args: Vec<JsValue>,
    ) -> Result<(usize, Vec<LocalSlot>, Vec<JsValue>), JsValue> {
        let stack_base = self.stack.len();
        let frame = CallFrame {
            chunk,
            ip: 0,
            stack_base,
            locals,
            upvalue_cells,
            with_scopes: Vec::new(),
            captured_with_scope_len: 0,
            this_val,
            global_this: false,
            is_constructor: false,
            bind_super_receiver: false,
            all_args,
            self_ref: callee,
            new_target: JsValue::Undefined,
            after: Default::default(),
        };
        let frame_depth = self.frames.len();
        self.frames.push(frame);

        let saved_target = self.run_target_depth;
        self.run_target_depth = frame_depth;
        let _ = self.run();
        self.run_target_depth = saved_target;

        if let Some((start_ip, start_locals, start_stack)) = self.pending_generator_start.take() {
            self.stack.truncate(stack_base);
            return Ok((start_ip, start_locals, start_stack));
        }
        if let Some(exc) = self.pending_exception.take() {
            self.stack.truncate(stack_base);
            return Err(exc);
        }
        if let Some(exc) = self.last_exception.take() {
            self.stack.truncate(stack_base);
            return Err(exc);
        }

        self.stack.truncate(stack_base);
        Ok((0, Vec::new(), Vec::new()))
    }
}

// ── Free functions ──

/// Returns true if the value is a JavaScript Symbol (stored as a special prefixed string).
pub(crate) fn is_symbol_value(val: &JsValue) -> bool {
    matches!(val, JsValue::String(s) if s.starts_with("__symbol__") || s.starts_with("__symbol_global__"))
}

/// Inline-cache support: walk an object's prototype chain looking for `key`,
/// returning both the resolved value and the holder object on which the
/// non-accessor data property was found.
///
/// Returns `(value, Some(holder))` on a plain data-property hit anywhere on
/// the prototype chain, including the receiver itself.  Returns
/// `(Undefined, None)` if the key is not present, or if it resolves to an
/// accessor (the IC machinery never caches accessors — getters must be
/// invoked through the slow path so they get a `&mut Vm`).
pub fn lookup_property_with_holder(
    obj: &Rc<RefCell<JsObject>>,
    key: &str,
) -> (JsValue, Option<Rc<RefCell<JsObject>>>) {
    let mut cur: Rc<RefCell<JsObject>> = Rc::clone(obj);
    loop {
        let cur_b = cur.borrow();
        if let Some(prop) = cur_b.properties.get(key) {
            if prop.is_accessor() {
                return (JsValue::Undefined, None);
            }
            let v = prop.value.clone();
            drop(cur_b);
            return (v, Some(cur));
        }
        let next = cur_b.prototype.clone();
        drop(cur_b);
        match next {
            Some(p) => cur = p,
            None => return (JsValue::Undefined, None),
        }
    }
}

/// Inline-cache fast-path lookup for global names.
///
/// Given a previously populated [`crate::bytecode::PropCache`] entry, attempts
/// to satisfy the property read without walking the prototype chain or
/// invoking VM-level slow-path machinery.
///
/// Safety / correctness rules:
///
/// 1. The cache only stores plain `JsValue::Object` receivers — proxies and
///    primitives are never cached and never hit this path.
///
/// 2. The receiver's `shape_id` must match before following a cached prototype.
///    Any structural mutation that goes through `JsObject::set` /
///    `JsObject::delete` (the normal write paths) bumps the receiver's
///    `shape_id` and forces a miss.
///
/// 3. Even on a shape match, the receiver's *own* `properties` are checked
///    before consulting the cached holder.  This catches the (rare) case
///    where some internal helper added an own property to the receiver via
///    a direct `properties.insert` call that bypassed `set`, ensuring an
///    own data property always shadows the cached prototype-chain value.
///
/// 4. The cached holder's `shape_id` is also checked, so a structural
///    mutation of the holder (e.g. someone deleted the cached key from it)
///    invalidates the cache.
///
/// 5. Accessor properties are never served from the cache — falling back to
///    the slow path lets the VM invoke the getter with a proper `&mut Vm`.
///
/// 6. Only a direct prototype can be used as a cached inherited holder.
///    In a longer chain an intermediate prototype could have added a
///    shadowing property or getter. Take the normal lookup path then.
#[inline]
pub fn ic_get_prop_named(
    cache: &crate::bytecode::PropCache,
    recv: &Rc<RefCell<JsObject>>,
    name: &str,
) -> Option<JsValue> {
    named_data_property(cache, recv, name)
}

#[inline]
fn named_data_property(
    cache: &crate::bytecode::PropCache,
    recv: &Rc<RefCell<JsObject>>,
    name: &str,
) -> Option<JsValue> {
    let recv_b = recv.borrow();
    // Own data properties don't depend on a cached shape. Reading the
    // current descriptor first also handles streams of distinct objects
    // without cloning the key and searching the receiver twice on each miss.
    if let Some(prop) = recv_b.properties.get(name) {
        if prop.is_accessor() {
            return None;
        }
        return Some(prop.value.clone());
    }
    // Receiver does not own the key — fall through to the cached holder.
    if !recv_b.has_shape(cache.recv_shape) {
        return None;
    }
    let holder = recv_b.prototype.as_ref()?;
    if cache.holder.as_ref()?.as_ptr() != Rc::as_ptr(holder) {
        return None;
    }
    let holder_b = holder.borrow();
    if !holder_b.has_shape(cache.holder_shape) {
        return None;
    }
    let prop = holder_b.properties.get(name)?;
    if prop.is_accessor() {
        return None;
    }
    Some(prop.value.clone())
}

/// Walk prototype chain (free function to avoid borrow conflicts on Vm).
pub fn get_proto_prop_rc(proto: &Rc<RefCell<JsObject>>, key: &str) -> JsValue {
    let p = proto.borrow();
    if let Some(prop) = p.properties.get(key) {
        if prop.is_accessor() {
            return prop.getter().cloned().unwrap_or(JsValue::Undefined);
        }
        return prop.value.clone();
    }
    if let Some(ref parent) = p.prototype {
        let parent_clone = parent.clone();
        drop(p);
        return get_proto_prop_rc(&parent_clone, key);
    }
    JsValue::Undefined
}

pub fn try_parse_index(s: &str) -> Option<usize> {
    if s.is_empty() {
        return None;
    }
    let mut n: usize = 0;
    for b in s.bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((b - b'0') as usize)?;
    }
    Some(n)
}

/// Helper to create a native JsValue::Function.
pub fn native_fn(name: &str, f: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    JsValue::Function(Rc::new(RefCell::new(JsFunction {
        name: Some(String::from(name).into()),
        kind: FnKind::Native(f),
        object_proto: None,
        this_binding: None,
        upvalues: Captures::default(),
        prototype: None,
        own_props: Default::default(),
        arity: None,
        extras: Default::default(),
    })))
}

/// One getter or setter implementation that serves several properties. The
/// function knows its own property, also when a script calls it directly
/// after reading the descriptor.
pub fn accessor_fn(property: &str, setter: bool, f: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let function = native_fn(&alloc::format!("{} {property}", if setter { "set" } else { "get" }), f);
    if let JsValue::Function(function) = &function {
        let mut function = function.borrow_mut();
        function.params.push(String::from(property));
        function.arity = Some(u32::from(setter));
    }
    function
}

/// Create a native function that may be used as a constructor via `new`.
pub fn native_ctor_fn(name: &str, f: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let func = native_fn(name, f);
    if let JsValue::Function(f) = &func {
        let proto = Rc::new(RefCell::new(JsObject::new()));
        let mut func = f.borrow_mut();
        func.prototype = Some(proto.clone());
        func.own_props
            .insert(String::from("prototype"), JsValue::Object(proto));
        func.own_props
            .insert(String::from("__constructable__"), JsValue::Bool(true));
    }
    func
}

/// Create a native function with an explicit `.length` (arity) property.
fn is_object_like(value: &JsValue) -> bool {
    matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))
}

/// Arithmetic on two Numbers. Shifts wrap to 32 bits, unlike Rust's casts.
#[inline]
fn number_op(op: &Op, a: f64, b: f64) -> JsValue {
    let bits = |value: f64| native_math::to_uint32(value);
    JsValue::Number(match op {
        Op::Sub => a - b,
        Op::Mul => a * b,
        Op::Div => a / b,
        Op::Mod => a % b,
        Op::Exp => native_math::pow_f64(a, b),
        Op::BitAnd => (bits(a) & bits(b)) as i32 as f64,
        Op::BitOr => (bits(a) | bits(b)) as i32 as f64,
        Op::BitXor => (bits(a) ^ bits(b)) as i32 as f64,
        Op::Shl => (bits(a) << (bits(b) & 31)) as i32 as f64,
        Op::Shr => ((bits(a) as i32) >> (bits(b) & 31)) as f64,
        _ => (bits(a) >> (bits(b) & 31)) as f64,
    })
}

pub fn native_fn_with_length(
    name: &str,
    f: fn(&mut Vm, &[JsValue]) -> JsValue,
    length: usize,
) -> JsValue {
    JsValue::Function(Rc::new(RefCell::new(JsFunction {
        name: Some(String::from(name).into()),
        kind: FnKind::Native(f),
        object_proto: None,
        this_binding: None,
        upvalues: Captures::default(),
        prototype: None,
        own_props: Default::default(),
        arity: Some(length as u32),
        extras: Default::default(),
    })))
}

pub fn native_ctor_fn_with_length(
    name: &str,
    f: fn(&mut Vm, &[JsValue]) -> JsValue,
    length: usize,
) -> JsValue {
    let func = native_fn_with_length(name, f, length);
    if let JsValue::Function(f) = &func {
        let proto = Rc::new(RefCell::new(JsObject::new()));
        let mut func = f.borrow_mut();
        func.prototype = Some(proto.clone());
        func.own_props
            .insert(String::from("prototype"), JsValue::Object(proto));
        func.own_props
            .insert(String::from("__constructable__"), JsValue::Bool(true));
    }
    func
}
