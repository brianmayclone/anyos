//! Parameters of types and constants, and what stands in their place.
use anyos_std::collections::HashMap;
use crate::ast::Mutability;
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use super::{TyKind, TypeChecker};

impl<'a> TypeChecker<'a> {
    pub(super) fn push_generic_scope(
        &mut self,
        params: &[HirGenericParam],
    ) -> (
        HashMap<Symbol, u32>,
        HashMap<Symbol, u32>,
        HashMap<u32, Vec<DefId>>,
        HashMap<(u32, DefId, Symbol), TyKind>,
        usize,
    ) {
        let old_generics = self.current_generic_params.clone();
        let old_const_generics = self.current_const_generic_params.clone();
        let old_bounds = self.current_generic_bounds.clone();
        let old_assoc_bindings = self.current_generic_assoc_bindings.clone();
        let next_type_idx = self
            .current_generic_params
            .values()
            .copied()
            .max()
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let next_const_idx = self
            .current_const_generic_params
            .values()
            .copied()
            .max()
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let mut next_idx = next_type_idx.max(next_const_idx);
        let mut added = 0usize;
        for gp in params {
            match gp {
                HirGenericParam::Type(name, bounds, _, _) => {
                    self.current_generic_params.insert(*name, next_idx);
                    let mut bound_def_ids = Vec::new();
                    for bound in bounds {
                        if let Some(trait_def_id) = self.resolve_trait_bound_def(&bound.path) {
                            bound_def_ids.push(trait_def_id);
                            for (assoc_name, assoc_ty) in
                                self.trait_bound_assoc_bindings(&bound.path)
                            {
                                self.current_generic_assoc_bindings
                                    .insert((next_idx, trait_def_id, assoc_name), assoc_ty);
                            }
                        }
                    }
                    if !bound_def_ids.is_empty() {
                        self.current_generic_bounds.insert(next_idx, bound_def_ids);
                    }
                    next_idx += 1;
                    added += 1;
                }
                HirGenericParam::Const(name, _, _) => {
                    self.current_const_generic_params.insert(*name, next_idx);
                    next_idx += 1;
                }
                HirGenericParam::Lifetime(_, _, _) => {}
            }
        }
        self.note_function_bounds(params);
        (
            old_generics,
            old_const_generics,
            old_bounds,
            old_assoc_bindings,
            added,
        )
    }

    pub(super) fn pop_generic_scope(
        &mut self,
        old_generics: HashMap<Symbol, u32>,
        old_const_generics: HashMap<Symbol, u32>,
        old_bounds: HashMap<u32, Vec<DefId>>,
        old_assoc_bindings: HashMap<(u32, DefId, Symbol), TyKind>,
    ) {
        let gone: Vec<u32> = self
            .current_fn_bounds
            .keys()
            .copied()
            .filter(|index| !old_generics.values().any(|known| known == index))
            .collect();
        for index in gone {
            self.current_fn_bounds.remove(&index);
        }
        self.current_generic_params = old_generics;
        self.current_const_generic_params = old_const_generics;
        self.current_generic_bounds = old_bounds;
        self.current_generic_assoc_bindings = old_assoc_bindings;
    }

    fn trait_bound_assoc_bindings(&self, path: &HirPath) -> Vec<(Symbol, TyKind)> {
        let Some(segment) = path.segments.last() else {
            return Vec::new();
        };
        let Some(args) = &segment.args else {
            return Vec::new();
        };
        args.args
            .iter()
            .filter_map(|arg| match arg {
                HirGenericArg::AssocTypeBinding(name, ty) => Some((*name, self.hir_ty_to_ty(ty))),
                _ => None,
            })
            .collect()
    }

    pub(super) fn collect_param_substs(
        &self,
        template: &TyKind,
        actual: &TyKind,
        substs: &mut Vec<Option<TyKind>>,
    ) {
        match (template, actual) {
            (TyKind::Param(idx), actual) => {
                let idx = *idx as usize;
                if substs.len() <= idx {
                    substs.resize(idx + 1, None);
                }
                if substs[idx].is_none() {
                    substs[idx] = Some(actual.clone());
                }
            }
            (TyKind::Ref(t_inner, t_mut), TyKind::Ref(a_inner, a_mut))
                if *t_mut == Mutability::Immutable || t_mut == a_mut =>
            {
                self.collect_param_substs(t_inner, a_inner, substs);
            }
            (TyKind::Ref(t_inner, _), actual) => {
                self.collect_param_substs(t_inner, actual, substs);
            }
            (TyKind::RawPtr(t_inner, t_mut), TyKind::RawPtr(a_inner, a_mut)) if t_mut == a_mut => {
                self.collect_param_substs(t_inner, a_inner, substs);
            }
            (TyKind::Adt(t_def, t_args), TyKind::Adt(a_def, a_args))
                if t_def == a_def && t_args.len() == a_args.len() =>
            {
                for (t_arg, a_arg) in t_args.iter().zip(a_args.iter()) {
                    self.collect_param_substs(t_arg, a_arg, substs);
                }
            }
            (TyKind::Tuple(t_tys), TyKind::Tuple(a_tys)) if t_tys.len() == a_tys.len() => {
                for (t_ty, a_ty) in t_tys.iter().zip(a_tys.iter()) {
                    self.collect_param_substs(t_ty, a_ty, substs);
                }
            }
            (TyKind::Array(t_inner, t_len), TyKind::Array(a_inner, a_len))
                if t_len == a_len
                    || Self::const_len_param_idx(*t_len).is_some()
                    || Self::const_len_param_idx(*a_len).is_some() =>
            {
                self.collect_param_substs(t_inner, a_inner, substs);
            }
            (TyKind::Slice(t_inner), TyKind::Slice(a_inner)) => {
                self.collect_param_substs(t_inner, a_inner, substs);
            }
            _ => {}
        }
    }

