//! Builds a function with type parameters once for every set of types that the
//! program calls it with.
//!
//! Every call carries its function and its types (`TyKind::FnDef`). Starting
//! from the finished bodies, each new pair is built, and the calls inside it
//! are followed in turn.
mod exports;
use crate::hir::*;
use crate::intern::{Interner, Symbol};
use crate::mir::*;
use crate::mir_build::MirBuilder;
use crate::prelude::*;
use crate::resolve::ResolveResult;
use crate::trait_lookup::is_concrete;
use crate::typeck::{FloatTy, IntTy, TyKind, TypeckResult, UintTy};
use anyos_std::collections::HashMap;

/// Deeper nesting means that the types grow with every call.
const MAX_INSTANCES: usize = 20_000;

fn mangle_name(base: &str, substs: &[TyKind]) -> String {
    let mut name = base.to_string();
    for ty in substs {
        name.push_str("__");
        name.push_str(&ty_to_mangled(ty));
    }
    name
}

fn ty_to_mangled(ty: &TyKind) -> String {
    let list = |tys: &[TyKind]| tys.iter().map(ty_to_mangled).collect::<Vec<_>>().join("_");
    match ty {
        TyKind::Bool => "bool".to_string(),
        TyKind::Char => "char".to_string(),
        TyKind::Str => "str".to_string(),
        TyKind::Never => "never".to_string(),
        TyKind::Int(IntTy::I8) => "i8".to_string(),
        TyKind::Int(IntTy::I16) => "i16".to_string(),
        TyKind::Int(IntTy::I32) => "i32".to_string(),
        TyKind::Int(IntTy::I64) => "i64".to_string(),
        TyKind::Int(IntTy::I128) => "i128".to_string(),
        TyKind::Int(IntTy::Isize) => "isize".to_string(),
        TyKind::Uint(UintTy::U8) => "u8".to_string(),
        TyKind::Uint(UintTy::U16) => "u16".to_string(),
        TyKind::Uint(UintTy::U32) => "u32".to_string(),
        TyKind::Uint(UintTy::U64) => "u64".to_string(),
        TyKind::Uint(UintTy::U128) => "u128".to_string(),
        TyKind::Uint(UintTy::Usize) => "usize".to_string(),
        TyKind::Float(FloatTy::F32) => "f32".to_string(),
        TyKind::Float(FloatTy::F64) => "f64".to_string(),
        TyKind::Unit => "unit".to_string(),
        TyKind::Adt(id, tys) if tys.is_empty() => format!("adt{}", id.0),
        TyKind::Adt(id, tys) => format!("adt{}_of{}_{}", id.0, tys.len(), list(tys)),
        TyKind::Ref(inner, crate::ast::Mutability::Mut) => format!("mut_{}", ty_to_mangled(inner)),
        TyKind::Ref(inner, _) => format!("ref_{}", ty_to_mangled(inner)),
        TyKind::RawPtr(inner, crate::ast::Mutability::Mut) => format!("ptrmut_{}", ty_to_mangled(inner)),
        TyKind::RawPtr(inner, _) => format!("ptr_{}", ty_to_mangled(inner)),
        TyKind::Array(inner, len) => format!("array{}_{}", len, ty_to_mangled(inner)),
        TyKind::Slice(inner) => format!("slice_{}", ty_to_mangled(inner)),
        TyKind::Tuple(tys) => format!("tuple{}_{}", tys.len(), list(tys)),
        TyKind::FnDef(id, tys) => format!("fn{}_of{}_{}", id.0, tys.len(), list(tys)),
        TyKind::FnPtr(params, ret) => {
            format!("fnptr{}_{}_{}", params.len(), list(params), ty_to_mangled(ret))
        }
        TyKind::DynTrait(id) => format!("dyn{}", id.0),
        TyKind::Projection(..) | TyKind::Param(_) | TyKind::Infer(_) | TyKind::Error => {
            "open".to_string()
        }
    }
}

/// Another package is known by its signatures only; `loop {}` stands for the
/// body that this compiler has not seen.
fn is_interface_only(func: &HirFnDef) -> bool {
    let Some(body) = &func.body else { return true };
    let only = match body.stmts.as_slice() {
        [HirStmt::Expr(only)] | [HirStmt::Semi(only, _)] => only,
        _ => return false,
    };
    matches!(&only.kind, HirExprKind::Loop(inner, _) if inner.stmts.is_empty())
}

pub fn monomorphize(
    mut bodies: Vec<MirBody>,
    typeck: &TypeckResult,
    interner: &mut Interner,
    hir: &HirCrate,
    resolve: &ResolveResult,
    library: bool,
    imported: &anyos_std::collections::HashSet<String>,
) -> Vec<MirBody> {
    if !library && imported.is_empty() && typeck.generic_call_substs.is_empty() {
        return bodies;
    }
    let mut defs = Vec::new();
    for item in &hir.items {
        MirBuilder::collect_fn_defs(item, &mut defs);
    }
    let defs: HashMap<DefId, &HirFnDef> = defs
        .into_iter()
        .filter(|func| !is_interface_only(func))
        .map(|func| (func.def_id, func))
        .collect();
    let fn_symbols = MirBuilder::collect_qualified_fn_symbols(interner, hir);
    let mut instances: HashMap<(DefId, Vec<TyKind>), Symbol> = HashMap::new();

    if library {
        let mut functions: Vec<_> = defs.values().copied().collect();
        functions.sort_by_key(|f| f.def_id.0);
        for def in functions {
            let Some(&base) = fn_symbols.get(&def.def_id) else { continue };
            for ty in exports::candidates(def, typeck, interner) {
                if instances.len() >= MAX_INSTANCES { break; }
                let name = exports::name(interner.resolve(base), &ty);
                let name = interner.intern(&name);
                let substs = vec![ty];
                bodies.extend(MirBuilder::build_fn(
                    interner, resolve, typeck, def, &fn_symbols, &substs, Some(name),
                ));
                instances.insert((def.def_id, substs), name);
            }
        }
    }

    // The bodies with open types stay as well: users in other packages can
    // only link to them, until packages carry what is needed to build more.
    let mut next = 0;
    while next < bodies.len() {
        let mut built = Vec::new();
        for block in &mut bodies[next].basic_blocks {
            let Terminator::Call { func: Operand::Constant(func), .. } = &mut block.terminator else {
                continue;
            };
            let (TyKind::FnDef(def_id, substs), ConstValue::FnItem(symbol)) =
                (&func.ty, &mut func.value)
            else {
                continue;
            };
            if substs.is_empty() || !substs.iter().all(is_concrete) {
                continue;
            }
            let Some(def) = defs.get(def_id) else {
                if let ([ty], Some(&base)) = (substs.as_slice(), fn_symbols.get(def_id)) {
                    let name = exports::name(interner.resolve(base), ty);
                    if imported.contains(&name) {
                        *symbol = interner.intern(&name);
                    }
                }
                continue;
            };
            let key = (*def_id, substs.clone());
            if let Some(known) = instances.get(&key) {
                *symbol = *known;
                continue;
            }
            if instances.len() == MAX_INSTANCES {
                continue;
            }
            let base = fn_symbols.get(def_id).copied().unwrap_or(def.name);
            let name = mangle_name(interner.resolve(base), substs);
            let name = interner.intern(&name);
            built.extend(MirBuilder::build_fn(
                interner,
                resolve,
                typeck,
                def,
                &fn_symbols,
                substs,
                Some(name),
            ));
            instances.insert(key, name);
            *symbol = name;
        }
        bodies.extend(built);
        next += 1;
    }
    bodies
}
