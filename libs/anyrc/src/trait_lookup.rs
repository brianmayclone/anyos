//! Finds what a trait gives to a type: its methods and its constants.
//!
//! The type checker knows only the bounds of a type parameter. Which function
//! or value is meant is decided here, once the real type is known.
use crate::hir::DefId;
use crate::intern::Symbol;
use crate::prelude::*;
use crate::typeck::{TyKind, TypeckResult};

/// Replaces every type parameter by the type of this instance.
pub fn subst_ty(ty: &TyKind, substs: &[TyKind]) -> TyKind {
    if substs.is_empty() {
        return ty.clone();
    }
    let inner = |ty: &TyKind| Box::new(subst_ty(ty, substs));
    let all = |tys: &[TyKind]| tys.iter().map(|ty| subst_ty(ty, substs)).collect::<Vec<_>>();
    match ty {
        TyKind::Param(idx) => substs.get(*idx as usize).unwrap_or(ty).clone(),
        TyKind::Ref(to, m) => TyKind::Ref(inner(to), *m),
        TyKind::RawPtr(to, m) => TyKind::RawPtr(inner(to), *m),
        TyKind::Tuple(tys) => TyKind::Tuple(all(tys)),
        TyKind::Array(of, n) => TyKind::Array(inner(of), *n),
        TyKind::Slice(of) => TyKind::Slice(inner(of)),
        TyKind::Adt(id, tys) => TyKind::Adt(*id, all(tys)),
        TyKind::FnDef(id, tys) => TyKind::FnDef(*id, all(tys)),
        TyKind::FnPtr(params, ret) => TyKind::FnPtr(all(params), inner(ret)),
        TyKind::Projection(of, id, name) => TyKind::Projection(inner(of), *id, *name),
        _ => ty.clone(),
    }
}

/// Whether nothing in this type is still open.
pub fn is_concrete(ty: &TyKind) -> bool {
    match ty {
        TyKind::Param(_) | TyKind::Infer(_) | TyKind::Error | TyKind::Projection(..) => false,
        TyKind::Ref(inner, _)
        | TyKind::RawPtr(inner, _)
        | TyKind::Array(inner, _)
        | TyKind::Slice(inner) => is_concrete(inner),
        TyKind::Tuple(tys) | TyKind::Adt(_, tys) | TyKind::FnDef(_, tys) => tys.iter().all(is_concrete),
        TyKind::FnPtr(params, ret) => params.iter().all(is_concrete) && is_concrete(ret),
        _ => true,
    }
}

impl TypeckResult {
    /// A type inside of an instance: with the real types of its parameters,
    /// and `T::Name` as the type that this name stands for.
    pub fn instance_ty(&self, ty: &TyKind, substs: &[TyKind]) -> TyKind {
        self.with_named_types(subst_ty(ty, substs))
    }

    fn with_named_types(&self, ty: TyKind) -> TyKind {
        let all = |tys: Vec<TyKind>| tys.into_iter().map(|ty| self.with_named_types(ty)).collect::<Vec<_>>();
        let inner = |ty: Box<TyKind>| Box::new(self.with_named_types(*ty));
        match ty {
            TyKind::Projection(of, id, name) => {
                let of = inner(of);
                let known = self.named_types.iter().find(|(owner, known, _)| *known == name && *owner == *of);
                match known {
                    Some((_, _, meaning)) => meaning.clone(),
                    None => TyKind::Projection(of, id, name),
                }
            }
            TyKind::Ref(to, m) => TyKind::Ref(inner(to), m),
            TyKind::RawPtr(to, m) => TyKind::RawPtr(inner(to), m),
            TyKind::Array(of, n) => TyKind::Array(inner(of), n),
            TyKind::Slice(of) => TyKind::Slice(inner(of)),
            TyKind::Tuple(tys) => TyKind::Tuple(all(tys)),
            TyKind::Adt(id, tys) => TyKind::Adt(id, all(tys)),
            TyKind::FnDef(id, tys) => TyKind::FnDef(id, all(tys)),
            TyKind::FnPtr(params, result) => TyKind::FnPtr(all(params), inner(result)),
            other => other,
        }
    }

    /// The function that an `impl Trait for owner` has under this name.
    pub fn trait_method_of(&self, owner: &TyKind, name: Symbol) -> Option<DefId> {
        // Several traits may fit; the first one written wins, every time.
        self.trait_impls
            .values()
            .flatten()
            .filter(|(method, id)| {
                *method == name
                    && self.impl_self_ty_by_method.get(id).is_some_and(|ty| match (ty, owner) {
                        (TyKind::Adt(a, _), TyKind::Adt(b, _)) => a == b,
                        _ => ty == owner,
                    })
            })
            .map(|(_, id)| *id)
            .min_by_key(|id| id.0)
    }
}