    pub(super) fn infer_receiver_substs(&self, template: &TyKind, actual: &TyKind) -> Option<Vec<TyKind>> {
        let mut substs = Vec::new();
        self.collect_param_substs(template, actual, &mut substs);
        if substs.iter().all(Option::is_none) {
            return None;
        }
        Some(
            substs
                .into_iter()
                .map(|ty| ty.unwrap_or(TyKind::Error))
                .collect(),
        )
    }

    /// Replace TyKind::Param(i) with the corresponding type from `substs`
    pub(super) fn substitute_params(&self, ty: &TyKind, substs: &[TyKind]) -> TyKind {
        match ty {
            TyKind::Param(idx) => {
                if (*idx as usize) < substs.len() {
                    substs[*idx as usize].clone()
                } else {
                    ty.clone()
                }
            }
            TyKind::Ref(inner, m) => {
                TyKind::Ref(Box::new(self.substitute_params(inner, substs)), *m)
            }
            TyKind::RawPtr(inner, m) => {
                TyKind::RawPtr(Box::new(self.substitute_params(inner, substs)), *m)
            }
            TyKind::Tuple(tys) => TyKind::Tuple(
                tys.iter()
                    .map(|t| self.substitute_params(t, substs))
                    .collect(),
            ),
            TyKind::Array(inner, n) => {
                TyKind::Array(Box::new(self.substitute_params(inner, substs)), *n)
            }
            TyKind::Slice(inner) => TyKind::Slice(Box::new(self.substitute_params(inner, substs))),
            TyKind::FnDef(def_id, fn_substs) => TyKind::FnDef(
                *def_id,
                fn_substs
                    .iter()
                    .map(|t| self.substitute_params(t, substs))
                    .collect(),
            ),
            TyKind::FnPtr(params, ret) => TyKind::FnPtr(
                params
                    .iter()
                    .map(|t| self.substitute_params(t, substs))
                    .collect(),
                Box::new(self.substitute_params(ret, substs)),
            ),
            TyKind::Adt(def_id, adt_substs) => TyKind::Adt(
                *def_id,
                adt_substs
                    .iter()
                    .map(|t| self.substitute_params(t, substs))
                    .collect(),
            ),
            TyKind::Projection(self_ty, trait_def_id, assoc_name) => TyKind::Projection(
                Box::new(self.substitute_params(self_ty, substs)),
                *trait_def_id,
                *assoc_name,
            ),
            _ => ty.clone(),
        }
    }

    pub(super) fn const_param_len(idx: u32) -> usize {
        usize::MAX - idx as usize
    }

    pub(super) fn const_len_param_idx(len: usize) -> Option<u32> {
        let idx = usize::MAX.wrapping_sub(len);
        (idx < 1024).then_some(idx as u32)
    }

    pub(super) fn substitute_const_params(&self, ty: &TyKind, substs: &HashMap<u32, usize>) -> TyKind {
        match ty {
            TyKind::Ref(inner, m) => {
                TyKind::Ref(Box::new(self.substitute_const_params(inner, substs)), *m)
            }
            TyKind::RawPtr(inner, m) => {
                TyKind::RawPtr(Box::new(self.substitute_const_params(inner, substs)), *m)
            }
            TyKind::Tuple(items) => TyKind::Tuple(
                items
                    .iter()
                    .map(|item| self.substitute_const_params(item, substs))
                    .collect(),
            ),
            TyKind::Array(inner, len) => {
                let len = Self::const_len_param_idx(*len)
                    .and_then(|idx| substs.get(&idx).copied())
                    .unwrap_or(*len);
                TyKind::Array(Box::new(self.substitute_const_params(inner, substs)), len)
            }
            TyKind::Slice(inner) => {
                TyKind::Slice(Box::new(self.substitute_const_params(inner, substs)))
            }
            TyKind::FnDef(def_id, fn_substs) => TyKind::FnDef(
                *def_id,
                fn_substs
                    .iter()
                    .map(|ty| self.substitute_const_params(ty, substs))
                    .collect(),
            ),
            TyKind::FnPtr(params, ret) => TyKind::FnPtr(
                params
                    .iter()
                    .map(|ty| self.substitute_const_params(ty, substs))
                    .collect(),
                Box::new(self.substitute_const_params(ret, substs)),
            ),
            TyKind::Adt(def_id, adt_substs) => TyKind::Adt(
                *def_id,
                adt_substs
                    .iter()
                    .map(|ty| self.substitute_const_params(ty, substs))
                    .collect(),
            ),
            TyKind::Projection(self_ty, trait_def_id, assoc_name) => TyKind::Projection(
                Box::new(self.substitute_const_params(self_ty, substs)),
                *trait_def_id,
                *assoc_name,
            ),
            _ => ty.clone(),
        }
    }

    pub(super) fn explicit_const_arg_substs_for_path(
        &self,
        def_id: DefId,
        path: &HirPath,
    ) -> HashMap<u32, usize> {
        let mut substs = HashMap::new();
        let Some(indices) = self.generic_fn_const_param_indices.get(&def_id) else {
            return substs;
        };
        let Some(segment) = path.segments.last() else {
            return substs;
        };
        let Some(args) = &segment.args else {
            return substs;
        };
        let mut const_values = args.args.iter().filter_map(|arg| {
            if let HirGenericArg::Const(expr) = arg {
                Some(self.array_len(expr))
            } else {
                None
            }
        });
        for idx in indices {
            if let Some(value) = const_values.next() {
                substs.insert(*idx, value);
            }
        }
        substs
    }
}
