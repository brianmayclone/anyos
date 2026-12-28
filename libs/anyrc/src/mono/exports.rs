//! Build instances of public functions whose single type argument implements
//! a local trait on a primitive type. Their symbols travel with the object,
//! so callers need neither the private implementation nor its source text.
use super::*;
use crate::ast::Visibility;

pub(super) fn candidates(def: &HirFnDef, types: &TypeckResult, names: &Interner) -> Vec<TyKind> {
    let [HirGenericParam::Type(_, bounds, ..)] = def.generics.params.as_slice() else {
        return vec![];
    };
    let [bound] = bounds.as_slice() else {
        return vec![];
    };
    if def.vis != Visibility::Public || bound.path.segments.len() != 1 {
        return vec![];
    }
    let wanted = bound.path.segments[0].ident;
    let mut traits = types.trait_names.iter().filter(|(_, n)| **n == wanted);
    let Some((&id, _)) = traits.next() else {
        return vec![];
    };
    if traits.next().is_some() {
        return vec![];
    }
    let mut candidates = Vec::new();
    for ((name, trait_id), _) in types.trait_impls.iter() {
        if *trait_id != id {
            continue;
        }
        if let Some(ty) = types.impl_self_ty_by_method.values().find(|ty| {
            matches!(
                ty,
                TyKind::Int(_) | TyKind::Uint(_) | TyKind::Bool | TyKind::Char | TyKind::Float(_)
            ) && ty_to_mangled(ty) == names.resolve(*name)
        }) {
            candidates.push(ty.clone());
        }
    }
    candidates.sort_by_key(ty_to_mangled);
    candidates
}

pub(super) fn name(base: &str, ty: &TyKind) -> String {
    format!("{}$instance${}", base, ty_to_mangled(ty))
}
