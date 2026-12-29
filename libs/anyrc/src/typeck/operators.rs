//! Operators, indexing, dereferencing and conversions that types implement.
use crate::ast::BinOp;
use crate::diagnostics::Span;
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use super::{
    DerefImpl, FromImpl, IndexImpl, InferKind, OperatorImpl, PartialEqImpl,
    SYNTH_ATOMIC_ORDERING_DEF_ID, SYNTH_CMP_ORDERING_DEF_ID, TyKind, TypeChecker, UintTy,
};

impl<'a> TypeChecker<'a> {
    pub(super) fn comparison_ordering_ty(&self) -> TyKind {
        let def_id = self
            .lookup_intrinsic_def_by_path("core::cmp::Ordering")
            .unwrap_or(SYNTH_CMP_ORDERING_DEF_ID);
        TyKind::Adt(def_id, vec![])
    }

    pub(super) fn atomic_ordering_ty(&self) -> TyKind {
        let def_id = self
            .lookup_intrinsic_def_by_path("core::sync::atomic::Ordering")
            .unwrap_or(SYNTH_ATOMIC_ORDERING_DEF_ID);
        TyKind::Adt(def_id, vec![])
    }

    pub(super) fn collect_index_impl(&mut self, ib: &HirImplBlock, trait_ref: &HirPath) {
        let Some(last) = trait_ref.segments.last() else {
            return;
        };
        if self.interner.resolve(last.ident) != "Index" {
            return;
        }
        let TyKind::Adt(self_def_id, _) = self.shallow_resolve(self.hir_ty_to_ty(&ib.self_ty))
        else {
            return;
        };
        let Some(args) = &last.args else {
            return;
        };
        let Some(HirGenericArg::Type(index_hir_ty)) = args.args.first() else {
            return;
        };
        let Some(output_sym) = self.interner.lookup("Output") else {
            return;
        };
        let Some(output_hir_ty) = ib.items.iter().find_map(|item| {
            if let HirItemKind::TypeAlias(ta) = &item.kind {
                if ta.name == output_sym {
                    return ta.ty.as_ref();
                }
            }
            None
        }) else {
            return;
        };
        let index_ty = self.hir_ty_to_ty(index_hir_ty);
        let output_ty = self.hir_ty_to_ty(output_hir_ty);
        self.index_impls.push(IndexImpl {
            self_def_id,
            index_ty,
            output_ty,
        });
    }

    pub(super) fn collect_deref_impl(&mut self, ib: &HirImplBlock, trait_ref: &HirPath) {
        let Some(last) = trait_ref.segments.last() else {
            return;
        };
        let trait_name = self.interner.resolve(last.ident);
        if trait_name != "Deref" && trait_name != "DerefMut" {
            return;
        }
        let Some(target_sym) = self.interner.lookup("Target") else {
            return;
        };
        let Some(target_hir_ty) = ib.items.iter().find_map(|item| {
            if let HirItemKind::TypeAlias(ta) = &item.kind {
                if ta.name == target_sym {
                    return ta.ty.as_ref();
                }
            }
            None
        }) else {
            return;
        };
        let self_ty = self.hir_ty_to_ty(&ib.self_ty);
        let target_ty = self.hir_ty_to_ty(target_hir_ty);
        self.deref_impls.push(DerefImpl { self_ty, target_ty });
    }

