//! The types of a crate: its declarations are collected first, then every
//! function body is checked. Here are the types themselves and the check of
//! expressions, the other tasks have files of their own.
use crate::ast::{BinOp, Literal, Mutability};
use crate::diagnostics::{Diagnostic, Level, Span};
use crate::hir::*;
use crate::intern::{Interner, Symbol};
use crate::prelude::*;
use crate::resolve::ResolveResult;
use anyos_std::collections::{HashMap, HashSet};
use core::cell::RefCell;

mod slice_methods;
mod assoc_calls;
mod collect;
mod const_eval;
mod generics;
mod known_types;
mod operators;
mod paths;
mod patterns;
mod unify;

/// Internal type representation
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TyKind {
    Bool,
    Char,
    Int(IntTy),
    Uint(UintTy),
    Float(FloatTy),
    Str,
    Never,
    Unit,
    Tuple(Vec<TyKind>),
    Array(Box<TyKind>, usize),
    Slice(Box<TyKind>),
    Ref(Box<TyKind>, Mutability),
    RawPtr(Box<TyKind>, Mutability),
    FnDef(DefId, Vec<TyKind>),
    FnPtr(Vec<TyKind>, Box<TyKind>),
    Adt(DefId, Vec<TyKind>),
    DynTrait(DefId),
    Projection(Box<TyKind>, Option<DefId>, Symbol),
    Param(u32),
    Infer(InferVar),
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InferVar(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum InferKind {
    General,
    Integer,
    Float,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    I128,
    Isize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UintTy {
    U8,
    U16,
    U32,
    U64,
    U128,
    Usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

/// The type of a called function whose definition is not known. It only has a name.
pub(crate) const UNKNOWN_FN: DefId = DefId(0x7F00_0000);
pub(crate) const MAYBE_UNINIT_DEF_ID: DefId = DefId(0x7F00_0007);
const SYNTH_PARSED_ARGS_DEF_ID: DefId = DefId(0x7F00_0001);
const SYNTH_CMP_ORDERING_DEF_ID: DefId = DefId(0x7F00_0002);
const SYNTH_ATOMIC_ORDERING_DEF_ID: DefId = DefId(0x7F00_0003);
const SYNTH_PROC_MACRO_TOKEN_TREE_DEF_ID: DefId = DefId(0x7F00_0004);
const SYNTH_PROC_MACRO_SPACING_DEF_ID: DefId = DefId(0x7F00_0005);
const SYNTH_PROC_MACRO_DELIMITER_DEF_ID: DefId = DefId(0x7F00_0006);

pub struct TypeckResult {
    pub expr_types: HashMap<HirId, TyKind>,
    pub local_types: HashMap<DefId, TyKind>,
    pub struct_defs: HashMap<DefId, Vec<(Symbol, TyKind)>>,
    pub fn_sigs: HashMap<DefId, (Vec<TyKind>, TyKind)>,
    pub errors: Vec<Diagnostic>,
    /// For each call to a generic function: call-site HirId -> (callee DefId, concrete type args)
    pub generic_call_substs: HashMap<HirId, (DefId, Vec<TyKind>)>,
    /// DefIds of functions that have generic type params
    /// `T::NAME` with a type parameter: the parameter and the constant.
    pub param_consts: HashMap<HirId, (TyKind, Symbol)>,
    /// The values of all constants in impl blocks.
    pub assoc_const_values: HashMap<(TyKind, Symbol), (ConstVal, TyKind)>,
    /// `T::name()` with a type parameter, by the callee's id.
    pub param_fns: HashMap<HirId, (TyKind, Symbol)>,
    pub generic_fn_defs: HashMap<DefId, usize>, // DefId -> number of type params
    /// Enum variant field types: enum DefId -> vec of (variant_name, field_types)
    pub enum_variants: HashMap<DefId, Vec<(Symbol, Vec<TyKind>)>>,
    /// Evaluated const values: DefId -> (value, type)
    pub const_values: HashMap<DefId, (ConstVal, TyKind)>,
    /// Expressions that name a constant of a type, such as `Buffer::LEN`
    pub path_consts: HashMap<HirId, (ConstVal, TyKind)>,
    /// Static definitions: DefId -> (name, type, initial_value, is_mut)
    pub static_defs: HashMap<DefId, (Symbol, TyKind, ConstVal, bool)>,
    /// Closure expression HirId -> synthetic DefId
    pub closure_defs: HashMap<HirId, DefId>,
    /// Trait method ordering: trait DefId -> ordered list of (method_name, method_def_id)
    pub trait_methods: HashMap<DefId, Vec<(Symbol, DefId)>>,
    /// Trait impls: (concrete_type_name, trait_def_id) -> list of method DefIds in vtable order
    pub trait_impls: HashMap<(Symbol, DefId), Vec<(Symbol, DefId)>>,
    /// Trait DefId -> trait name Symbol
    pub trait_names: HashMap<DefId, Symbol>,
    /// Impl self type for each inherent or trait impl method.
    pub impl_self_ty_by_method: HashMap<DefId, TyKind>,
    /// Reverse map: DefId -> type name Symbol (for looking up impl_methods by DefId)
    pub type_def_to_name: HashMap<DefId, Symbol>,
    /// Associated types: (trait DefId, assoc_type_name) -> concrete TyKind
    /// Populated from impl blocks: `impl Trait for Foo { type Item = Bar; }`
    pub assoc_types: HashMap<(DefId, Symbol), TyKind>,
    /// Trait bounds on generic params: maps generic param DefId -> list of trait DefIds
    pub generic_param_bounds: HashMap<u32, Vec<DefId>>,
    /// Default trait method bodies: method DefId -> true if body exists in trait def
    pub trait_default_methods: HashMap<DefId, bool>,
    /// ADTs known to be Copy through derives or impls.
    pub copy_types: HashSet<DefId>,
    /// The names of the fields in `Variant { a, b }`, by enum and number of the variant
    pub variant_field_names: HashMap<(DefId, usize), Vec<Symbol>>,
    /// The fields of all types, for their places in memory
    pub layouts: crate::codegen::layout::Layouts,
}

#[derive(Debug, Clone)]
struct IndexImpl {
    self_def_id: DefId,
    index_ty: TyKind,
    output_ty: TyKind,
}

#[derive(Debug, Clone)]
struct DerefImpl {
    self_ty: TyKind,
    target_ty: TyKind,
}

#[derive(Debug, Clone)]
struct AssocTypeImpl {
    trait_def_id: DefId,
    trait_name: Symbol,
    self_ty: TyKind,
    assoc_name: Symbol,
    assoc_ty: TyKind,
}

#[derive(Debug, Clone)]
struct OperatorImpl {
    op: BinOp,
    self_ty: TyKind,
    rhs_ty: TyKind,
    output_ty: TyKind,
}

#[derive(Debug, Clone)]
struct FromImpl {
    from_ty: TyKind,
    into_ty: TyKind,
}

#[derive(Debug, Clone)]
struct PartialEqImpl {
    lhs_ty: TyKind,
    rhs_ty: TyKind,
}

/// Compile-time evaluated constant value
#[derive(Debug, Clone)]
pub enum ConstVal {
    Int(i128),
    Bool(bool),
    Char(char),
}

pub struct TypeChecker<'a> {
    interner: &'a Interner,
    resolve: &'a ResolveResult,

    expr_types: HashMap<HirId, TyKind>,
    local_types: HashMap<DefId, TyKind>,
    fn_sigs: HashMap<DefId, (Vec<TyKind>, TyKind)>,
    struct_defs: HashMap<DefId, Vec<(Symbol, TyKind)>>,
    /// Inherent impl methods keyed by the concrete self type DefId.
    impl_methods_by_type: HashMap<DefId, Vec<(Symbol, DefId)>>,
    /// Impl self type for each method body, including trait impl methods.
    impl_self_ty_by_method: HashMap<DefId, TyKind>,
    /// Map type name Symbol -> DefId for structs and enums
    type_name_to_def: HashMap<Symbol, DefId>,
    /// Fully qualified type paths such as `fallback::TokenStream`.
    qualified_type_names: HashMap<String, DefId>,
    /// Simple module aliases introduced by `use crate::module as alias`, scoped per module.
    module_aliases: HashMap<(String, String), String>,
    /// Type imports introduced by `use` in a specific module.
    scoped_type_aliases: HashMap<(String, Symbol), String>,
    /// Module path used while collecting/checking items.
    current_module_path: Vec<Symbol>,
    /// Generic type aliases lowered to TyKind with Param slots.
    type_aliases: HashMap<Symbol, TyKind>,
    /// Module-qualified type aliases, e.g. `fallback::TokenTreeIter`.
    qualified_type_aliases: HashMap<String, TyKind>,
    /// Type aliases keyed by their resolver DefId.
    type_alias_def_tys: HashMap<DefId, TyKind>,
    /// Enum variant field types: enum DefId -> vec of (variant_name, field_types)
    enum_variant_fields: HashMap<DefId, Vec<(Symbol, Vec<TyKind>)>>,
    enum_variant_named_fields: HashMap<(DefId, Symbol), Vec<(Symbol, TyKind)>>,
    /// Map resolver variant DefId -> owning enum DefId
    resolver_variant_to_enum: HashMap<DefId, DefId>,
    /// Current function's generic param symbols -> param index
    current_generic_params: HashMap<Symbol, u32>,
    /// Current function's const generic param symbols -> param index
    current_const_generic_params: HashMap<Symbol, u32>,
    /// Per call-site: (callee DefId, concrete type args)
    generic_call_substs: HashMap<HirId, (DefId, Vec<TyKind>)>,
    /// Generic function defs: DefId -> number of type params
    param_consts: HashMap<HirId, (TyKind, Symbol)>,
    param_fns: HashMap<HirId, (TyKind, Symbol)>,
    generic_fn_defs: HashMap<DefId, usize>,
    /// Generic function param slots. Function params inside generic impls do
    /// not necessarily start at Param(0), so keep their real indices.
    generic_fn_param_indices: HashMap<DefId, Vec<u32>>,
    /// Generic function const param slots, used for array-length substitution.
    generic_fn_const_param_indices: HashMap<DefId, Vec<u32>>,
    /// Generic ADT defs: DefId -> number of type params
    adt_generic_counts: HashMap<DefId, usize>,

    /// Evaluated const values
    const_values: HashMap<DefId, (ConstVal, TyKind)>,
    /// Constants of types: `Buffer::LEN`, also those from traits.
    assoc_const_values: HashMap<(TyKind, Symbol), (ConstVal, TyKind)>,
    path_consts: HashMap<HirId, (ConstVal, TyKind)>,
    /// Functions whose result differs from their only argument.
    computing_fns: HashSet<DefId>,
    /// Where the length of an array could not be worked out.
    unknown_lengths: RefCell<Vec<Span>>,
    const_name_to_def: HashMap<Symbol, DefId>,
    qualified_const_names: HashMap<String, DefId>,
    /// Static definitions
    static_defs: HashMap<DefId, (Symbol, TyKind, ConstVal, bool)>,

    /// Trait method ordering: trait DefId -> ordered list of (method_name, method_def_id)
    trait_methods: HashMap<DefId, Vec<(Symbol, DefId)>>,
    /// Trait impls: (concrete_type_name, trait_def_id) -> list of impl method DefIds in vtable order
    trait_impls: HashMap<(Symbol, DefId), Vec<(Symbol, DefId)>>,
    /// Trait DefId -> trait name Symbol
    trait_names: HashMap<DefId, Symbol>,
    /// Associated types: (trait DefId, assoc_type_name) -> concrete TyKind
    assoc_types: HashMap<(DefId, Symbol), TyKind>,
    /// Associated type declarations: trait DefId -> associated type names
    trait_assoc_types: HashMap<DefId, Vec<Symbol>>,
    /// Associated const declarations: trait DefId -> (const name, const type)
    trait_assoc_consts: HashMap<DefId, Vec<(Symbol, TyKind)>>,
    /// Trait bounds on current function's generic params: param_index -> list of trait DefIds
    current_generic_bounds: HashMap<u32, Vec<DefId>>,
    /// Associated type equalities from bounds such as `I: IntoIterator<Item = T>`.
    current_generic_assoc_bindings: HashMap<(u32, DefId, Symbol), TyKind>,
    /// Default trait method bodies: method DefId -> true if body exists in trait def
    trait_default_methods: HashMap<DefId, bool>,
    /// `impl core::ops::Index<I> for T { type Output = O; }` summaries.
    index_impls: Vec<IndexImpl>,
    /// `impl core::ops::Deref for T { type Target = U; }` summaries.
    deref_impls: Vec<DerefImpl>,
    /// `impl Trait for T { type Assoc = U; }` summaries keyed by the impl self type.
    assoc_type_impls: Vec<AssocTypeImpl>,
    /// `impl core::ops::{Add, Mul, ...}<Rhs> for T { type Output = O; }` summaries.
    operator_impls: Vec<OperatorImpl>,
    /// `impl From<Source> for Target` summaries used for `Into<T>` coercions.
    from_impls: Vec<FromImpl>,
    /// `impl PartialEq<Rhs> for Lhs` summaries used by comparison operators.
    partial_eq_impls: Vec<PartialEqImpl>,
    /// ADTs known to be Copy through derives or impls.
    copy_types: HashSet<DefId>,

    next_infer: u32,
    infer_kinds: HashMap<InferVar, InferKind>,
    substitutions: HashMap<InferVar, TyKind>,

    current_fn_ret: Option<TyKind>,
    current_fn_name: Option<Symbol>,
    current_self_ty: Option<TyKind>,
    current_impl_assoc_types: HashMap<Symbol, TyKind>,
    loop_break_tys: Vec<Vec<TyKind>>,
    block_depth: usize,
    discard_loop_tail_block_depths: Vec<usize>,
    match_depth: usize,
    discard_match_arm_value_depths: Vec<usize>,
    current_unify_context: Option<String>,
    errors: Vec<Diagnostic>,

    /// Synthetic DefIds for closure expressions: HirId -> DefId
    closure_defs: HashMap<HirId, DefId>,
    next_closure_def_id: u32,
}

impl<'a> TypeChecker<'a> {
    pub fn new(interner: &'a Interner, resolve: &'a ResolveResult) -> Self {
        Self {
            interner,
            resolve,
            expr_types: HashMap::new(),
            local_types: HashMap::new(),
            fn_sigs: HashMap::new(),
            struct_defs: HashMap::new(),
            impl_methods_by_type: HashMap::new(),
            impl_self_ty_by_method: HashMap::new(),
            type_name_to_def: HashMap::new(),
            qualified_type_names: HashMap::new(),
            module_aliases: HashMap::new(),
            scoped_type_aliases: HashMap::new(),
            current_module_path: Vec::new(),
            type_aliases: HashMap::new(),
            qualified_type_aliases: HashMap::new(),
            type_alias_def_tys: HashMap::new(),
            enum_variant_fields: HashMap::new(),
            enum_variant_named_fields: HashMap::new(),
            resolver_variant_to_enum: resolve.variant_to_enum.clone(),
            current_generic_params: HashMap::new(),
            current_const_generic_params: HashMap::new(),
            generic_call_substs: HashMap::new(),
            param_consts: HashMap::new(),
            param_fns: HashMap::new(),
            generic_fn_defs: HashMap::new(),
            generic_fn_param_indices: HashMap::new(),
            generic_fn_const_param_indices: HashMap::new(),
            adt_generic_counts: HashMap::new(),
            const_values: HashMap::new(),
            assoc_const_values: HashMap::new(),
            path_consts: HashMap::new(),
            computing_fns: HashSet::new(),
            unknown_lengths: RefCell::new(Vec::new()),
            const_name_to_def: HashMap::new(),
            qualified_const_names: HashMap::new(),
            static_defs: HashMap::new(),
            trait_methods: HashMap::new(),
            trait_impls: HashMap::new(),
            trait_names: HashMap::new(),
            assoc_types: HashMap::new(),
            trait_assoc_types: HashMap::new(),
            trait_assoc_consts: HashMap::new(),
            current_generic_bounds: HashMap::new(),
            current_generic_assoc_bindings: HashMap::new(),
            trait_default_methods: HashMap::new(),
            index_impls: Vec::new(),
            deref_impls: Vec::new(),
            assoc_type_impls: Vec::new(),
            operator_impls: Vec::new(),
            from_impls: Vec::new(),
            partial_eq_impls: Vec::new(),
            copy_types: HashSet::new(),
            next_infer: 0,
            infer_kinds: HashMap::new(),
            substitutions: HashMap::new(),
            current_fn_ret: None,
            current_fn_name: None,
            current_self_ty: None,
            current_impl_assoc_types: HashMap::new(),
            loop_break_tys: Vec::new(),
            block_depth: 0,
            discard_loop_tail_block_depths: Vec::new(),
            match_depth: 0,
            discard_match_arm_value_depths: Vec::new(),
            current_unify_context: None,
            errors: Vec::new(),
            closure_defs: HashMap::new(),
            next_closure_def_id: 0x8000_0000,
        }
    }

    fn fresh_infer(&mut self, kind: InferKind) -> TyKind {
        let var = InferVar(self.next_infer);
        self.next_infer += 1;
        self.infer_kinds.insert(var, kind);
        TyKind::Infer(var)
    }

    fn error(&mut self, span: Span, msg: &str) {
        let msg = if let Some(context) = &self.current_unify_context {
            format!("{} while {}", msg, context)
        } else {
            msg.to_string()
        };
        let msg = if let Some(fn_name) = self.current_fn_name {
            let mut path = self
                .current_module_path
                .iter()
                .map(|sym| self.interner.resolve(*sym).to_string())
                .collect::<Vec<_>>();
            path.push(self.interner.resolve(fn_name).to_string());
            format!("in {}: {}", path.join("::"), msg)
        } else {
            msg
        };
        self.errors.push(Diagnostic::new(Level::Error, &msg, span));
    }

    fn is_deferred_ty(ty: &TyKind) -> bool {
        matches!(
            ty,
            TyKind::Param(_)
                | TyKind::Projection(_, _, _)
                | TyKind::Infer(_)
                | TyKind::Error
                | TyKind::DynTrait(_)
        )
    }

    fn contains_deferred_ty(ty: &TyKind) -> bool {
        if Self::is_deferred_ty(ty) {
            return true;
        }
        match ty {
            TyKind::Tuple(tys) => tys.iter().any(Self::contains_deferred_ty),
            TyKind::Array(inner, _)
            | TyKind::Slice(inner)
            | TyKind::Ref(inner, _)
            | TyKind::RawPtr(inner, _) => Self::contains_deferred_ty(inner),
            TyKind::FnDef(_, substs) | TyKind::Adt(_, substs) => {
                substs.iter().any(Self::contains_deferred_ty)
            }
            TyKind::FnPtr(params, ret) => {
                params.iter().any(Self::contains_deferred_ty) || Self::contains_deferred_ty(ret)
            }
            _ => false,
        }
    }

    fn contains_synthetic_def(ty: &TyKind) -> bool {
        match ty {
            TyKind::FnDef(UNKNOWN_FN, _) => false,
            TyKind::FnDef(def_id, _) | TyKind::Adt(def_id, _) => def_id.0 >= 10000,
            TyKind::Tuple(tys) => tys.iter().any(Self::contains_synthetic_def),
            TyKind::Array(inner, _)
            | TyKind::Slice(inner)
            | TyKind::Ref(inner, _)
            | TyKind::RawPtr(inner, _)
            | TyKind::Projection(inner, _, _) => Self::contains_synthetic_def(inner),
            TyKind::FnPtr(params, ret) => {
                params.iter().any(Self::contains_synthetic_def) || Self::contains_synthetic_def(ret)
            }
            _ => false,
        }
    }

    fn path_to_string(&self, path: &HirPath) -> String {
        path.segments
            .iter()
            .map(|seg| self.interner.resolve(seg.ident))
            .collect::<Vec<_>>()
            .join("::")
    }

    fn resolve_trait_bound_def(&self, path: &HirPath) -> Option<DefId> {
        if path.segments.is_empty() {
            return None;
        }

        let full_path = self.path_to_string(path);
        if let Some(def_id) = self.resolve_qualified_type_path(&full_path) {
            return Some(def_id);
        }

        let first = path.segments.first()?.ident;
        if let Some(def_id) = self.resolve_scoped_type_name(first) {
            return Some(def_id);
        }
        if let Some(&def_id) = self.type_name_to_def.get(&first) {
            return Some(def_id);
        }

        let last = path.segments.last()?.ident;
        if let Some(def_id) = self.resolve_scoped_type_name(last) {
            return Some(def_id);
        }
        self.type_name_to_def.get(&last).copied()
    }

    fn const_range_len(&self, expr: &HirExpr) -> Option<usize> {
        let HirExprKind::Range(start, end, inclusive) = &expr.kind else {
            return None;
        };
        let start = start
            .as_ref()
            .map_or(Some(0), |e| self.eval_len(e))?;
        let end = end.as_ref().and_then(|e| self.eval_len(e))?;
        Some(if *inclusive {
            end.saturating_sub(start).saturating_add(1)
        } else {
            end.saturating_sub(start)
        })
    }

    fn describe_callee(&self, expr: &HirExpr) -> String {
        match &expr.kind {
            HirExprKind::Path(path) => path
                .segments
                .iter()
                .map(|seg| self.interner.resolve(seg.ident).to_string())
                .collect::<Vec<_>>()
                .join("::"),
            HirExprKind::Field(base, field) => {
                format!(
                    "{}.{}",
                    self.describe_callee(base),
                    self.interner.resolve(*field)
                )
            }
            HirExprKind::Paren(inner) => self.describe_callee(inner),
            _ => String::from("<call>"),
        }
    }

    pub fn check_crate(&mut self, krate: &HirCrate) -> TypeckResult {
        // Register intrinsic types (AtomicBool, etc.) so they can be used as type annotations.
        // We find symbols by scanning resolutions that point to intrinsic type DefIds.
        {
            let intrinsic_type_defs: Vec<(DefId, String)> = self
                .resolve
                .intrinsic_fns
                .iter()
                .filter(|(_, path)| {
                    let name = path.rsplit("::").next().unwrap_or(path);
                    name.starts_with("Atomic")
                        || name == "Ordering"
                        || name.starts_with("NonZero")
                        || name == "UnsafeCell"
                        || name == "Vec"
                        || name == "VecDeque"
                        || name == "Box"
                        || name == "String"
                        || name == "Option"
                        || name == "Result"
                        || name == "Range"
                })
                .map(|(&d, p)| (d, p.clone()))
                .collect();
            // For each HirId->DefId resolution where DefId is an intrinsic type,
            // we need to find the symbol. We can get it from the path string.
            for (def_id, path) in &intrinsic_type_defs {
                let type_name = path.rsplit("::").next().unwrap_or(path);
                // Find a symbol with this name by scanning all interned symbols
                // that appear in resolutions mapping to this DefId
                // Actually, just search all existing symbols in type_name_to_def keys
                // or we can find the symbol from the interner by trying to look it up
                let sym = self.interner.lookup(type_name);
                if let Some(sym) = sym {
                    self.type_name_to_def.entry(sym).or_insert(*def_id);
                }
            }
        }

        self.bootstrap_stdlib_shims();
        self.collect_qualified_type_names(&krate.items, &mut Vec::new());
        for _ in 0..8 {
            self.collect_scoped_type_aliases_recursive(&krate.items, &mut Vec::new());
        }
        self.collect_qualified_const_names(&krate.items, &mut Vec::new());
        self.collect_all_const_values(&krate.items);

        // Pass 1: collect signatures
        for item in &krate.items {
            self.collect_item(item);
        }

        // Pass 2: check bodies
        for item in &krate.items {
            self.check_item(item);
        }
        self.report_unknown_lengths();

        // Resolve all infer vars
        let mut expr_types = core::mem::take(&mut self.expr_types);
        for ty in expr_types.values_mut() {
            *ty = self.resolve_ty_full(ty.clone());
        }

        let mut local_types = core::mem::take(&mut self.local_types);
        for ty in local_types.values_mut() {
            *ty = self.resolve_ty_full(ty.clone());
        }

        // Also resolve types in generic_call_substs
        let mut generic_call_substs = core::mem::take(&mut self.generic_call_substs);
        for (_, (_, substs)) in generic_call_substs.iter_mut() {
            for ty in substs.iter_mut() {
                *ty = self.resolve_ty_full(ty.clone());
            }
        }

        TypeckResult {
            layouts: self.layouts(),
            variant_field_names: self.variant_field_names(),
            expr_types,
            local_types,
            struct_defs: core::mem::take(&mut self.struct_defs),
            fn_sigs: self.fn_sigs.clone(),
            errors: core::mem::take(&mut self.errors),
            generic_call_substs,
            param_consts: core::mem::take(&mut self.param_consts),
            assoc_const_values: core::mem::take(&mut self.assoc_const_values),
            param_fns: core::mem::take(&mut self.param_fns),
            generic_fn_defs: core::mem::take(&mut self.generic_fn_defs),
            enum_variants: core::mem::take(&mut self.enum_variant_fields),
            const_values: core::mem::take(&mut self.const_values),
            path_consts: core::mem::take(&mut self.path_consts),
            static_defs: core::mem::take(&mut self.static_defs),
            closure_defs: core::mem::take(&mut self.closure_defs),
            trait_methods: core::mem::take(&mut self.trait_methods),
            trait_impls: core::mem::take(&mut self.trait_impls),
            trait_names: core::mem::take(&mut self.trait_names),
            impl_self_ty_by_method: core::mem::take(&mut self.impl_self_ty_by_method),
            assoc_types: core::mem::take(&mut self.assoc_types),
            generic_param_bounds: HashMap::new(),
            trait_default_methods: core::mem::take(&mut self.trait_default_methods),
            copy_types: core::mem::take(&mut self.copy_types),
            type_def_to_name: self
                .type_name_to_def
                .iter()
                .filter(|(name, _)| self.interner.resolve(**name) != "Self")
                .map(|(name, &def_id)| (def_id, *name))
                .collect(),
        }
    }

    // ── Pass 2: Check ──

    fn check_item(&mut self, item: &HirItem) {
        match &item.kind {
            HirItemKind::Fn(f) => self.check_fn(f),
            HirItemKind::Impl(ib) => {
                let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
                    self.push_generic_scope(&ib.generics.params);
                let saved_self_ty = self.current_self_ty.clone();
                let saved_assoc_types = self.current_impl_assoc_types.clone();
                self.current_self_ty = Some(self.hir_ty_to_ty(&ib.self_ty));
                self.current_impl_assoc_types.clear();
                for sub in &ib.items {
                    if let HirItemKind::TypeAlias(ta) = &sub.kind {
                        if let Some(ty) = &ta.ty {
                            self.current_impl_assoc_types
                                .insert(ta.name, self.hir_ty_to_ty(ty));
                        }
                    }
                }
                for sub in &ib.items {
                    self.check_item(sub);
                }
                self.current_self_ty = saved_self_ty;
                self.current_impl_assoc_types = saved_assoc_types;
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            HirItemKind::Mod(m) => {
                if let Some(sub_items) = &m.items {
                    self.current_module_path.push(m.name);
                    for sub in sub_items {
                        self.check_item(sub);
                    }
                    self.current_module_path.pop();
                }
            }
            _ => {}
        }
    }

    fn check_fn(&mut self, f: &HirFnDef) {
        // Set up generic params and bounds for this function's body
        let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
            self.push_generic_scope(&f.generics.params);

        let sig = self.fn_sigs.get(&f.def_id).cloned();
        let (param_tys, ret_ty) = sig.unwrap_or_else(|| (vec![], TyKind::Unit));

        for (param, ty) in f.params.iter().zip(param_tys.iter()) {
            self.bind_pattern(&param.pat, ty.clone());
        }

        let old_ret = self.current_fn_ret.replace(ret_ty.clone());
        let old_fn_name = self.current_fn_name.replace(f.name);

        if let Some(body) = &f.body {
            let body_ty = self.check_block_with_expected(body, Some(&ret_ty));
            if body_ty != TyKind::Never {
                self.unify_with_context(
                    &ret_ty,
                    &body_ty,
                    body.span,
                    "checking function return type",
                );
            }
        }

        self.current_fn_ret = old_ret;
        self.current_fn_name = old_fn_name;
        self.pop_generic_scope(
            old_generics,
            old_const_generics,
            old_bounds,
            old_assoc_bindings,
        );
    }

    fn check_block(&mut self, block: &HirBlock) -> TyKind {
        self.check_block_with_expected(block, None)
    }

    fn check_block_with_expected(
        &mut self,
        block: &HirBlock,
        expected_tail: Option<&TyKind>,
    ) -> TyKind {
        self.block_depth += 1;
        let current_block_depth = self.block_depth;
        let mut last_ty = TyKind::Unit;
        for (i, stmt) in block.stmts.iter().enumerate() {
            let is_last = i == block.stmts.len() - 1;
            match stmt {
                HirStmt::Let(_, pat, ty_ann, init, span) => {
                    let ty = if let Some(init) = init {
                        if let Some(ann) = ty_ann {
                            let ann_ty = self.hir_ty_to_ty(ann);
                            let init_ty = self.check_expr_with_expected(init, &ann_ty);
                            self.unify_with_context(
                                &ann_ty,
                                &init_ty,
                                *span,
                                "checking let initializer type",
                            );
                            ann_ty
                        } else {
                            let init_ty = self.check_expr(init);
                            init_ty
                        }
                    } else if let Some(ann) = ty_ann {
                        self.hir_ty_to_ty(ann)
                    } else {
                        self.fresh_infer(InferKind::General)
                    };
                    self.bind_pattern(pat, ty);
                    last_ty = TyKind::Unit;
                }
                HirStmt::Expr(e) => {
                    let ty = if is_last
                        && self.discard_loop_tail_block_depths.last().copied()
                            == Some(current_block_depth)
                    {
                        if matches!(e.kind, HirExprKind::Match(_, _)) {
                            self.discard_match_arm_value_depths
                                .push(self.match_depth + 1);
                            let ty = if let Some(expected) = expected_tail.filter(|_| is_last) {
                                self.check_expr_with_expected(e, expected)
                            } else {
                                self.check_expr(e)
                            };
                            self.discard_match_arm_value_depths.pop();
                            ty
                        } else {
                            if let Some(expected) = expected_tail.filter(|_| is_last) {
                                self.check_expr_with_expected(e, expected)
                            } else {
                                self.check_expr(e)
                            }
                        }
                    } else {
                        if let Some(expected) = expected_tail.filter(|_| is_last) {
                            self.check_expr_with_expected(e, expected)
                        } else {
                            self.check_expr(e)
                        }
                    };
                    last_ty = if is_last { ty } else { TyKind::Unit };
                }
                HirStmt::Semi(e, _) => {
                    let ty = self.check_expr(e);
                    // A diverging statement keeps the enclosing block diverging
                    // even if local items follow it. Items do not execute and
                    // must not turn `{ return x; fn helper() {} }` into `()`.
                    if ty == TyKind::Never {
                        last_ty = TyKind::Never;
                    } else {
                        last_ty = TyKind::Unit;
                    }
                }
                HirStmt::Item(item) => {
                    self.collect_item(item);
                    self.check_item(item);
                    if last_ty != TyKind::Never {
                        last_ty = TyKind::Unit;
                    }
                }
            }
        }
        self.block_depth -= 1;
        last_ty
    }

    fn check_expr(&mut self, expr: &HirExpr) -> TyKind {
        let ty = self.check_expr_inner(expr);
        self.expr_types.insert(expr.id, ty.clone());
        ty
    }

    fn check_expr_with_expected(&mut self, expr: &HirExpr, expected: &TyKind) -> TyKind {
        match &expr.kind {
            HirExprKind::Block(block) => {
                let ty = self.check_block_with_expected(block, Some(expected));
                self.unify(expected, &ty, expr.span);
                self.expr_types.insert(expr.id, expected.clone());
                return expected.clone();
            }
            HirExprKind::If(cond, then_block, else_expr) => {
                let cond_ty = self.check_expr(cond);
                self.unify_with_context(
                    &TyKind::Bool,
                    &cond_ty,
                    cond.span,
                    "checking if condition",
                );
                let then_ty = self.check_block_with_expected(then_block, Some(expected));
                self.unify(expected, &then_ty, then_block.span);
                if let Some(else_expr) = else_expr {
                    let else_ty = self.check_expr_with_expected(else_expr, expected);
                    self.unify(expected, &else_ty, else_expr.span);
                } else {
                    self.unify(expected, &TyKind::Unit, expr.span);
                }
                self.expr_types.insert(expr.id, expected.clone());
                return expected.clone();
            }
            HirExprKind::Match(scrutinee, arms) => {
                let scr_ty = self.check_expr(scrutinee);
                for arm in arms {
                    self.bind_pattern(&arm.pat, scr_ty.clone());
                    if let Some(guard) = &arm.guard {
                        let guard_ty = self.check_expr(guard);
                        self.unify_with_context(
                            &TyKind::Bool,
                            &guard_ty,
                            guard.span,
                            "checking match guard",
                        );
                    }
                    let arm_ty = self.check_expr_with_expected(&arm.body, expected);
                    self.unify(expected, &arm_ty, arm.span);
                }
                self.expr_types.insert(expr.id, expected.clone());
                return expected.clone();
            }
            HirExprKind::Array(elems) => {
                let expected = self.shallow_resolve(expected.clone());
                let elem_expected = match &expected {
                    TyKind::Array(elem, expected_len) => {
                        if *expected_len != elems.len() {
                            self.error(
                                expr.span,
                                &format!(
                                    "array length mismatch: expected {}, found {}",
                                    expected_len,
                                    elems.len(),
                                ),
                            );
                        }
                        Some(elem.as_ref().clone())
                    }
                    TyKind::Slice(elem) => Some(elem.as_ref().clone()),
                    TyKind::Adt(def_id, substs)
                        if self.is_vec_def(*def_id) && substs.len() == 1 =>
                    {
                        Some(substs[0].clone())
                    }
                    _ => None,
                };
                if let Some(elem_expected) = elem_expected {
                    for elem in elems {
                        let elem_ty = self.check_expr_with_expected(elem, &elem_expected);
                        self.unify(&elem_expected, &elem_ty, elem.span);
                    }
                    let array_ty = TyKind::Array(Box::new(elem_expected), elems.len());
                    self.unify(&expected, &array_ty, expr.span);
                    self.expr_types.insert(expr.id, array_ty.clone());
                    return array_ty;
                }
            }
            _ => {}
        }

        if let HirExprKind::Path(path) = &expr.kind {
            if let TyKind::Adt(expected_def, _) = self.shallow_resolve(expected.clone()) {
                if self.path_is_unit_variant_of_enum(path, expected_def) {
                    self.expr_types.insert(expr.id, expected.clone());
                    return expected.clone();
                }
            }
        }

        if let HirExprKind::Call(callee, args) = &expr.kind {
            if let HirExprKind::Path(path) = &callee.kind {
                if let Some(ret_ty) =
                    self.check_enum_variant_call_with_expected(path, args, expected, expr.span)
                {
                    self.expr_types.insert(callee.id, ret_ty.clone());
                    self.expr_types.insert(expr.id, ret_ty.clone());
                    return ret_ty;
                }
                if let Some(ret_ty) =
                    self.check_assoc_fn_call_on_path(path, args, expr.span, callee, Some(expected))
                {
                    self.unify(expected, &ret_ty, expr.span);
                    self.expr_types.insert(expr.id, ret_ty.clone());
                    return ret_ty;
                }
            }
        }
        if let HirExprKind::MethodCall(recv, method_name, _, args) = &expr.kind {
            let method_str = self.interner.resolve(*method_name);
            if args.is_empty() && method_str == "into_iter" {
                if let TyKind::Adt(def_id, substs) = self.shallow_resolve(expected.clone()) {
                    if self.is_known_type_path(def_id, "IntoIter") && substs.len() == 1 {
                        if let Some(vec_sym) = self.interner.lookup("Vec") {
                            if let Some(&vec_def_id) = self.type_name_to_def.get(&vec_sym) {
                                let recv_expected =
                                    TyKind::Adt(vec_def_id, vec![substs[0].clone()]);
                                let recv_ty = self.check_expr_with_expected(recv, &recv_expected);
                                self.unify(&recv_expected, &recv_ty, recv.span);
                                self.expr_types.insert(expr.id, expected.clone());
                                return expected.clone();
                            }
                        }
                    }
                }
            }
            if args.is_empty() && method_str == "to_vec" {
                if let (HirExprKind::Array(elems), TyKind::Adt(def_id, substs)) =
                    (&recv.kind, self.shallow_resolve(expected.clone()))
                {
                    if self.is_vec_def(def_id) && substs.len() == 1 {
                        let elem_ty = substs[0].clone();
                        let recv_expected = TyKind::Array(Box::new(elem_ty.clone()), elems.len());
                        let recv_ty = self.check_expr_with_expected(recv, &recv_expected);
                        self.unify(&recv_expected, &recv_ty, recv.span);
                        self.expr_types.insert(expr.id, expected.clone());
                        return expected.clone();
                    }
                }
            }
            if args.is_empty() && method_str == "?" {
                if let Some(result_expected) = self.result_of(expected.clone()) {
                    let recv_ty = self.check_expr_with_expected(recv, &result_expected);
                    self.unify(&result_expected, &recv_ty, recv.span);
                    self.expr_types.insert(expr.id, expected.clone());
                    return expected.clone();
                }
                if let Some(option_expected) = self.option_of(expected.clone()) {
                    let recv_ty = self.check_expr_with_expected(recv, &option_expected);
                    self.unify(&option_expected, &recv_ty, recv.span);
                    self.expr_types.insert(expr.id, expected.clone());
                    return expected.clone();
                }
            }
        }

        let ty = self.check_expr(expr);
        if let (TyKind::Adt(expected_def, _), TyKind::FnDef(actual_def, _)) = (
            self.shallow_resolve(expected.clone()),
            self.shallow_resolve(ty.clone()),
        ) {
            if expected_def == actual_def
                || self.def_ids_share_intrinsic_path(expected_def, actual_def)
            {
                self.expr_types.insert(expr.id, expected.clone());
                return expected.clone();
            }
        }
        if let (TyKind::FnPtr(_, _), TyKind::FnDef(_, _)) = (
            self.shallow_resolve(expected.clone()),
            self.shallow_resolve(ty.clone()),
        ) {
            self.expr_types.insert(expr.id, expected.clone());
            return expected.clone();
        }
        self.unify(expected, &ty, expr.span);
        ty
    }

    fn check_enum_variant_call_with_expected(
        &mut self,
        path: &HirPath,
        args: &[HirExpr],
        expected: &TyKind,
        span: Span,
    ) -> Option<TyKind> {
        let expected = self.shallow_resolve(expected.clone());
        let TyKind::Adt(enum_def_id, substs) = expected else {
            return None;
        };
        let variant_name = path.segments.last()?.ident;
        let variant_str = self.interner.resolve(variant_name);

        let field_tys = if self.is_result_def(enum_def_id) {
            match (variant_str, substs.as_slice()) {
                ("Ok", [ok_ty, _]) => Some(vec![ok_ty.clone()]),
                ("Err", [_, err_ty]) => Some(vec![err_ty.clone()]),
                _ => None,
            }
        } else if self.is_option_def(enum_def_id) {
            match (variant_str, substs.as_slice()) {
                ("Some", [inner_ty]) => Some(vec![inner_ty.clone()]),
                ("None", _) => Some(vec![]),
                _ => None,
            }
        } else {
            self.enum_variant_fields
                .get(&enum_def_id)
                .and_then(|variants| variants.iter().find(|(name, _)| *name == variant_name))
                .map(|(_, fields)| {
                    fields
                        .iter()
                        .map(|field_ty| self.substitute_params(field_ty, &substs))
                        .collect::<Vec<_>>()
                })
        }?;

        if args.len() != field_tys.len() {
            self.error(
                span,
                &format!(
                    "wrong number of arguments for enum variant: expected {}, found {}",
                    field_tys.len(),
                    args.len(),
                ),
            );
            for arg in args {
                self.check_expr(arg);
            }
        } else {
            for (arg, field_ty) in args.iter().zip(field_tys.iter()) {
                let actual = self.check_expr_with_expected(arg, field_ty);
                self.unify(field_ty, &actual, arg.span);
            }
        }

        Some(TyKind::Adt(enum_def_id, substs))
    }

    fn path_is_unit_variant_of_enum(&self, path: &HirPath, enum_def_id: DefId) -> bool {
        let Some(variant_name) = path.segments.last().map(|segment| segment.ident) else {
            return false;
        };
        self.enum_variant_fields
            .get(&enum_def_id)
            .is_some_and(|variants| {
                variants
                    .iter()
                    .any(|(name, fields)| *name == variant_name && fields.is_empty())
            })
    }

    fn get_expr_ty_cached(&self, expr: &HirExpr) -> TyKind {
        self.expr_types
            .get(&expr.id)
            .cloned()
            .unwrap_or(TyKind::Error)
    }

    fn check_expr_inner(&mut self, expr: &HirExpr) -> TyKind {
        match &expr.kind {
            HirExprKind::Lit(lit) => match lit {
                Literal::Int(_) => self.fresh_infer(InferKind::Integer),
                Literal::Float(_) => self.fresh_infer(InferKind::Float),
                Literal::Bool(_) => TyKind::Bool,
                Literal::Char(_) => TyKind::Char,
                Literal::String(_) => TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable),
                Literal::ByteString(bytes) => TyKind::Ref(
                    Box::new(TyKind::Array(
                        Box::new(TyKind::Uint(UintTy::U8)),
                        bytes.len(),
                    )),
                    Mutability::Immutable,
                ),
            },

            HirExprKind::Path(path) => self.infer_path_type(path, expr.id),

            HirExprKind::QualifiedPath(qpath) => self.infer_qualified_path_type(qpath, expr.id),

            HirExprKind::Binary(op, lhs, rhs) => {
                let raw_lty = self.check_expr(lhs);
                let raw_rty = self.check_expr(rhs);
                let mut lty = self.binary_operand_ty(raw_lty);
                let mut rty = self.binary_operand_ty(raw_rty);
                match op {
                    BinOp::And | BinOp::Or => {
                        self.unify(&TyKind::Bool, &lty, lhs.span);
                        self.unify(&TyKind::Bool, &rty, rhs.span);
                        TyKind::Bool
                    }
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        if let HirExprKind::Path(path) = &rhs.kind {
                            if let TyKind::Adt(expected_def, _) = self.shallow_resolve(lty.clone())
                            {
                                if self.path_is_unit_variant_of_enum(path, expected_def) {
                                    let coerced = self.check_expr_with_expected(rhs, &lty);
                                    rty = self.binary_operand_ty(coerced);
                                }
                            }
                        }
                        if let HirExprKind::Path(path) = &lhs.kind {
                            if let TyKind::Adt(expected_def, _) = self.shallow_resolve(rty.clone())
                            {
                                if self.path_is_unit_variant_of_enum(path, expected_def) {
                                    let coerced = self.check_expr_with_expected(lhs, &rty);
                                    lty = self.binary_operand_ty(coerced);
                                }
                            }
                        }
                        if let Some(impl_info) = self.lookup_operator_impl(*op, &lty, &rty) {
                            self.unify(&impl_info.self_ty, &lty, lhs.span);
                            self.unify(&impl_info.rhs_ty, &rty, rhs.span);
                            return TyKind::Bool;
                        }
                        if matches!(op, BinOp::Eq | BinOp::Ne)
                            && self.has_partial_eq_impl(&lty, &rty)
                        {
                            return TyKind::Bool;
                        }
                        self.unify_with_context(
                            &lty,
                            &rty,
                            expr.span,
                            "checking comparison operands",
                        );
                        TyKind::Bool
                    }
                    BinOp::Shl | BinOp::Shr => {
                        if let Some(output_ty) = self.generic_operator_output(*op, &lty, &rty) {
                            return output_ty;
                        }
                        if let Some(impl_info) = self.lookup_operator_impl(*op, &lty, &rty) {
                            self.unify(&impl_info.self_ty, &lty, lhs.span);
                            self.unify(&impl_info.rhs_ty, &rty, rhs.span);
                            return impl_info.output_ty;
                        }
                        lty
                    }
                    _ => {
                        if let Some(output_ty) = self.generic_operator_output(*op, &lty, &rty) {
                            return output_ty;
                        }
                        if let Some(impl_info) = self.lookup_operator_impl(*op, &lty, &rty) {
                            self.unify(&impl_info.self_ty, &lty, lhs.span);
                            self.unify(&impl_info.rhs_ty, &rty, rhs.span);
                            return impl_info.output_ty;
                        }
                        self.unify_with_context(&lty, &rty, expr.span, "checking binary operands");
                        lty
                    }
                }
            }

            HirExprKind::Unary(op, inner) => {
                let ty = self.check_expr(inner);
                match op {
                    crate::ast::UnOp::Neg | crate::ast::UnOp::Not => ty,
                    crate::ast::UnOp::Deref => match self.shallow_resolve(ty) {
                        TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => *inner,
                        TyKind::Adt(def_id, substs) => {
                            let adt_ty = TyKind::Adt(def_id, substs);
                            if self.is_string_def(def_id)
                                || self.describe_ty(&adt_ty).rsplit("::").next() == Some("String")
                            {
                                TyKind::Str
                            } else {
                                self.lookup_deref_target(&adt_ty).unwrap_or_else(|| {
                                    self.error(expr.span, "cannot dereference this type");
                                    TyKind::Error
                                })
                            }
                        }
                        _ => {
                            self.error(expr.span, "cannot dereference this type");
                            TyKind::Error
                        }
                    },
                }
            }

            HirExprKind::Call(callee, args) => {
                if let HirExprKind::Path(path) = &callee.kind {
                    match self.path_to_string(path).as_str() {
                        "core::cmp::min" | "core::cmp::max" | "cmp::min" | "cmp::max"
                            if args.len() == 2 =>
                        {
                            let lhs_ty = self.check_expr(&args[0]);
                            let rhs_ty = self.check_expr(&args[1]);
                            self.unify(&lhs_ty, &rhs_ty, args[1].span);
                            return lhs_ty;
                        }
                        "core::str::from_utf8" if args.len() == 1 => {
                            let arg_ty = self.check_expr(&args[0]);
                            let expected = TyKind::Ref(
                                Box::new(TyKind::Slice(Box::new(TyKind::Uint(UintTy::U8)))),
                                Mutability::Immutable,
                            );
                            self.unify(&expected, &arg_ty, args[0].span);
                            if let Some(result_ty) = self.result_of(TyKind::Ref(
                                Box::new(TyKind::Str),
                                Mutability::Immutable,
                            )) {
                                return result_ty;
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        _ => {}
                    }
                    if let Some(ret_ty) =
                        self.check_assoc_fn_call_on_path(path, args, expr.span, callee, None)
                    {
                        return ret_ty;
                    }
                }
                if let HirExprKind::QualifiedPath(qpath) = &callee.kind {
                    if let Some(ret_ty) =
                        self.check_assoc_fn_call_on_qualified_path(qpath, args, expr.span, callee)
                    {
                        return ret_ty;
                    }
                }
                let callee_ty = self.check_expr(callee);
                match self.shallow_resolve(callee_ty) {
                    TyKind::FnDef(def_id, _) => {
                        // Intrinsic functions: accept any args
                        if let Some(intrinsic_path) =
                            self.resolve.intrinsic_fns.get(&def_id).cloned()
                        {
                            let arg_tys =
                                args.iter().map(|a| self.check_expr(a)).collect::<Vec<_>>();
                            if args.is_empty()
                                && matches!(
                                    intrinsic_path.as_str(),
                                    "core::mem::MaybeUninit::uninit"
                                        | "std::mem::MaybeUninit::uninit"
                                )
                            {
                                if let HirExprKind::Path(path) = &callee.kind {
                                    if let Some(owner) = path.segments.iter().rev().nth(1) {
                                        let mut params = self.type_args_from_segment(owner);
                                        if params.is_empty() {
                                            params.push(self.fresh_infer(InferKind::General));
                                        }
                                        return TyKind::Adt(MAYBE_UNINIT_DEF_ID, params);
                                    }
                                }
                            }
                            if let Some(ty) = self.intrinsic_call_return_type(&intrinsic_path) {
                                return ty;
                            }
                            // For Type::new() constructors, return the type as Adt
                            if intrinsic_path.ends_with("::new") {
                                let type_name = intrinsic_path.rsplit("::").nth(1).unwrap_or("");
                                if let Some(sym) = self.interner.lookup(type_name) {
                                    if let Some(&type_def_id) = self.type_name_to_def.get(&sym) {
                                        if type_name == "Vec" {
                                            return TyKind::Adt(
                                                type_def_id,
                                                vec![self.fresh_infer(InferKind::General)],
                                            );
                                        }
                                        if type_name == "Box" && arg_tys.len() == 1 {
                                            return TyKind::Adt(
                                                type_def_id,
                                                vec![arg_tys[0].clone()],
                                            );
                                        }
                                        return TyKind::Adt(type_def_id, vec![]);
                                    }
                                }
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        if let Some(&enum_def_id) = self.resolver_variant_to_enum.get(&def_id) {
                            let (enum_def_id, substs) = match self.fresh_adt_ty(enum_def_id, vec![])
                            {
                                TyKind::Adt(def_id, substs) => (def_id, substs),
                                _ => (enum_def_id, Vec::new()),
                            };
                            let variant_name = if let HirExprKind::Path(path) = &callee.kind {
                                path.segments.last().map(|segment| segment.ident)
                            } else {
                                None
                            };
                            let expected_fields = variant_name
                                .and_then(|name| {
                                    self.enum_variant_fields.get(&enum_def_id).and_then(
                                        |variants| {
                                            variants.iter().find(|(variant, _)| *variant == name)
                                        },
                                    )
                                })
                                .map(|(_, fields)| fields.clone())
                                .unwrap_or_default();
                            if args.len() != expected_fields.len() {
                                self.error(
                                    expr.span,
                                    &format!(
                                        "wrong number of arguments for {}: expected {}, found {}",
                                        self.describe_callee(callee),
                                        expected_fields.len(),
                                        args.len(),
                                    ),
                                );
                                for arg in args {
                                    self.check_expr(arg);
                                }
                            } else {
                                for (arg, field_ty) in args.iter().zip(expected_fields.iter()) {
                                    let expected = self.substitute_params(field_ty, &substs);
                                    let actual = self.check_expr_with_expected(arg, &expected);
                                    self.unify(&expected, &actual, arg.span);
                                }
                            }
                            return TyKind::Adt(enum_def_id, substs);
                        }
                        if let Some((param_tys, ret_ty)) = self.fn_sigs.get(&def_id).cloned() {
                            let const_substs = if let HirExprKind::Path(path) = &callee.kind {
                                self.explicit_const_arg_substs_for_path(def_id, path)
                            } else {
                                HashMap::new()
                            };
                            let param_tys: Vec<TyKind> = param_tys
                                .iter()
                                .map(|ty| self.substitute_const_params(ty, &const_substs))
                                .collect();
                            let ret_ty = self.substitute_const_params(&ret_ty, &const_substs);
                            // If this is a generic function, create fresh infer vars for each type param
                            let n_generics =
                                self.generic_fn_defs.get(&def_id).copied().unwrap_or(0);
                            let (param_tys, ret_ty) = if n_generics > 0 {
                                let infer_vars: Vec<TyKind> = (0..n_generics)
                                    .map(|_| self.fresh_infer(InferKind::General))
                                    .collect();
                                let subst_params: Vec<TyKind> = param_tys
                                    .iter()
                                    .map(|t| self.substitute_params(t, &infer_vars))
                                    .collect();
                                let subst_ret = self.substitute_params(&ret_ty, &infer_vars);
                                // We'll record the concrete substs after unification
                                // Store the infer vars so we can resolve them later
                                self.generic_call_substs
                                    .insert(expr.id, (def_id, infer_vars.clone()));
                                (subst_params, subst_ret)
                            } else {
                                (param_tys, ret_ty)
                            };

                            if args.len() != param_tys.len() {
                                self.error(
                                    expr.span,
                                    &format!(
                                        "wrong number of arguments for {}: expected {}, found {}",
                                        self.describe_callee(callee),
                                        param_tys.len(),
                                        args.len(),
                                    ),
                                );
                                for a in args {
                                    self.check_expr(a);
                                }
                            } else {
                                for (arg, pty) in args.iter().zip(param_tys.iter()) {
                                    let aty = self.check_expr_with_expected(arg, pty);
                                    self.unify(pty, &aty, arg.span);
                                }
                            }
                            ret_ty
                        } else {
                            for a in args {
                                self.check_expr(a);
                            }
                            TyKind::Error
                        }
                    }
                    TyKind::FnPtr(params, ret) => self.check_pointer_call(&params, *ret, args, expr.span),
                    TyKind::Adt(adt_def_id, substs)
                        if self.struct_defs.contains_key(&adt_def_id) =>
                    {
                        let substs = if substs.is_empty() {
                            match self.fresh_adt_ty(adt_def_id, substs) {
                                TyKind::Adt(_, substs) => substs,
                                _ => Vec::new(),
                            }
                        } else {
                            substs
                        };
                        let expected_fields = self
                            .struct_defs
                            .get(&adt_def_id)
                            .cloned()
                            .unwrap_or_default();
                        for (arg, (_, field_ty)) in args.iter().zip(expected_fields.iter()) {
                            let aty = self.check_expr(arg);
                            let expected = self.substitute_params(field_ty, &substs);
                            self.unify(&expected, &aty, arg.span);
                        }
                        for arg in args.iter().skip(expected_fields.len()) {
                            self.check_expr(arg);
                        }
                        TyKind::Adt(adt_def_id, substs)
                    }
                    TyKind::Adt(enum_def_id, _) => {
                        // Enum variant constructor call, e.g. Option::Some(42)
                        // Check args against variant field types
                        let arg_tys = args.iter().map(|a| self.check_expr(a)).collect::<Vec<_>>();
                        if let HirExprKind::Path(path) = &callee.kind {
                            if let Some(last) = path.segments.last() {
                                let variant = self.interner.resolve(last.ident);
                                if self.is_option_def(enum_def_id) {
                                    return match (variant, arg_tys.first()) {
                                        ("Some", Some(value_ty)) => {
                                            TyKind::Adt(enum_def_id, vec![value_ty.clone()])
                                        }
                                        ("None", _) => TyKind::Adt(
                                            enum_def_id,
                                            vec![self.fresh_infer(InferKind::General)],
                                        ),
                                        _ => TyKind::Adt(enum_def_id, vec![]),
                                    };
                                }
                                if self.is_result_def(enum_def_id) {
                                    return match (variant, arg_tys.first()) {
                                        ("Ok", Some(value_ty)) => TyKind::Adt(
                                            enum_def_id,
                                            vec![
                                                value_ty.clone(),
                                                self.fresh_infer(InferKind::General),
                                            ],
                                        ),
                                        ("Err", Some(err_ty)) => TyKind::Adt(
                                            enum_def_id,
                                            vec![
                                                self.fresh_infer(InferKind::General),
                                                err_ty.clone(),
                                            ],
                                        ),
                                        _ => TyKind::Adt(enum_def_id, vec![]),
                                    };
                                }
                            }
                        }
                        TyKind::Adt(enum_def_id, vec![])
                    }
                    _ => {
                        for a in args {
                            self.check_expr(a);
                        }
                        TyKind::Error
                    }
                }
            }

            HirExprKind::Field(base, field_name) => {
                let base_ty = self.check_expr(base);
                let mut resolved = self.shallow_resolve(base_ty);
                for _ in 0..8 {
                    match resolved {
                        TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                            resolved = self.shallow_resolve(inner.as_ref().clone());
                            continue;
                        }
                        TyKind::Adt(def_id, substs)
                            if self.is_box_def(def_id) && substs.len() == 1 =>
                        {
                            resolved = self.shallow_resolve(substs[0].clone());
                            continue;
                        }
                        other => resolved = other,
                    }

                    match resolved.clone() {
                        TyKind::Adt(def_id, substs) => {
                            if let Some(fields) = self.struct_defs.get(&def_id) {
                                if let Some((_, fty)) =
                                    fields.iter().find(|(n, _)| *n == *field_name)
                                {
                                    return self.substitute_params(fty, &substs);
                                }
                            }
                            if let Some(target_ty) =
                                self.lookup_deref_target(&TyKind::Adt(def_id, substs))
                            {
                                resolved = self.shallow_resolve(target_ty);
                                continue;
                            }
                            if self.struct_defs.contains_key(&def_id) {
                                let field = self.interner.resolve(*field_name).to_string();
                                self.error(
                                    expr.span,
                                    &format!(
                                        "no such field `{}` on {}",
                                        field,
                                        self.describe_ty(&resolved)
                                    ),
                                );
                            }
                            return TyKind::Error;
                        }
                        TyKind::Tuple(tys) => {
                            let idx_str = self.interner.resolve(*field_name);
                            if let Ok(idx) = idx_str.parse::<usize>() {
                                if idx < tys.len() {
                                    return tys[idx].clone();
                                }
                                self.error(expr.span, "tuple index out of bounds");
                            } else {
                                self.error(expr.span, "no such field");
                            }
                            return TyKind::Error;
                        }
                        other => {
                            if Self::is_deferred_ty(&other) {
                                return self.fresh_infer(InferKind::General);
                            }
                            self.error(expr.span, "field access on non-struct type");
                            return TyKind::Error;
                        }
                    }
                }

                self.error(expr.span, "field autoderef limit reached");
                TyKind::Error
            }

            HirExprKind::Struct(path, fields, _base) => {
                if let Some(enum_ty) = self.enum_variant_type_from_path(path) {
                    if let TyKind::Adt(enum_def_id, ref substs) = enum_ty {
                        let variant_name = path.segments.last().unwrap().ident;
                        if let Some(expected_fields) = self
                            .enum_variant_named_fields
                            .get(&(enum_def_id, variant_name))
                            .cloned()
                        {
                            for fe in fields {
                                if let Some((_, fty)) =
                                    expected_fields.iter().find(|(n, _)| *n == fe.name)
                                {
                                    let expected_ty = self.substitute_params(fty, substs);
                                    let val_ty =
                                        self.check_expr_with_expected(&fe.value, &expected_ty);
                                    self.unify(&expected_ty, &val_ty, fe.span);
                                } else {
                                    self.check_expr(&fe.value);
                                }
                            }
                        } else {
                            for fe in fields {
                                self.check_expr(&fe.value);
                            }
                        }
                    }
                    return enum_ty;
                }

                let resolved_ty = self
                    .resolve
                    .resolutions
                    .get(&expr.id)
                    .copied()
                    .map(|def_id| {
                        let type_args = path
                            .segments
                            .last()
                            .map(|segment| self.type_args_from_segment(segment))
                            .unwrap_or_default();
                        if let Some(alias_ty) = self.type_alias_def_tys.get(&def_id) {
                            self.substitute_params(alias_ty, &type_args)
                        } else {
                            self.fresh_adt_ty(def_id, type_args)
                        }
                    });
                let adt_ty = resolved_ty.or_else(|| {
                    match self.shallow_resolve(self.path_segments_to_ty(&path.segments)) {
                        TyKind::Adt(def_id, substs) => Some(self.fresh_adt_ty(def_id, substs)),
                        _ => None,
                    }
                });

                if let Some(TyKind::Adt(def_id, substs)) = adt_ty {
                    if let Some(expected_fields) = self.struct_defs.get(&def_id).cloned() {
                        for fe in fields {
                            if let Some((_, fty)) =
                                expected_fields.iter().find(|(n, _)| *n == fe.name)
                            {
                                let expected_ty = self.substitute_params(fty, &substs);
                                let val_ty = self.check_expr_with_expected(&fe.value, &expected_ty);
                                self.unify(&expected_ty, &val_ty, fe.span);
                            } else {
                                self.check_expr(&fe.value);
                            }
                        }
                    } else {
                        for fe in fields {
                            self.check_expr(&fe.value);
                        }
                    }
                    TyKind::Adt(def_id, substs)
                } else {
                    for fe in fields {
                        self.check_expr(&fe.value);
                    }
                    TyKind::Error
                }
            }

            HirExprKind::Block(block) => self.check_block(block),

            HirExprKind::If(cond, then_block, else_expr) => {
                let cond_ty = self.check_expr(cond);
                self.unify_with_context(
                    &TyKind::Bool,
                    &cond_ty,
                    cond.span,
                    "checking if condition",
                );
                let then_ty = self.check_block(then_block);
                if let Some(else_e) = else_expr {
                    let else_ty = self.check_expr(else_e);
                    self.unify_with_context(
                        &then_ty,
                        &else_ty,
                        expr.span,
                        "checking if branch types",
                    );
                    then_ty
                } else {
                    TyKind::Unit
                }
            }

            HirExprKind::Match(scrutinee, arms) => {
                self.match_depth += 1;
                let current_match_depth = self.match_depth;
                let scr_ty = self.check_expr(scrutinee);
                let result_ty = if arms.is_empty() {
                    TyKind::Never
                } else if self.discard_match_arm_value_depths.last().copied()
                    == Some(current_match_depth)
                {
                    for arm in arms {
                        self.bind_pattern(&arm.pat, scr_ty.clone());
                        if let Some(guard) = &arm.guard {
                            let guard_ty = self.check_expr(guard);
                            self.unify_with_context(
                                &TyKind::Bool,
                                &guard_ty,
                                guard.span,
                                "checking match guard",
                            );
                        }
                        self.check_expr(&arm.body);
                    }
                    TyKind::Unit
                } else {
                    self.bind_pattern(&arms[0].pat, scr_ty.clone());
                    if let Some(guard) = &arms[0].guard {
                        let guard_ty = self.check_expr(guard);
                        self.unify_with_context(
                            &TyKind::Bool,
                            &guard_ty,
                            guard.span,
                            "checking match guard",
                        );
                    }
                    let mut result_ty = self.check_expr(&arms[0].body);
                    for arm in &arms[1..] {
                        self.bind_pattern(&arm.pat, scr_ty.clone());
                        if let Some(guard) = &arm.guard {
                            let guard_ty = self.check_expr(guard);
                            self.unify_with_context(
                                &TyKind::Bool,
                                &guard_ty,
                                guard.span,
                                "checking match guard",
                            );
                        }
                        let arm_ty = self.check_expr(&arm.body);
                        if let Some(coerced) = self.common_coerced_ty(&result_ty, &arm_ty, arm.span)
                        {
                            result_ty = coerced;
                        } else {
                            self.unify_with_context(
                                &result_ty,
                                &arm_ty,
                                arm.span,
                                "checking match arm result type",
                            );
                        }
                    }
                    result_ty
                };
                self.match_depth -= 1;
                result_ty
            }

            HirExprKind::Assign(lhs, rhs) => {
                let lty = self.check_expr(lhs);
                let rty = self.check_expr_with_expected(rhs, &lty);
                self.unify_with_context(&lty, &rty, expr.span, "checking assignment type");
                TyKind::Unit
            }

            HirExprKind::AssignOp(op, lhs, rhs) => {
                let raw_lty = self.check_expr(lhs);
                let raw_rty = self.check_expr(rhs);
                let lty = self.binary_operand_ty(raw_lty);
                let rty = self.binary_operand_ty(raw_rty);
                if matches!(op, BinOp::Shl | BinOp::Shr) {
                    if self.generic_operator_output(*op, &lty, &rty).is_some()
                        || self.lookup_operator_impl(*op, &lty, &rty).is_some()
                        || matches!(self.shallow_resolve(lty.clone()), TyKind::Adt(_, _))
                    {
                        return TyKind::Unit;
                    }
                    match self.shallow_resolve(rty.clone()) {
                        TyKind::Int(_) | TyKind::Uint(_) | TyKind::Infer(_) | TyKind::Param(_) => {}
                        _ => self.unify(&TyKind::Uint(UintTy::Usize), &rty, rhs.span),
                    }
                    return TyKind::Unit;
                }
                if self.generic_operator_output(*op, &lty, &rty).is_some()
                    || self.lookup_operator_impl(*op, &lty, &rty).is_some()
                    || matches!(self.shallow_resolve(lty.clone()), TyKind::Adt(_, _))
                {
                    return TyKind::Unit;
                }
                self.unify(&lty, &rty, expr.span);
                TyKind::Unit
            }

            HirExprKind::Return(val) => {
                if let Some(ret_ty) = self.current_fn_ret.clone() {
                    let val_ty = val
                        .as_ref()
                        .map(|e| self.check_expr_with_expected(e, &ret_ty))
                        .unwrap_or(TyKind::Unit);
                    let span = val.as_ref().map(|e| e.span).unwrap_or(expr.span);
                    self.unify(&ret_ty, &val_ty, span);
                } else if let Some(e) = val.as_ref() {
                    self.check_expr(e);
                }
                TyKind::Never
            }

            HirExprKind::Ref(inner, mutability) => {
                let inner_ty = self.check_expr(inner);
                TyKind::Ref(Box::new(inner_ty), *mutability)
            }

            HirExprKind::RawRef(inner, mutability) => {
                let inner_ty = self.check_expr(inner);
                TyKind::RawPtr(Box::new(inner_ty), *mutability)
            }

            HirExprKind::Deref(inner) => {
                let inner_ty = self.check_expr(inner);
                match self.shallow_resolve(inner_ty) {
                    TyKind::Ref(pointee, _) | TyKind::RawPtr(pointee, _) => *pointee,
                    TyKind::Adt(def_id, substs) if self.is_box_def(def_id) && substs.len() == 1 => {
                        substs[0].clone()
                    }
                    TyKind::Adt(def_id, substs) => {
                        let adt_ty = TyKind::Adt(def_id, substs);
                        if self.is_string_def(def_id)
                            || self.describe_ty(&adt_ty).rsplit("::").next() == Some("String")
                        {
                            TyKind::Str
                        } else {
                            self.lookup_deref_target(&adt_ty).unwrap_or_else(|| {
                                self.error(
                                    expr.span,
                                    &format!(
                                        "cannot dereference this type: {}",
                                        self.describe_ty(&adt_ty)
                                    ),
                                );
                                TyKind::Error
                            })
                        }
                    }
                    other => {
                        if Self::is_deferred_ty(&other) {
                            self.fresh_infer(InferKind::General)
                        } else {
                            self.error(
                                expr.span,
                                &format!(
                                    "cannot dereference this type: {}",
                                    self.describe_ty(&other)
                                ),
                            );
                            TyKind::Error
                        }
                    }
                }
            }

            HirExprKind::Tuple(es) => {
                let tys: Vec<TyKind> = es.iter().map(|e| self.check_expr(e)).collect();
                if tys.is_empty() {
                    TyKind::Unit
                } else {
                    TyKind::Tuple(tys)
                }
            }

            HirExprKind::Array(es) => {
                if es.is_empty() {
                    return TyKind::Array(Box::new(self.fresh_infer(InferKind::General)), 0);
                }
                let mut elem_ty = self.check_expr(&es[0]);
                for e in &es[1..] {
                    let t = self.check_expr(e);
                    if let Some(coerced) = self.common_coerced_ty(&elem_ty, &t, e.span) {
                        elem_ty = coerced;
                    } else {
                        self.unify(&elem_ty, &t, e.span);
                    }
                }
                TyKind::Array(Box::new(elem_ty), es.len())
            }

            HirExprKind::Index(base, idx) => {
                let base_ty = self.check_expr(base);
                let idx_ty_raw = self.check_expr(idx);
                let idx_ty = self.shallow_resolve(idx_ty_raw);
                let resolved = self.index_target_ty(base_ty);
                let is_range = matches!(idx.kind, HirExprKind::Range(_, _, _));
                let resolved_desc = self.describe_ty(&resolved);
                match resolved {
                    TyKind::Array(elem, _) | TyKind::Slice(elem) => {
                        self.check_builtin_index_ty(&idx_ty, idx.span, is_range);
                        if is_range {
                            TyKind::Slice(elem)
                        } else {
                            *elem
                        }
                    }
                    TyKind::Str => {
                        if is_range {
                            TyKind::Str
                        } else {
                            self.error(
                                expr.span,
                                &format!("cannot index this type: {}", resolved_desc),
                            );
                            TyKind::Error
                        }
                    }
                    TyKind::Adt(def_id, substs) => {
                        if self.is_vec_def(def_id) && substs.len() == 1 {
                            self.check_builtin_index_ty(&idx_ty, idx.span, is_range);
                            let elem_ty = self.shallow_resolve(substs[0].clone());
                            if is_range {
                                TyKind::Slice(Box::new(elem_ty))
                            } else {
                                elem_ty
                            }
                        } else if self.is_string_def(def_id) {
                            if is_range {
                                TyKind::Str
                            } else {
                                self.error(
                                    expr.span,
                                    &format!("cannot index this type: {}", resolved_desc),
                                );
                                TyKind::Error
                            }
                        } else if !is_range {
                            if let Some(output_ty) = self.lookup_index_output(def_id, &idx_ty) {
                                output_ty
                            } else if let Some(target_ty) =
                                self.lookup_deref_target(&TyKind::Adt(def_id, substs.clone()))
                            {
                                self.index_builtin_target(
                                    target_ty, &idx_ty, is_range, idx.span, expr.span,
                                )
                                .unwrap_or_else(|| {
                                    self.error(
                                        expr.span,
                                        &format!("cannot index this type: {}", resolved_desc),
                                    );
                                    TyKind::Error
                                })
                            } else {
                                self.error(
                                    expr.span,
                                    &format!("cannot index this type: {}", resolved_desc),
                                );
                                TyKind::Error
                            }
                        } else {
                            self.lookup_deref_target(&TyKind::Adt(def_id, substs.clone()))
                                .and_then(|target_ty| {
                                    self.index_builtin_target(
                                        target_ty, &idx_ty, is_range, idx.span, expr.span,
                                    )
                                })
                                .unwrap_or_else(|| {
                                    self.error(
                                        expr.span,
                                        &format!("cannot index this type: {}", resolved_desc),
                                    );
                                    TyKind::Error
                                })
                        }
                    }
                    _ => {
                        if Self::is_deferred_ty(&resolved) {
                            self.fresh_infer(InferKind::General)
                        } else {
                            self.error(
                                expr.span,
                                &format!("cannot index this type: {}", resolved_desc),
                            );
                            TyKind::Error
                        }
                    }
                }
            }

            HirExprKind::Cast(inner, ty) => {
                self.check_expr(inner);
                self.hir_ty_to_ty(ty)
            }

            HirExprKind::Loop(block, _) => {
                self.loop_break_tys.push(Vec::new());
                self.discard_loop_tail_block_depths
                    .push(self.block_depth + 1);
                self.check_block(block);
                self.discard_loop_tail_block_depths.pop();
                let break_tys = self.loop_break_tys.pop().unwrap_or_default();
                let Some(first) = break_tys.first().cloned() else {
                    return TyKind::Never;
                };
                for ty in break_tys.iter().skip(1) {
                    self.unify(&first, ty, expr.span);
                }
                self.resolve_ty_full(first)
            }

            HirExprKind::Break(_, val) => {
                let ty = val
                    .as_ref()
                    .map(|v| self.check_expr(v))
                    .unwrap_or(TyKind::Unit);
                if let Some(loop_break_tys) = self.loop_break_tys.last_mut() {
                    loop_break_tys.push(ty);
                }
                TyKind::Never
            }

            HirExprKind::Continue(_) => TyKind::Never,
            HirExprKind::Paren(inner) => self.check_expr(inner),
            HirExprKind::Unsafe(block) => self.check_block(block),

            HirExprKind::MethodCall(recv, method_name, type_args, args) => {
                let recv_ty = self.check_expr(recv);
                let method_str = self.interner.resolve(*method_name);
                let defer_closure_args = matches!(
                    method_str,
                    "sort_by"
                        | "find"
                        | "position"
                        | "any"
                        | "all"
                        | "map"
                        | "filter"
                        | "filter_map"
                        | "retain"
                ) && matches!(
                    args.first().map(|arg| &arg.kind),
                    Some(HirExprKind::Closure(..))
                );
                if !defer_closure_args {
                    for a in args {
                        self.check_expr(a);
                    }
                }

                // Resolve the receiver type to find the method
                let base_ty = self.shallow_resolve(recv_ty.clone());
                // Unwrap references to get the underlying type name
                let mut inner_ty = match &base_ty {
                    TyKind::Ref(inner, _) => self.shallow_resolve(inner.as_ref().clone()),
                    other => other.clone(),
                };
                if matches!(
                    &inner_ty,
                    TyKind::Adt(def_id, _)
                        if self.describe_ty(&TyKind::Adt(*def_id, Vec::new()))
                            .rsplit("::")
                            .next()
                            == Some("MutexGuard")
                            || self.describe_ty(&inner_ty).rsplit("::").next() == Some("MutexGuard")
                ) {
                    if let Some(target_ty) = self.lookup_deref_target(&inner_ty) {
                        inner_ty = self.shallow_resolve(target_ty);
                    }
                }

                if method_str == "?" && args.is_empty() {
                    if let Some(inner_option_ty) = self.option_inner_ty(&inner_ty) {
                        return inner_option_ty;
                    }
                    if let TyKind::Adt(def_id, substs) = &inner_ty {
                        if self.is_result_def(*def_id) && substs.len() == 2 {
                            return substs[0].clone();
                        }
                    }
                    return self.fresh_infer(InferKind::General);
                }

                let inner_is_string_like = matches!(&inner_ty, TyKind::Str)
                    || matches!(&inner_ty, TyKind::Adt(def_id, _) if self.is_string_def(*def_id));
                if matches!(&inner_ty, TyKind::RawPtr(_, _)) {
                    if method_str == "is_null" && args.is_empty() {
                        return TyKind::Bool;
                    }
                    if method_str == "add" && args.len() == 1 {
                        let aty = self.get_expr_ty_cached(&args[0]);
                        self.unify(&TyKind::Uint(UintTy::Usize), &aty, args[0].span);
                        return inner_ty.clone();
                    }
                }

                // Handle .len() on arrays and slices
                if method_str == "len" && args.is_empty() {
                    if matches!(
                        &inner_ty,
                        TyKind::Array(_, _) | TyKind::Slice(_) | TyKind::Str
                    ) {
                        return TyKind::Uint(UintTy::Usize);
                    }
                }

                if method_str == "is_empty" && args.is_empty() {
                    if matches!(
                        &inner_ty,
                        TyKind::Array(_, _) | TyKind::Slice(_) | TyKind::Str
                    ) {
                        return TyKind::Bool;
                    }
                }

                if matches!(method_str, "to_le_bytes" | "to_be_bytes" | "to_ne_bytes")
                    && args.is_empty()
                {
                    if let Some(width) = self.primitive_byte_width(&inner_ty) {
                        return TyKind::Array(Box::new(TyKind::Uint(UintTy::U8)), width);
                    }
                }

                if Self::is_integer_ty(&inner_ty) {
                    match method_str {
                        "wrapping_add" | "wrapping_sub" | "wrapping_mul" | "wrapping_div"
                        | "wrapping_rem" | "saturating_add" | "saturating_sub"
                        | "saturating_mul" | "unchecked_add" | "unchecked_sub"
                        | "unchecked_mul"
                            if args.len() == 1 =>
                        {
                            return inner_ty.clone();
                        }
                        "checked_add" | "checked_sub" | "checked_mul" | "checked_div"
                        | "checked_rem"
                            if args.len() == 1 =>
                        {
                            return self
                                .option_of(inner_ty.clone())
                                .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                        }
                        "is_power_of_two" | "is_ascii" if args.is_empty() => return TyKind::Bool,
                        _ => {}
                    }
                }

                if method_str == "next" && args.is_empty() {
                    if let TyKind::Slice(elem) = &inner_ty {
                        return self
                            .option_of(elem.as_ref().clone())
                            .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                    }
                }

                if inner_is_string_like {
                    match method_str {
                        "as_str" if args.is_empty() => {
                            return TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                        }
                        "contains" | "starts_with" | "ends_with" if args.len() == 1 => {
                            return TyKind::Bool;
                        }
                        "find" | "rfind" if args.len() == 1 => {
                            if let Some(ty) = self.option_of(TyKind::Uint(UintTy::Usize)) {
                                return ty;
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "trim" | "trim_start" | "trim_end" if args.is_empty() => {
                            return TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                        }
                        "trim_matches" | "trim_start_matches" | "trim_end_matches"
                            if args.len() == 1 =>
                        {
                            return TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                        }
                        "to_string" | "to_owned" if args.is_empty() => {
                            return self
                                .string_ty()
                                .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                        }
                        "as_bytes" if args.is_empty() => {
                            return TyKind::Ref(
                                Box::new(TyKind::Slice(Box::new(TyKind::Uint(UintTy::U8)))),
                                Mutability::Immutable,
                            );
                        }
                        "bytes" if args.is_empty() => {
                            return TyKind::Slice(Box::new(TyKind::Uint(UintTy::U8)));
                        }
                        "split" | "split_whitespace" | "split_ascii_whitespace" | "lines"
                            if args.len() <= 1 =>
                        {
                            return TyKind::Slice(Box::new(TyKind::Ref(
                                Box::new(TyKind::Str),
                                Mutability::Immutable,
                            )));
                        }
                        _ => {}
                    }
                }

                if let Some(ty) = self.slice_method_ty(&inner_ty, method_str, args) {
                    return ty;
                }

                if let TyKind::Slice(elem) | TyKind::Array(elem, _) = &inner_ty {
                    match method_str {
                        "iter" if args.is_empty() => {
                            return TyKind::Slice(Box::new(TyKind::Ref(
                                Box::new(elem.as_ref().clone()),
                                Mutability::Immutable,
                            )));
                        }
                        "iter_mut" if args.is_empty() => {
                            return TyKind::Slice(Box::new(TyKind::Ref(
                                Box::new(elem.as_ref().clone()),
                                Mutability::Mut,
                            )));
                        }
                        "enumerate" if args.is_empty() => {
                            return TyKind::Slice(Box::new(TyKind::Tuple(vec![
                                TyKind::Uint(UintTy::Usize),
                                elem.as_ref().clone(),
                            ])));
                        }
                        "copy_from_slice" if args.len() == 1 => return TyKind::Unit,
                        "to_vec" if args.is_empty() => {
                            if let Some(vec_sym) = self.interner.lookup("Vec") {
                                if let Some(&vec_def_id) = self.type_name_to_def.get(&vec_sym) {
                                    return TyKind::Adt(
                                        vec_def_id,
                                        vec![self.shallow_resolve(elem.as_ref().clone())],
                                    );
                                }
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "first" if args.is_empty() => {
                            if let Some(ty) =
                                self.option_of(TyKind::Ref(elem.clone(), Mutability::Immutable))
                            {
                                return ty;
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "split_first" if args.is_empty() => {
                            let head_ty = TyKind::Ref(elem.clone(), Mutability::Immutable);
                            let tail_ty = TyKind::Ref(
                                Box::new(TyKind::Slice(elem.clone())),
                                Mutability::Immutable,
                            );
                            if let Some(ty) = self.option_of(TyKind::Tuple(vec![head_ty, tail_ty]))
                            {
                                return ty;
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        _ => {}
                    }
                }

                if let TyKind::Adt(def_id, substs) = &inner_ty {
                    if self.is_vec_def(*def_id) {
                        match method_str {
                            "len" if args.is_empty() => return TyKind::Uint(UintTy::Usize),
                            "is_empty" if args.is_empty() => return TyKind::Bool,
                            _ => {}
                        }
                    }
                    if self.is_nonzero_usize_def(*def_id) {
                        match method_str {
                            "get" if args.is_empty() => return TyKind::Uint(UintTy::Usize),
                            "is_power_of_two" if args.is_empty() => return TyKind::Bool,
                            _ => {}
                        }
                    }
                    if self.is_vec_def(*def_id) && substs.len() == 1 {
                        let elem_ty = self.shallow_resolve(substs[0].clone());
                        match method_str {
                            "iter" if args.is_empty() => {
                                return TyKind::Slice(Box::new(TyKind::Ref(
                                    Box::new(elem_ty.clone()),
                                    Mutability::Immutable,
                                )));
                            }
                            "into_iter" if args.is_empty() => {
                                return self
                                    .vec_into_iter_ty(elem_ty.clone())
                                    .unwrap_or_else(|| TyKind::Slice(Box::new(elem_ty.clone())));
                            }
                            "iter_mut" if args.is_empty() => {
                                return TyKind::Slice(Box::new(TyKind::Ref(
                                    Box::new(elem_ty.clone()),
                                    Mutability::Mut,
                                )));
                            }
                            _ => {}
                        }
                    }
                }

                if method_str == "sort_by" && args.len() == 1 {
                    let elem_ty = match &inner_ty {
                        TyKind::Slice(elem) | TyKind::Array(elem, _) => Some(elem.as_ref().clone()),
                        TyKind::Adt(_, substs) if substs.len() == 1 => Some(substs[0].clone()),
                        _ => None,
                    };
                    if let Some(elem_ty) = elem_ty {
                        if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind {
                            if params.len() == 2 {
                                let cmp_arg_ty =
                                    TyKind::Ref(Box::new(elem_ty), Mutability::Immutable);
                                for (param, expected_ty) in
                                    params.iter().zip([cmp_arg_ty.clone(), cmp_arg_ty])
                                {
                                    self.bind_closure_param(param, expected_ty);
                                }

                                let ordering_ty = self.comparison_ordering_ty();
                                self.check_closure_body_return(
                                    ret_ty.as_deref(),
                                    Some(ordering_ty),
                                    body,
                                    expr.span,
                                );
                                return TyKind::Unit;
                            }
                        }
                    }
                }

                if let Some(item_ty) = self.iter_item_ty(&inner_ty) {
                    match method_str {
                        "find" if args.len() == 1 => {
                            if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind {
                                if params.len() == 1 {
                                    self.bind_closure_param(
                                        &params[0],
                                        TyKind::Ref(
                                            Box::new(item_ty.clone()),
                                            Mutability::Immutable,
                                        ),
                                    );
                                    self.check_closure_body_return(
                                        ret_ty.as_deref(),
                                        Some(TyKind::Bool),
                                        body,
                                        expr.span,
                                    );
                                    return self
                                        .option_of(item_ty)
                                        .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                                }
                            }
                        }
                        "position" | "any" | "all" if args.len() == 1 => {
                            if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind {
                                if params.len() == 1 {
                                    self.bind_closure_param(&params[0], item_ty.clone());
                                    self.check_closure_body_return(
                                        ret_ty.as_deref(),
                                        Some(TyKind::Bool),
                                        body,
                                        expr.span,
                                    );
                                    return if method_str == "position" {
                                        self.option_of(TyKind::Uint(UintTy::Usize))
                                            .unwrap_or_else(|| self.fresh_infer(InferKind::General))
                                    } else {
                                        TyKind::Bool
                                    };
                                }
                            }
                        }
                        "map" if args.len() == 1 => {
                            if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind {
                                if params.len() == 1 {
                                    self.bind_closure_param(&params[0], item_ty.clone());
                                    let body_ty = self.check_closure_body_return(
                                        ret_ty.as_deref(),
                                        None,
                                        body,
                                        expr.span,
                                    );
                                    return TyKind::Slice(Box::new(body_ty));
                                }
                            }
                            let mapper_ty = self.get_expr_ty_cached(&args[0]);
                            let mapped_ty = self
                                .callable_output_ty(&mapper_ty)
                                .unwrap_or_else(|| mapper_ty.clone());
                            return TyKind::Slice(Box::new(mapped_ty));
                        }
                        "filter" if args.len() == 1 => {
                            if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind {
                                if params.len() == 1 {
                                    self.bind_closure_param(
                                        &params[0],
                                        TyKind::Ref(
                                            Box::new(item_ty.clone()),
                                            Mutability::Immutable,
                                        ),
                                    );
                                    self.check_closure_body_return(
                                        ret_ty.as_deref(),
                                        Some(TyKind::Bool),
                                        body,
                                        expr.span,
                                    );
                                }
                            }
                            return TyKind::Slice(Box::new(item_ty));
                        }
                        "filter_map" if args.len() == 1 => {
                            if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind {
                                if params.len() == 1 {
                                    self.bind_closure_param(&params[0], item_ty.clone());
                                    let body_ty = self.check_closure_body_return(
                                        ret_ty.as_deref(),
                                        None,
                                        body,
                                        expr.span,
                                    );
                                    if let Some(mapped_ty) = self.option_inner_ty(&body_ty) {
                                        return TyKind::Slice(Box::new(mapped_ty));
                                    }
                                    return TyKind::Slice(Box::new(
                                        self.fresh_infer(InferKind::General),
                                    ));
                                }
                            }
                        }
                        "collect" if args.is_empty() => {
                            if let Some(target_ty) =
                                type_args.first().map(|ty| self.hir_ty_to_ty(ty))
                            {
                                match self.shallow_resolve(target_ty.clone()) {
                                    TyKind::Adt(def_id, _) if self.is_string_def(def_id) => {
                                        return target_ty;
                                    }
                                    TyKind::Adt(def_id, substs) if self.is_vec_def(def_id) => {
                                        let elem_ty = substs
                                            .first()
                                            .filter(|ty| !matches!(ty, TyKind::Error))
                                            .cloned()
                                            .unwrap_or_else(|| item_ty.clone());
                                        return TyKind::Adt(def_id, vec![elem_ty]);
                                    }
                                    TyKind::Error => {}
                                    other => return other,
                                }
                            }
                            if let Some(vec_sym) = self.interner.lookup("Vec") {
                                if let Some(&vec_def_id) = self.type_name_to_def.get(&vec_sym) {
                                    return TyKind::Adt(vec_def_id, vec![item_ty]);
                                }
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        _ => {}
                    }
                }

                if let Some(inner_option_ty) = self.option_inner_ty(&inner_ty) {
                    match method_str {
                        "is_some" | "is_none" if args.is_empty() => return TyKind::Bool,
                        "as_ref" if args.is_empty() => {
                            if let Some(ty) = self.option_of(TyKind::Ref(
                                Box::new(inner_option_ty.clone()),
                                Mutability::Immutable,
                            )) {
                                return ty;
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "as_mut" if args.is_empty() => {
                            if let Some(ty) = self.option_of(TyKind::Ref(
                                Box::new(inner_option_ty.clone()),
                                Mutability::Mut,
                            )) {
                                return ty;
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "unwrap" if args.is_empty() => return inner_option_ty.clone(),
                        "expect" if args.len() == 1 => return inner_option_ty.clone(),
                        "unwrap_or" if args.len() == 1 => {
                            let default_ty = self.get_expr_ty_cached(&args[0]);
                            self.unify(&inner_option_ty, &default_ty, args[0].span);
                            return inner_option_ty.clone();
                        }
                        "ok_or" if args.len() == 1 => {
                            let err_ty = self.get_expr_ty_cached(&args[0]);
                            return self
                                .result_of2(inner_option_ty.clone(), err_ty)
                                .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                        }
                        "ok_or_else" if args.len() == 1 => {
                            let err_ty = self
                                .callable_output_ty(&self.get_expr_ty_cached(&args[0]))
                                .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            return self
                                .result_of2(inner_option_ty.clone(), err_ty)
                                .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                        }
                        "copied" if args.is_empty() => {
                            if let TyKind::Ref(inner, _) =
                                self.shallow_resolve(inner_option_ty.clone())
                            {
                                return self
                                    .option_of(inner.as_ref().clone())
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                        }
                        "cloned" if args.is_empty() => {
                            if let TyKind::Ref(inner, _) =
                                self.shallow_resolve(inner_option_ty.clone())
                            {
                                return self
                                    .option_of(inner.as_ref().clone())
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                        }
                        _ => {}
                    }
                    if method_str == "map" && args.len() == 1 {
                        if let HirExprKind::Closure(params, _, body, _) = &args[0].kind {
                            if params.len() == 1 {
                                self.bind_closure_param(&params[0], inner_option_ty.clone());
                                let body_ty =
                                    self.check_closure_body_return(None, None, body, expr.span);
                                return self
                                    .option_of(body_ty)
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                        }
                        let mapper_ty = self.get_expr_ty_cached(&args[0]);
                        if let Some(mapped_ty) =
                            self.callable_map_output_ty(&inner_option_ty, &mapper_ty, args[0].span)
                        {
                            return self
                                .option_of(mapped_ty)
                                .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                        }
                    }
                }

                if method_str == "try_into" && args.is_empty() {
                    let array_len = match &recv.kind {
                        HirExprKind::Index(_, idx) => self.const_range_len(idx),
                        _ => match &inner_ty {
                            TyKind::Array(_, n) => Some(*n),
                            _ => None,
                        },
                    };
                    let elem_ty = match &inner_ty {
                        TyKind::Slice(elem) | TyKind::Array(elem, _) => Some(elem.as_ref().clone()),
                        _ => None,
                    };
                    if let (Some(len), Some(elem_ty)) = (array_len, elem_ty) {
                        if let Some(result_ty) =
                            self.result_of(TyKind::Array(Box::new(elem_ty), len))
                        {
                            return result_ty;
                        }
                        return self.fresh_infer(InferKind::General);
                    }
                }

                if matches!(&inner_ty, TyKind::Adt(def_id, _) if *def_id == SYNTH_PARSED_ARGS_DEF_ID)
                {
                    match method_str {
                        "has" if args.len() == 1 => return TyKind::Bool,
                        "opt" if args.len() == 1 => {
                            let opt_sym = self.interner.lookup("Option");
                            if let Some(sym) = opt_sym {
                                if let Some(&def_id) = self.type_name_to_def.get(&sym) {
                                    return TyKind::Adt(
                                        def_id,
                                        vec![TyKind::Ref(
                                            Box::new(TyKind::Str),
                                            Mutability::Immutable,
                                        )],
                                    );
                                }
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "first_or" if args.len() == 1 => {
                            return TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                        }
                        "pos" if args.len() == 1 => {
                            let opt_sym = self.interner.lookup("Option");
                            if let Some(sym) = opt_sym {
                                if let Some(&def_id) = self.type_name_to_def.get(&sym) {
                                    return TyKind::Adt(
                                        def_id,
                                        vec![TyKind::Ref(
                                            Box::new(TyKind::Str),
                                            Mutability::Immutable,
                                        )],
                                    );
                                }
                            }
                            return self.fresh_infer(InferKind::General);
                        }
                        "opt_u32" if args.len() == 2 => return TyKind::Uint(UintTy::U32),
                        _ => {}
                    }
                }

                if let TyKind::Adt(def_id, substs) = &inner_ty {
                    if self.is_range_def(*def_id) && method_str == "contains" && args.len() == 1 {
                        return TyKind::Bool;
                    }
                    if self.is_vec_deque_def(*def_id) && substs.len() == 1 {
                        let elem_ty = self.shallow_resolve(substs[0].clone());
                        match method_str {
                            "len" if args.is_empty() => return TyKind::Uint(UintTy::Usize),
                            "is_empty" if args.is_empty() => return TyKind::Bool,
                            "push_back" if args.len() == 1 => {
                                let arg_ty = self.get_expr_ty_cached(&args[0]);
                                self.unify(&elem_ty, &arg_ty, args[0].span);
                                return TyKind::Unit;
                            }
                            "pop_front" if args.is_empty() => {
                                return self
                                    .option_of(elem_ty)
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                            "clear" if args.is_empty() => return TyKind::Unit,
                            "reserve" if args.len() == 1 => {
                                let arg_ty = self.get_expr_ty_cached(&args[0]);
                                self.unify(&TyKind::Uint(UintTy::Usize), &arg_ty, args[0].span);
                                return TyKind::Unit;
                            }
                            _ => {}
                        }
                    }
                    if self.is_vec_def(*def_id) && substs.len() == 1 {
                        let elem_ty = self.shallow_resolve(substs[0].clone());
                        match method_str {
                            "len" if args.is_empty() => return TyKind::Uint(UintTy::Usize),
                            "is_empty" if args.is_empty() => return TyKind::Bool,
                            "push" if args.len() == 1 => {
                                let arg_ty = self.get_expr_ty_cached(&args[0]);
                                self.unify(&elem_ty, &arg_ty, args[0].span);
                                return TyKind::Unit;
                            }
                            "pop" if args.is_empty() => {
                                return self
                                    .option_of(elem_ty.clone())
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                            "last" if args.is_empty() => {
                                return self
                                    .option_of(TyKind::Ref(
                                        Box::new(elem_ty.clone()),
                                        Mutability::Immutable,
                                    ))
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                            "truncate" if args.len() == 1 => {
                                let arg_ty = self.get_expr_ty_cached(&args[0]);
                                self.unify(&TyKind::Uint(UintTy::Usize), &arg_ty, args[0].span);
                                return TyKind::Unit;
                            }
                            "clear" if args.is_empty() => return TyKind::Unit,
                            "remove" if args.len() == 1 => {
                                let arg_ty = self.get_expr_ty_cached(&args[0]);
                                self.unify(&TyKind::Uint(UintTy::Usize), &arg_ty, args[0].span);
                                return elem_ty.clone();
                            }
                            "drain" if args.len() == 1 => {
                                self.check_expr(&args[0]);
                                return self
                                    .vec_into_iter_ty(elem_ty.clone())
                                    .unwrap_or_else(|| TyKind::Slice(Box::new(elem_ty.clone())));
                            }
                            "insert" if args.len() == 2 => {
                                let idx_ty = self.get_expr_ty_cached(&args[0]);
                                let val_ty = self.get_expr_ty_cached(&args[1]);
                                self.unify(&TyKind::Uint(UintTy::Usize), &idx_ty, args[0].span);
                                self.unify(&elem_ty, &val_ty, args[1].span);
                                return TyKind::Unit;
                            }
                            "retain" if args.len() == 1 => {
                                if let HirExprKind::Closure(params, ret_ty, body, _) = &args[0].kind
                                {
                                    if params.len() == 1 {
                                        self.bind_closure_param(
                                            &params[0],
                                            TyKind::Ref(
                                                Box::new(elem_ty.clone()),
                                                Mutability::Immutable,
                                            ),
                                        );
                                        self.check_closure_body_return(
                                            ret_ty.as_deref(),
                                            Some(TyKind::Bool),
                                            body,
                                            expr.span,
                                        );
                                        return TyKind::Unit;
                                    }
                                }
                            }
                            "as_slice" if args.is_empty() => {
                                return TyKind::Ref(
                                    Box::new(TyKind::Slice(Box::new(elem_ty))),
                                    Mutability::Immutable,
                                );
                            }
                            _ => {}
                        }
                    }
                    if self.is_btree_set_def(*def_id) && substs.len() == 1 {
                        let elem_ty = self.shallow_resolve(substs[0].clone());
                        match method_str {
                            "contains" if args.len() == 1 => return TyKind::Bool,
                            "insert" | "remove" if args.len() == 1 => return TyKind::Bool,
                            "clear" if args.is_empty() => return TyKind::Unit,
                            "iter" if args.is_empty() => {
                                return TyKind::Slice(Box::new(TyKind::Ref(
                                    Box::new(elem_ty),
                                    Mutability::Immutable,
                                )));
                            }
                            _ => {}
                        }
                    }
                    if self.is_btree_map_def(*def_id) && substs.len() == 2 {
                        let key_ty = self.shallow_resolve(substs[0].clone());
                        let value_ty = self.shallow_resolve(substs[1].clone());
                        match method_str {
                            "get" if args.len() == 1 => {
                                if let Some(ty) = self.option_of(TyKind::Ref(
                                    Box::new(value_ty),
                                    Mutability::Immutable,
                                )) {
                                    return ty;
                                }
                                return self.fresh_infer(InferKind::General);
                            }
                            "get_mut" if args.len() == 1 => {
                                if let Some(ty) =
                                    self.option_of(TyKind::Ref(Box::new(value_ty), Mutability::Mut))
                                {
                                    return ty;
                                }
                                return self.fresh_infer(InferKind::General);
                            }
                            "contains_key" if args.len() == 1 => return TyKind::Bool,
                            "insert" if args.len() == 2 => {
                                let val_ty = self.get_expr_ty_cached(&args[1]);
                                self.unify(&value_ty, &val_ty, args[1].span);
                                return self
                                    .option_of(value_ty)
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                            "remove" if args.len() == 1 => {
                                return self
                                    .option_of(value_ty)
                                    .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                            }
                            "iter" if args.is_empty() => {
                                return TyKind::Slice(Box::new(TyKind::Tuple(vec![
                                    TyKind::Ref(Box::new(key_ty), Mutability::Immutable),
                                    TyKind::Ref(Box::new(value_ty), Mutability::Immutable),
                                ])));
                            }
                            _ => {}
                        }
                    }
                    if self.is_result_def(*def_id) && substs.len() == 2 {
                        match method_str {
                            "is_ok" | "is_err" if args.is_empty() => return TyKind::Bool,
                            "ok" if args.is_empty() => {
                                if let Some(ty) = self.option_of(substs[0].clone()) {
                                    return ty;
                                }
                                return self.fresh_infer(InferKind::General);
                            }
                            "err" if args.is_empty() => {
                                if let Some(ty) = self.option_of(substs[1].clone()) {
                                    return ty;
                                }
                                return self.fresh_infer(InferKind::General);
                            }
                            "unwrap" if args.is_empty() => return substs[0].clone(),
                            "expect" if args.len() == 1 => return substs[0].clone(),
                            "unwrap_or" if args.len() == 1 => {
                                let default_ty = self.get_expr_ty_cached(&args[0]);
                                self.unify(&substs[0], &default_ty, args[0].span);
                                return substs[0].clone();
                            }
                            "map" if args.len() == 1 => {
                                let mapper_ty = self.get_expr_ty_cached(&args[0]);
                                if let Some(mapped_ty) = self.callable_map_output_ty(
                                    &substs[0],
                                    &mapper_ty,
                                    args[0].span,
                                ) {
                                    return self
                                        .result_of2(mapped_ty, substs[1].clone())
                                        .unwrap_or_else(|| self.fresh_infer(InferKind::General));
                                }
                            }
                            _ => {}
                        }
                    }
                }

                // Handle dyn Trait method calls
                if let TyKind::DynTrait(trait_def_id) = &inner_ty {
                    if let Some(methods) = self.trait_methods.get(trait_def_id).cloned() {
                        if let Some((_, method_def_id)) =
                            methods.iter().find(|(n, _)| *n == *method_name)
                        {
                            if let Some((param_tys, ret_ty)) =
                                self.fn_sigs.get(method_def_id).cloned()
                            {
                                let param_tys = param_tys
                                    .iter()
                                    .map(|ty| {
                                        self.substitute_trait_self(ty, *trait_def_id, &inner_ty)
                                    })
                                    .collect::<Vec<_>>();
                                let ret_ty =
                                    self.substitute_trait_self(&ret_ty, *trait_def_id, &inner_ty);
                                let user_params = if !param_tys.is_empty() {
                                    &param_tys[1..]
                                } else {
                                    &param_tys[..]
                                };
                                if args.len() != user_params.len() {
                                    self.error(
                                        expr.span,
                                        &format!(
                                "wrong number of arguments for method {}: expected {}, found {}",
                                        self.interner.resolve(*method_name),
                                        user_params.len(),
                                        args.len(),
                                    ),
                                    );
                                }
                                return ret_ty;
                            }
                        }
                    }
                }

                // Handle method calls on generic type params via trait bounds
                if let TyKind::Param(param_idx) = &inner_ty {
                    // Look through trait bounds for this param
                    if let Some(bounds) = self.current_generic_bounds.get(param_idx).cloned() {
                        let mut arity_mismatch: Option<usize> = None;
                        for trait_def_id in &bounds {
                            if let Some(methods) = self.trait_methods.get(trait_def_id).cloned() {
                                if let Some((_, method_def_id)) =
                                    methods.iter().find(|(n, _)| *n == *method_name)
                                {
                                    if let Some((param_tys, ret_ty)) =
                                        self.instantiate_fn_sig(*method_def_id)
                                    {
                                        if !param_tys.first().is_some_and(|ty| {
                                            self.is_trait_self_receiver_ty(ty, *trait_def_id)
                                        }) {
                                            continue;
                                        }
                                        let param_tys = param_tys
                                            .iter()
                                            .map(|ty| {
                                                self.substitute_trait_self(
                                                    ty,
                                                    *trait_def_id,
                                                    &inner_ty,
                                                )
                                            })
                                            .collect::<Vec<_>>();
                                        let ret_ty = self.substitute_trait_self(
                                            &ret_ty,
                                            *trait_def_id,
                                            &inner_ty,
                                        );
                                        let user_params = if !param_tys.is_empty() {
                                            &param_tys[1..]
                                        } else {
                                            &param_tys[..]
                                        };
                                        if args.len() != user_params.len() {
                                            arity_mismatch = Some(user_params.len());
                                            continue;
                                        }
                                        for (arg, pty) in args.iter().zip(user_params.iter()) {
                                            let aty = self.get_expr_ty_cached(arg);
                                            self.unify(pty, &aty, arg.span);
                                        }
                                        return ret_ty;
                                    }
                                }
                            }
                        }
                        if let Some(expected) = arity_mismatch {
                            self.error(
                                expr.span,
                                &format!(
                                "wrong number of arguments for method {}: expected {}, found {}",
                                self.interner.resolve(*method_name),
                                expected,
                                args.len(),
                            ),
                            );
                            return self.fresh_infer(InferKind::General);
                        }
                    }
                }

                if let TyKind::Adt(def_id, _) = &inner_ty {
                    if let Some(methods) = self.impl_methods_by_type.get(def_id).cloned() {
                        let mut fallback: Option<(DefId, Vec<TyKind>, TyKind, Vec<TyKind>)> = None;
                        for (_, method_def_id) in methods.iter().filter(|(n, _)| *n == *method_name)
                        {
                            let impl_substs = self
                                .fn_sigs
                                .get(method_def_id)
                                .and_then(|(params, _)| params.first())
                                .and_then(|self_param_ty| {
                                    self.infer_receiver_substs(self_param_ty, &base_ty).or_else(
                                        || self.infer_receiver_substs(self_param_ty, &inner_ty),
                                    )
                                });
                            if let Some((param_tys, ret_ty, substs)) =
                                self.method_sig_for_call(*method_def_id, impl_substs)
                            {
                                let user_params = if !param_tys.is_empty() {
                                    &param_tys[1..]
                                } else {
                                    &param_tys[..]
                                };
                                if fallback.is_none() {
                                    fallback = Some((
                                        *method_def_id,
                                        param_tys.clone(),
                                        ret_ty.clone(),
                                        substs.clone(),
                                    ));
                                }
                                if args.len() == user_params.len()
                                    && args.iter().zip(user_params.iter()).all(|(arg, pty)| {
                                        let aty = self.get_expr_ty_cached(arg);
                                        self.ty_matches_for_candidate(pty, &aty)
                                    })
                                {
                                    for (arg, pty) in args.iter().zip(user_params.iter()) {
                                        let aty = self.get_expr_ty_cached(arg);
                                        self.unify(pty, &aty, arg.span);
                                    }
                                    self.note_call_substs(expr.id, *method_def_id, substs);
                                    return ret_ty;
                                }
                            }
                        }
                        if let Some((method_def_id, param_tys, ret_ty, substs)) = fallback {
                            self.note_call_substs(expr.id, method_def_id, substs);
                            let user_params = if !param_tys.is_empty() {
                                &param_tys[1..]
                            } else {
                                &param_tys[..]
                            };
                            if args.len() != user_params.len() {
                                self.error(expr.span, &format!(
                                    "wrong number of arguments for method {}: expected {}, found {}",
                                    self.interner.resolve(*method_name),
                                    user_params.len(),
                                    args.len(),
                                ));
                            } else {
                                for (arg, pty) in args.iter().zip(user_params.iter()) {
                                    let aty = self.get_expr_ty_cached(arg);
                                    self.unify(pty, &aty, arg.span);
                                }
                            }
                            return ret_ty;
                        }
                    }

                    // Find the type name for this DefId, skipping "Self" alias
                    let type_name = self
                        .type_name_to_def
                        .iter()
                        .find(|(sym, &did)| {
                            did == *def_id && self.interner.resolve(**sym) != "Self"
                        })
                        .map(|(sym, _)| *sym);

                    if let Some(type_name) = type_name {
                        // Look up impl methods
                        if let Some(methods) = self.resolve.impl_methods.get(&type_name) {
                            if let Some((_, method_def_id)) =
                                methods.iter().find(|(n, _)| *n == *method_name)
                            {
                                let method_def_id = *method_def_id;
                                let impl_substs = self
                                    .fn_sigs
                                    .get(&method_def_id)
                                    .and_then(|(params, _)| params.first())
                                    .and_then(|self_param_ty| {
                                        self.infer_receiver_substs(self_param_ty, &base_ty).or_else(
                                            || self.infer_receiver_substs(self_param_ty, &inner_ty),
                                        )
                                    });
                                if let Some((param_tys, ret_ty, substs)) =
                                    self.method_sig_for_call(method_def_id, impl_substs)
                                {
                                    self.note_call_substs(expr.id, method_def_id, substs);
                                    // Check argument types (skip &self parameter)
                                    let user_params = if !param_tys.is_empty() {
                                        &param_tys[1..]
                                    } else {
                                        &param_tys[..]
                                    };
                                    if args.len() != user_params.len() {
                                        self.error(expr.span, &format!(
                                            "wrong number of arguments for method {}: expected {}, found {}",
                                            self.interner.resolve(*method_name),
                                            user_params.len(),
                                            args.len(),
                                        ));
                                    } else {
                                        for (arg, pty) in args.iter().zip(user_params.iter()) {
                                            let aty = self.get_expr_ty_cached(arg);
                                            self.unify(pty, &aty, arg.span);
                                        }
                                    }
                                    return ret_ty;
                                }
                            }
                        }
                    }
                }

                let by_receiver = self
                    .resolve_impl_method_by_receiver(*method_name, &base_ty, &inner_ty)
                    .or_else(|| self.trait_method_of_plain_type(*method_name, &inner_ty));
                if let Some((param_tys, ret_ty, substs, method_def_id)) =
                    by_receiver.and_then(|(method_def_id, impl_substs)| {
                        let (params, ret, substs) =
                            self.method_sig_for_call(method_def_id, Some(impl_substs))?;
                        Some((params, ret, substs, method_def_id))
                    })
                {
                    self.note_call_substs(expr.id, method_def_id, substs);
                    let user_params = if !param_tys.is_empty() {
                        &param_tys[1..]
                    } else {
                        &param_tys[..]
                    };
                    if args.len() != user_params.len() {
                        self.error(
                            expr.span,
                            &format!(
                                "wrong number of arguments for method {}: expected {}, found {}",
                                self.interner.resolve(*method_name),
                                user_params.len(),
                                args.len(),
                            ),
                        );
                    } else {
                        for (arg, pty) in args.iter().zip(user_params.iter()) {
                            let aty = self.get_expr_ty_cached(arg);
                            self.unify(pty, &aty, arg.span);
                        }
                    }
                    return ret_ty;
                }

                self.fresh_infer(InferKind::General)
            }

            HirExprKind::Closure(params, ret_ty, body, _) => {
                // Allocate a synthetic DefId for this closure
                let closure_def_id = DefId(self.next_closure_def_id);
                self.next_closure_def_id += 1;
                self.closure_defs.insert(expr.id, closure_def_id);

                // Resolve parameter types from annotations
                let param_tys: Vec<TyKind> = params
                    .iter()
                    .map(|p| {
                        let ty = self.hir_ty_to_ty(&p.ty);
                        // Register param binding in local_types
                        if let HirPattern::Ident(hir_id, _, _, _, _) = &p.pat {
                            if let Some(&def_id) = self.resolve.resolutions.get(hir_id) {
                                self.local_types.insert(def_id, ty.clone());
                            }
                        }
                        ty
                    })
                    .collect();

                let ret = self.check_closure_body_return(ret_ty.as_deref(), None, body, expr.span);

                // Register fn signature for this closure
                self.fn_sigs.insert(closure_def_id, (param_tys, ret));

                TyKind::FnDef(closure_def_id, vec![])
            }

            HirExprKind::ArrayRepeat(val, count) => {
                let vty = self.check_expr(val);
                self.check_expr(count);
                let n = self.array_len(count);
                TyKind::Array(Box::new(vty), n)
            }

            HirExprKind::Range(a, b, _) => {
                if let Some(a) = a {
                    self.check_expr(a);
                }
                if let Some(b) = b {
                    self.check_expr(b);
                }
                self.fresh_infer(InferKind::General)
            }

            HirExprKind::Try(inner) => {
                self.check_expr(inner);
                self.fresh_infer(InferKind::General)
            }

            HirExprKind::For(pat, iter, body, _) => {
                let iter_ty = self.check_expr(iter);
                let elem_ty = match &iter.kind {
                    HirExprKind::Range(start, _end, _) => {
                        if let Some(s) = start {
                            self.get_expr_ty_cached(s)
                        } else {
                            TyKind::Int(IntTy::I64)
                        }
                    }
                    _ => self.iterable_elem_ty(iter, iter_ty),
                };
                self.bind_pattern(pat, elem_ty);
                self.loop_break_tys.push(Vec::new());
                self.check_block(body);
                self.loop_break_tys.pop();
                TyKind::Unit
            }

            HirExprKind::InlineAsm(asm) => {
                for op in &asm.operands {
                    match op {
                        crate::hir::HirAsmOperand::In { expr, .. } => {
                            self.check_expr(expr);
                        }
                        crate::hir::HirAsmOperand::Out { expr, .. } => {
                            if let Some(e) = expr {
                                self.check_expr(e);
                            }
                        }
                        crate::hir::HirAsmOperand::InOut { expr, out_expr, .. } => {
                            self.check_expr(expr);
                            if let Some(out_expr) = out_expr {
                                self.check_expr(out_expr);
                            }
                        }
                    }
                }
                TyKind::Unit
            }
        }
    }

    fn std_slice_iter_ty(&self, path: &str, segment: &HirPathSegment) -> Option<TyKind> {
        let expanded = self.expanded_type_path(path);
        let mutability = match expanded.as_str() {
            "core::slice::Iter" | "alloc::slice::Iter" | "std::slice::Iter" | "slice::Iter" => {
                Mutability::Immutable
            }
            "core::slice::IterMut"
            | "alloc::slice::IterMut"
            | "std::slice::IterMut"
            | "slice::IterMut" => Mutability::Mut,
            _ => return None,
        };
        let elem_ty = self
            .type_args_from_segment(segment)
            .into_iter()
            .last()
            .unwrap_or_else(|| TyKind::Error);
        Some(TyKind::Slice(Box::new(TyKind::Ref(
            Box::new(elem_ty),
            mutability,
        ))))
    }

    fn bind_closure_param(&mut self, param: &HirParam, expected_ty: TyKind) {
        if !matches!(param.ty, HirTy::Infer(_)) {
            let annotated_ty = self.hir_ty_to_ty(&param.ty);
            self.unify(&expected_ty, &annotated_ty, param.span);
        }
        if let HirPattern::Ident(hir_id, _, _, _, _) = &param.pat {
            if let Some(&def_id) = self.resolve.resolutions.get(&hir_id) {
                self.local_types.insert(def_id, expected_ty);
            }
        } else {
            self.bind_pattern(&param.pat, expected_ty);
        }
    }

    fn check_closure_body_return(
        &mut self,
        annotated_ret_ty: Option<&HirTy>,
        expected_ret_ty: Option<TyKind>,
        body: &HirExpr,
        span: Span,
    ) -> TyKind {
        let has_known_ret = annotated_ret_ty.is_some() || expected_ret_ty.is_some();
        let target_ret = match annotated_ret_ty {
            Some(ty) => {
                let annotated = self.hir_ty_to_ty(ty);
                if let Some(expected) = expected_ret_ty {
                    self.unify(&expected, &annotated, span);
                }
                annotated
            }
            None => expected_ret_ty.unwrap_or_else(|| self.fresh_infer(InferKind::General)),
        };

        let old_ret = self.current_fn_ret.replace(target_ret.clone());
        let body_ty = self.check_expr(body);
        self.current_fn_ret = old_ret;

        if body_ty != TyKind::Never {
            self.unify(&target_ret, &body_ty, body.span);
        }

        let resolved = self.shallow_resolve(target_ret);
        if body_ty == TyKind::Never && !has_known_ret && Self::is_deferred_ty(&resolved) {
            TyKind::Never
        } else {
            resolved
        }
    }
}