    pub(super) fn collect_operator_impl(&mut self, ib: &HirImplBlock, trait_ref: &HirPath) {
        let Some(last) = trait_ref.segments.last() else {
            return;
        };
        if let Some(ops) = self.comparison_trait_binops(last.ident) {
            let self_ty = self.hir_ty_to_ty(&ib.self_ty);
            let rhs_ty = last
                .args
                .as_ref()
                .and_then(|args| args.args.first())
                .and_then(|arg| match arg {
                    HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                    _ => None,
                })
                .unwrap_or_else(|| self_ty.clone());
            for op in ops {
                self.operator_impls.push(OperatorImpl {
                    op: *op,
                    self_ty: self_ty.clone(),
                    rhs_ty: rhs_ty.clone(),
                    output_ty: TyKind::Bool,
                });
            }
            return;
        }
        let Some(op) = self.operator_trait_to_binop(last.ident) else {
            return;
        };
        let Some(output_sym) = self.interner.lookup("Output") else {
            return;
        };
        let Some(output_hir_ty) = ib.items.iter().find_map(|item| {
            if let HirItemKind::TypeAlias(ta) = &item.kind {
                if ta.name == output_sym {
                    return ta.ty.as_ref();
                }
            }
            None
        }) else {
            return;
        };

        let self_ty = self.hir_ty_to_ty(&ib.self_ty);
        let rhs_ty = last
            .args
            .as_ref()
            .and_then(|args| args.args.first())
            .and_then(|arg| match arg {
                HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                _ => None,
            })
            .unwrap_or_else(|| self_ty.clone());
        let output_ty = self.hir_ty_to_ty(output_hir_ty);
        self.operator_impls.push(OperatorImpl {
            op,
            self_ty,
            rhs_ty,
            output_ty,
        });
    }

    pub(super) fn collect_from_impl(&mut self, trait_ref: &HirPath) {
        let Some(last) = trait_ref.segments.last() else {
            return;
        };
        if self.interner.resolve(last.ident) != "From" {
            return;
        }
        let Some(from_ty) = last
            .args
            .as_ref()
            .and_then(|args| args.args.first())
            .and_then(|arg| match arg {
                HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                _ => None,
            })
        else {
            return;
        };
        let Some(into_ty) = self.current_self_ty.clone() else {
            return;
        };
        self.from_impls.push(FromImpl { from_ty, into_ty });
    }

    pub(super) fn collect_partial_eq_impl(&mut self, trait_ref: &HirPath) {
        let Some(last) = trait_ref.segments.last() else {
            return;
        };
        if self.interner.resolve(last.ident) != "PartialEq" {
            return;
        }
        let Some(lhs_ty) = self.current_self_ty.clone() else {
            return;
        };
        let rhs_ty = last
            .args
            .as_ref()
            .and_then(|args| args.args.first())
            .and_then(|arg| match arg {
                HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                _ => None,
            })
            .unwrap_or_else(|| lhs_ty.clone());
        self.partial_eq_impls.push(PartialEqImpl { lhs_ty, rhs_ty });
    }

    fn operator_trait_to_binop(&self, trait_name: Symbol) -> Option<BinOp> {
        match self.interner.resolve(trait_name) {
            "Add" => Some(BinOp::Add),
            "Sub" => Some(BinOp::Sub),
            "Mul" => Some(BinOp::Mul),
            "Div" => Some(BinOp::Div),
            "Rem" => Some(BinOp::Rem),
            "BitAnd" => Some(BinOp::BitAnd),
            "BitOr" => Some(BinOp::BitOr),
            "BitXor" => Some(BinOp::BitXor),
            "Shl" => Some(BinOp::Shl),
            "Shr" => Some(BinOp::Shr),
            _ => None,
        }
    }

    fn comparison_trait_binops(&self, trait_name: Symbol) -> Option<&'static [BinOp]> {
        match self.interner.resolve(trait_name) {
            "PartialEq" => Some(&[BinOp::Eq, BinOp::Ne]),
            "PartialOrd" => Some(&[BinOp::Lt, BinOp::Le, BinOp::Gt, BinOp::Ge]),
            _ => None,
        }
    }

    fn operator_trait_name_for_binop(&self, op: BinOp) -> Option<&'static str> {
        match op {
            BinOp::Add => Some("Add"),
            BinOp::Sub => Some("Sub"),
            BinOp::Mul => Some("Mul"),
            BinOp::Div => Some("Div"),
            BinOp::Rem => Some("Rem"),
            BinOp::BitAnd => Some("BitAnd"),
            BinOp::BitOr => Some("BitOr"),
            BinOp::BitXor => Some("BitXor"),
            BinOp::Shl => Some("Shl"),
            BinOp::Shr => Some("Shr"),
            _ => None,
        }
    }

    fn operator_trait_def_for_binop(&self, op: BinOp) -> Option<DefId> {
        let trait_name = self.operator_trait_name_for_binop(op)?;
        self.trait_names.iter().find_map(|(def_id, name)| {
            (self.interner.resolve(*name) == trait_name).then_some(*def_id)
        })
    }

    fn contains_generic_projection_input(ty: &TyKind) -> bool {
        match ty {
            TyKind::Param(_) | TyKind::Projection(_, _, _) => true,
            TyKind::Tuple(tys) => tys.iter().any(Self::contains_generic_projection_input),
            TyKind::Array(inner, _)
            | TyKind::Slice(inner)
            | TyKind::Ref(inner, _)
            | TyKind::RawPtr(inner, _) => Self::contains_generic_projection_input(inner),
            TyKind::FnDef(_, substs) | TyKind::Adt(_, substs) => {
                substs.iter().any(Self::contains_generic_projection_input)
            }
            TyKind::FnPtr(params, ret) => {
                params.iter().any(Self::contains_generic_projection_input)
                    || Self::contains_generic_projection_input(ret)
            }
            _ => false,
        }
    }

    pub(super) fn generic_operator_output(
        &self,
        op: BinOp,
        lhs_ty: &TyKind,
        rhs_ty: &TyKind,
    ) -> Option<TyKind> {
        if !Self::contains_generic_projection_input(lhs_ty)
            && !Self::contains_generic_projection_input(rhs_ty)
        {
            return None;
        }
        let output_sym = self.interner.lookup("Output")?;
        Some(TyKind::Projection(
            Box::new(lhs_ty.clone()),
            self.operator_trait_def_for_binop(op),
            output_sym,
        ))
    }

    pub(super) fn lookup_index_output(&self, self_def_id: DefId, index_ty: &TyKind) -> Option<TyKind> {
        self.index_impls
            .iter()
            .find(|impl_info| {
                impl_info.self_def_id == self_def_id
                    && self.ty_matches_for_candidate(&impl_info.index_ty, index_ty)
            })
            .map(|impl_info| impl_info.output_ty.clone())
    }

    pub(super) fn lookup_deref_target(&self, actual_ty: &TyKind) -> Option<TyKind> {
        let actual_ty = self.shallow_resolve(actual_ty.clone());
        let TyKind::Adt(actual_def, _) = &actual_ty else {
            return None;
        };
        for impl_info in &self.deref_impls {
            let TyKind::Adt(template_def, _) = self.shallow_resolve(impl_info.self_ty.clone())
            else {
                continue;
            };
            if &template_def != actual_def {
                continue;
            }
            let mut substs = Vec::new();
            self.collect_param_substs(&impl_info.self_ty, &actual_ty, &mut substs);
            let substs = substs
                .into_iter()
                .map(|ty| ty.unwrap_or(TyKind::Error))
                .collect::<Vec<_>>();
            return Some(self.substitute_params(&impl_info.target_ty, &substs));
        }
        None
    }

    pub(super) fn lookup_assoc_type_impl(
        &self,
        actual_ty: &TyKind,
        trait_name: &str,
        assoc_name: &str,
    ) -> Option<TyKind> {
        let actual_ty = self.shallow_resolve(actual_ty.clone());
        for impl_info in &self.assoc_type_impls {
            if !(self.trait_def_name_is(impl_info.trait_def_id, trait_name)
                || self.symbol_name_is(impl_info.trait_name, trait_name))
                || !self.symbol_name_is(impl_info.assoc_name, assoc_name)
                || !self.ty_matches_for_candidate(&impl_info.self_ty, &actual_ty)
            {
                continue;
            }
            let mut substs = Vec::new();
            self.collect_param_substs(&impl_info.self_ty, &actual_ty, &mut substs);
            let substs = substs
                .into_iter()
                .map(|ty| ty.unwrap_or(TyKind::Error))
                .collect::<Vec<_>>();
            return Some(self.substitute_params(&impl_info.assoc_ty, &substs));
        }
        None
    }

    pub(super) fn iterator_item_from_next_method(
        &mut self,
        direct_call: Option<HirId>,
        actual_ty: &TyKind,
        def_id: DefId,
    ) -> Option<TyKind> {
        let methods = self.impl_methods_by_type.get(&def_id)?;
        let next_sym = self.interner.lookup("next")?;
        for (method_name, method_def_id) in methods {
            if *method_name != next_sym {
                continue;
            }
            let (param_tys, ret_ty) = self.fn_sigs.get(method_def_id)?;
            let ret_ty = if let Some(self_param_ty) = param_tys.first() {
                let mut template = self.shallow_resolve(self_param_ty.clone());
                if let TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) = template {
                    template = self.shallow_resolve(*inner);
                }
                let mut substs = Vec::new();
                self.collect_param_substs(&template, actual_ty, &mut substs);
                if substs.iter().any(Option::is_some) {
                    let substs = substs
                        .into_iter()
                        .map(|ty| ty.unwrap_or(TyKind::Error))
                        .collect::<Vec<_>>();
                    self.substitute_params(ret_ty, &substs)
                } else {
                    ret_ty.clone()
                }
            } else {
                ret_ty.clone()
            };
            if let Some(item_ty) = self.option_inner_ty(&ret_ty) {
                // Keep the concrete next call separate from the expression producing the iterator.
                if matches!(param_tys.as_slice(), [TyKind::Ref(owner, crate::ast::Mutability::Mut)]
                    if owner.as_ref() == actual_ty)
                    && !self.generic_fn_param_indices.contains_key(method_def_id)
                {
                    if let Some(loop_id) = direct_call {
                        self.generic_call_substs.insert(loop_id, (*method_def_id, Vec::new()));
                    }
                }
                return Some(item_ty);
            }
        }
        None
    }

    pub(super) fn index_builtin_target(
        &mut self,
        target_ty: TyKind,
        idx_ty: &TyKind,
        is_range: bool,
        idx_span: Span,
        expr_span: Span,
    ) -> Option<TyKind> {
        let target_ty = self.index_target_ty(target_ty);
        match target_ty {
            TyKind::Array(elem, _) | TyKind::Slice(elem) => {
                self.check_builtin_index_ty(idx_ty, idx_span, is_range);
                Some(if is_range { TyKind::Slice(elem) } else { *elem })
            }
            TyKind::Str if is_range => Some(TyKind::Str),
            TyKind::Str => {
                self.error(expr_span, "cannot index this type: str");
                Some(TyKind::Error)
            }
            TyKind::Adt(def_id, substs) if self.is_vec_def(def_id) && substs.len() == 1 => {
                self.check_builtin_index_ty(idx_ty, idx_span, is_range);
                let elem_ty = self.shallow_resolve(substs[0].clone());
                Some(if is_range {
                    TyKind::Slice(Box::new(elem_ty))
                } else {
                    elem_ty
                })
            }
            TyKind::Adt(def_id, _) if self.is_string_def(def_id) && is_range => Some(TyKind::Str),
            TyKind::Adt(def_id, _) if self.is_string_def(def_id) => {
                self.error(expr_span, "cannot index this type: String");
                Some(TyKind::Error)
            }
            _ => None,
        }
    }

    pub(super) fn index_target_ty(&self, mut ty: TyKind) -> TyKind {
        loop {
            match self.shallow_resolve(ty) {
                TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                    ty = *inner;
                }
                TyKind::Adt(def_id, substs) if self.is_box_def(def_id) && substs.len() == 1 => {
                    ty = substs[0].clone();
                }
                other => return other,
            }
        }
    }

    pub(super) fn lookup_operator_impl(
        &self,
        op: BinOp,
        lhs_ty: &TyKind,
        rhs_ty: &TyKind,
    ) -> Option<OperatorImpl> {
        if matches!(
            self.shallow_resolve(lhs_ty.clone()),
            TyKind::Error | TyKind::Infer(_) | TyKind::Param(_)
        ) {
            return None;
        }
        self.operator_impls.iter().find_map(|impl_info| {
            if impl_info.op != op
                || !self.ty_matches_for_operator_candidate(&impl_info.self_ty, lhs_ty)
                || !self.ty_matches_for_operator_candidate(&impl_info.rhs_ty, rhs_ty)
            {
                return None;
            }
            let mut substs = Vec::new();
            self.collect_param_substs(&impl_info.self_ty, lhs_ty, &mut substs);
            self.collect_param_substs(&impl_info.rhs_ty, rhs_ty, &mut substs);
            let substs = substs
                .into_iter()
                .map(|ty| ty.unwrap_or(TyKind::Error))
                .collect::<Vec<_>>();
            Some(OperatorImpl {
                op: impl_info.op,
                self_ty: self.substitute_params(&impl_info.self_ty, &substs),
                rhs_ty: self.substitute_params(&impl_info.rhs_ty, &substs),
                output_ty: self.substitute_params(&impl_info.output_ty, &substs),
            })
        })
    }

    pub(super) fn has_from_conversion(&self, actual: &TyKind, expected: &TyKind) -> bool {
        self.from_impls.iter().any(|impl_info| {
            self.ty_matches_for_candidate(&impl_info.from_ty, actual)
                && self.ty_matches_for_candidate(&impl_info.into_ty, expected)
        })
    }

    pub(super) fn has_partial_eq_impl(&self, lhs_ty: &TyKind, rhs_ty: &TyKind) -> bool {
        self.partial_eq_impls
            .iter()
            .any(|impl_info| self.partial_eq_candidate_matches(impl_info, lhs_ty, rhs_ty))
    }

    fn partial_eq_candidate_matches(
        &self,
        impl_info: &PartialEqImpl,
        lhs_ty: &TyKind,
        rhs_ty: &TyKind,
    ) -> bool {
        if self.ty_matches_for_candidate(&impl_info.lhs_ty, lhs_ty)
            && self.ty_matches_for_candidate(&impl_info.rhs_ty, rhs_ty)
        {
            return true;
        }
        if let TyKind::Ref(inner, _) = self.shallow_resolve(lhs_ty.clone()) {
            if self.ty_matches_for_candidate(&impl_info.lhs_ty, &inner)
                && self.ty_matches_for_candidate(&impl_info.rhs_ty, rhs_ty)
            {
                return true;
            }
        }
        if let TyKind::Ref(inner, _) = self.shallow_resolve(rhs_ty.clone()) {
            if self.ty_matches_for_candidate(&impl_info.lhs_ty, lhs_ty)
                && self.ty_matches_for_candidate(&impl_info.rhs_ty, &inner)
            {
                return true;
            }
        }
        false
    }

    fn ty_matches_for_operator_candidate(&self, expected: &TyKind, actual: &TyKind) -> bool {
        let expected = self.shallow_resolve(expected.clone());
        let actual = self.shallow_resolve(actual.clone());
        if let TyKind::Infer(var) = actual {
            return match self
                .infer_kinds
                .get(&var)
                .copied()
                .unwrap_or(InferKind::General)
            {
                InferKind::Integer => matches!(
                    expected,
                    TyKind::Int(_) | TyKind::Uint(_) | TyKind::Infer(_) | TyKind::Param(_)
                ),
                InferKind::Float => matches!(
                    expected,
                    TyKind::Float(_) | TyKind::Infer(_) | TyKind::Param(_)
                ),
                InferKind::General => matches!(expected, TyKind::Infer(_) | TyKind::Param(_)),
            };
        }
        self.ty_matches_for_candidate(&expected, &actual)
    }

    pub(super) fn check_builtin_index_ty(&mut self, index_ty: &TyKind, span: Span, is_range: bool) {
        if is_range {
            return;
        }
        match index_ty {
            TyKind::Int(_) | TyKind::Uint(_) => {}
            other => self.unify(&TyKind::Uint(UintTy::Usize), other, span),
        }
    }
}
