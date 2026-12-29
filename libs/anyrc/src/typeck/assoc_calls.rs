//! Calls of functions that belong to a type or a trait.
use crate::ast::Mutability;
use crate::diagnostics::Span;
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use super::{InferKind, TyKind, TypeChecker, UintTy, UNKNOWN_FN};

impl<'a> TypeChecker<'a> {
    fn assoc_fn_candidates_on_path(&self, path: &HirPath) -> Option<Vec<DefId>> {
        if path.segments.len() < 2 {
            return None;
        }
        let method_name = path.segments.last()?.ident;
        let self_ty = self.path_segments_to_ty(&path.segments[..path.segments.len() - 1]);
        let TyKind::Adt(def_id, _) = self.shallow_resolve(self_ty) else {
            return None;
        };
        let candidates = self
            .impl_methods_by_type
            .get(&def_id)?
            .iter()
            .filter_map(|(name, method_def_id)| (*name == method_name).then_some(*method_def_id))
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            None
        } else {
            Some(candidates)
        }
    }

    fn trait_assoc_fn_candidates_on_self_path(&self, path: &HirPath) -> Option<Vec<DefId>> {
        if path.segments.len() < 2 {
            return None;
        }
        let method_name = path.segments.last()?.ident;
        let parent_ty = self.path_segments_to_ty(&path.segments[..path.segments.len() - 1]);
        let mut candidates = Vec::new();
        for methods in self.trait_impls.values() {
            for (candidate_name, method_def_id) in methods {
                if *candidate_name != method_name {
                    continue;
                }
                let Some(impl_self_ty) = self.impl_self_ty_by_method.get(method_def_id) else {
                    continue;
                };
                if self.ty_matches_for_candidate(impl_self_ty, &parent_ty) {
                    candidates.push(*method_def_id);
                }
            }
        }
        if candidates.is_empty() {
            None
        } else {
            Some(candidates)
        }
    }

    fn check_trait_assoc_fn_by_self_type_fallback(
        &mut self,
        path: &HirPath,
        args: &[HirExpr],
        span: Span,
        callee: &HirExpr,
    ) -> Option<TyKind> {
        if path.segments.len() < 2 {
            return None;
        }
        let method_name = path.segments.last()?.ident;
        let self_ty = self.assoc_parent_ty_for_path(path)?;
        if matches!(self.shallow_resolve(self_ty.clone()), TyKind::Error) {
            return None;
        }
        let trait_methods = self
            .trait_methods
            .iter()
            .flat_map(|(trait_def_id, methods)| {
                methods
                    .iter()
                    .filter(move |(name, _)| *name == method_name)
                    .map(move |(_, method_def_id)| (*trait_def_id, *method_def_id))
            })
            .collect::<Vec<_>>();
        if trait_methods.is_empty() {
            return None;
        }
        let arg_tys = args
            .iter()
            .map(|arg| self.check_expr(arg))
            .collect::<Vec<_>>();
        for (trait_def_id, method_def_id) in trait_methods {
            let Some((param_tys, ret_ty)) = self.instantiate_fn_sig(method_def_id) else {
                continue;
            };
            if param_tys.len() != arg_tys.len()
                || !self.ty_mentions_trait_self(&ret_ty, trait_def_id)
            {
                continue;
            }
            let param_tys = param_tys
                .iter()
                .map(|ty| self.substitute_trait_self(ty, trait_def_id, &self_ty))
                .collect::<Vec<_>>();
            if !param_tys
                .iter()
                .zip(arg_tys.iter())
                .all(|(param, arg)| self.ty_matches_for_candidate(param, arg))
            {
                continue;
            }
            for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
                self.unify(param, arg, span);
            }
            self.expr_types
                .insert(callee.id, TyKind::FnDef(method_def_id, vec![]));
            return Some(self.substitute_trait_self(&ret_ty, trait_def_id, &self_ty));
        }
        None
    }

    pub(super) fn check_assoc_fn_call_on_path(
        &mut self,
        path: &HirPath,
        args: &[HirExpr],
        span: Span,
        callee: &HirExpr,
        expected_ret_ty: Option<&TyKind>,
    ) -> Option<TyKind> {
        let method_name = path.segments.last()?.ident;
        let method_name_str = self.interner.resolve(method_name);
        if let Some(def_id) = self.generic_param_assoc_fn_on_path(path) {
            let arg_tys = args
                .iter()
                .map(|arg| self.check_expr(arg))
                .collect::<Vec<_>>();
            let Some((param_tys, ret_ty)) = self.instantiate_fn_sig(def_id) else {
                return None;
            };
            if param_tys.len() == arg_tys.len() {
                for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
                    self.unify(param, arg, span);
                }
                self.expr_types
                    .insert(callee.id, TyKind::FnDef(def_id, vec![]));
                let owner = self.path_segments_to_ty(&path.segments[..path.segments.len() - 1]);
                self.param_fns.insert(callee.id, (owner, method_name));
                return Some(ret_ty);
            }
        }

        if let Some(ret_ty) =
            self.check_trait_path_assoc_fn_call(path, args, span, callee, expected_ret_ty)
        {
            return Some(ret_ty);
        }

        if let Some(ret_ty) = self.check_core_fmt_write_fmt_call(path, args, span, callee) {
            return Some(ret_ty);
        }

        let path_str = self.path_to_string(path);
        if let Some(ret_ty) = self.intrinsic_constructor_type(&path_str) {
            if method_name_str == "with_capacity" && args.len() == 1 {
                let arg_ty = self.check_expr(&args[0]);
                self.unify(&TyKind::Uint(UintTy::Usize), &arg_ty, args[0].span);
            } else if method_name_str != "new" || !args.is_empty() {
                return None;
            }
            self.expr_types
                .insert(callee.id, TyKind::FnDef(UNKNOWN_FN, vec![]));
            return Some(ret_ty);
        }

        if method_name_str == "from" && args.len() == 1 {
            let target_ty = self.assoc_parent_ty_for_path(path).unwrap_or_else(|| {
                self.path_segments_to_ty(&path.segments[..path.segments.len() - 1])
            });
            let target_resolved = self.shallow_resolve(target_ty.clone());
            let target_is_string = match &target_resolved {
                TyKind::Adt(def_id, _) => {
                    self.is_string_def(*def_id)
                        || self.describe_ty(&target_resolved).rsplit("::").next() == Some("String")
                }
                _ => false,
            };
            if target_is_string {
                let arg_ty = self.check_expr(&args[0]);
                let expected = TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                self.unify(&expected, &arg_ty, args[0].span);
                self.expr_types
                    .insert(callee.id, TyKind::FnDef(UNKNOWN_FN, vec![]));
                return Some(target_resolved);
            }
        }

        let trait_candidates = self
            .trait_assoc_fn_candidates_on_self_path(path)
            .unwrap_or_default();
        if !trait_candidates.is_empty() {
            let arg_tys = args
                .iter()
                .map(|arg| self.check_expr(arg))
                .collect::<Vec<_>>();
            let parent_ty = self.assoc_parent_ty_for_path(path);
            let mut fallback: Option<(DefId, Vec<TyKind>, TyKind)> = None;
            for def_id in trait_candidates {
                let Some((param_tys, ret_ty)) = parent_ty
                    .as_ref()
                    .and_then(|parent_ty| self.instantiate_assoc_fn_sig(def_id, parent_ty))
                    .or_else(|| self.instantiate_fn_sig(def_id))
                else {
                    continue;
                };
                if param_tys.len() != arg_tys.len() {
                    continue;
                }
                if fallback.is_none() {
                    fallback = Some((def_id, param_tys.clone(), ret_ty.clone()));
                }
                if param_tys
                    .iter()
                    .zip(arg_tys.iter())
                    .all(|(param, arg)| self.ty_matches_for_candidate(param, arg))
                {
                    for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
                        self.unify(param, arg, span);
                    }
                    self.expr_types
                        .insert(callee.id, TyKind::FnDef(def_id, vec![]));
                    return Some(ret_ty);
                }
            }
            if let Some((def_id, param_tys, ret_ty)) = fallback {
                let has_ambiguous_arg = arg_tys.iter().any(|ty| {
                    matches!(
                        self.shallow_resolve(ty.clone()),
                        TyKind::Error | TyKind::Infer(_) | TyKind::Param(_)
                    )
                });
                if has_ambiguous_arg || arg_tys.is_empty() {
                    for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
                        self.unify(param, arg, span);
                    }
                    self.expr_types
                        .insert(callee.id, TyKind::FnDef(def_id, vec![]));
                    return Some(ret_ty);
                }
            }
        }

        if let Some(ret_ty) =
            self.check_trait_assoc_fn_by_self_type_fallback(path, args, span, callee)
        {
            return Some(ret_ty);
        }

        let candidates = self.assoc_fn_candidates_on_path(path).unwrap_or_default();
        if !candidates.is_empty() {
            let arg_tys = args
                .iter()
                .map(|arg| self.check_expr(arg))
                .collect::<Vec<_>>();
            let parent_ty = self.assoc_parent_ty_for_path(path);
            let mut fallback: Option<(DefId, Vec<TyKind>, TyKind)> = None;
            for def_id in candidates {
                let Some((param_tys, ret_ty)) = parent_ty
                    .as_ref()
                    .and_then(|parent_ty| self.instantiate_assoc_fn_sig(def_id, parent_ty))
                    .or_else(|| self.instantiate_fn_sig(def_id))
                else {
                    continue;
                };
                if param_tys.len() != arg_tys.len() {
                    continue;
                }
                if fallback.is_none() {
                    fallback = Some((def_id, param_tys.clone(), ret_ty.clone()));
                }
                if param_tys
                    .iter()
                    .zip(arg_tys.iter())
                    .all(|(param, arg)| self.ty_matches_for_candidate(param, arg))
                {
                    for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
                        self.unify(param, arg, span);
                    }
                    self.expr_types
                        .insert(callee.id, TyKind::FnDef(def_id, vec![]));
                    return Some(ret_ty);
                }
            }
            if method_name_str == "from" && arg_tys.len() == 1 {
                let target_ty = parent_ty.clone().unwrap_or_else(|| {
                    self.path_segments_to_ty(&path.segments[..path.segments.len() - 1])
                });
                if self.ty_matches_for_candidate(&target_ty, &arg_tys[0]) {
                    return Some(target_ty);
                }
            }
            if let Some((_def_id, param_tys, ret_ty)) = fallback {
                if param_tys.len() == arg_tys.len() {
                    let has_ambiguous_arg = arg_tys.iter().any(|ty| {
                        matches!(
                            self.shallow_resolve(ty.clone()),
                            TyKind::Error | TyKind::Infer(_) | TyKind::Param(_)
                        )
                    });
                    if has_ambiguous_arg {
                        for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
                            self.unify(param, arg, span);
                        }
                        self.expr_types
                            .insert(callee.id, TyKind::FnDef(_def_id, vec![]));
                        return Some(ret_ty);
                    }
                }
            }
        }

        if method_name_str == "from" && args.len() == 1 {
            let target_ty = self.assoc_parent_ty_for_path(path).unwrap_or_else(|| {
                self.path_segments_to_ty(&path.segments[..path.segments.len() - 1])
            });
            let arg_ty = self.check_expr(&args[0]);
            if self.ty_matches_for_candidate(&target_ty, &arg_ty) {
                return Some(target_ty);
            }
        }

        None
    }

    fn check_trait_path_assoc_fn_call(
        &mut self,
        path: &HirPath,
        args: &[HirExpr],
        span: Span,
        callee: &HirExpr,
        expected_ret_ty: Option<&TyKind>,
    ) -> Option<TyKind> {
        if path.segments.len() < 2 {
            return None;
        }
        let method_name = path.segments.last()?.ident;
        let parent_ty = self.path_segments_to_ty(&path.segments[..path.segments.len() - 1]);
        let TyKind::Adt(trait_def_id, _) = self.shallow_resolve(parent_ty) else {
            return None;
        };
        let method_def_id = self
            .trait_methods
            .get(&trait_def_id)?
            .iter()
            .find_map(|(name, def_id)| (*name == method_name).then_some(*def_id))?;
        let (param_tys, ret_ty) = self.instantiate_fn_sig(method_def_id)?;
        if param_tys.len() != args.len() {
            return None;
        }

        let arg_tys = args
            .iter()
            .map(|arg| self.check_expr(arg))
            .collect::<Vec<_>>();
        let inferred_self_ty = param_tys
            .first()
            .zip(arg_tys.first())
            .and_then(|(param, arg)| {
                self.infer_trait_self_from_receiver_arg(param, trait_def_id, arg)
            });
        let self_ty = inferred_self_ty
            .or_else(|| {
                expected_ret_ty.and_then(|expected| {
                    self.infer_trait_self_from_expected_ret(&ret_ty, trait_def_id, expected)
                })
            })
            .or_else(|| {
                expected_ret_ty
                    .filter(|_| self.ty_mentions_trait_self(&ret_ty, trait_def_id))
                    .cloned()
            })
            .unwrap_or(TyKind::Adt(trait_def_id, vec![]));
        let param_tys = param_tys
            .iter()
            .map(|ty| self.substitute_trait_self(ty, trait_def_id, &self_ty))
            .collect::<Vec<_>>();
        let ret_ty = self.substitute_trait_self(&ret_ty, trait_def_id, &self_ty);
        for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
            self.unify(param, arg, span);
        }
        let callee_def_id = self
            .trait_impl_method_for_self(trait_def_id, method_name, &self_ty)
            .unwrap_or(method_def_id);
        self.expr_types
            .insert(callee.id, TyKind::FnDef(callee_def_id, vec![]));
        Some(ret_ty)
    }

    fn trait_impl_method_for_self(
        &self,
        trait_def_id: DefId,
        method_name: Symbol,
        self_ty: &TyKind,
    ) -> Option<DefId> {
        let self_ty = self.shallow_resolve(self_ty.clone());
        self.trait_impls
            .iter()
            .filter(|((_, impl_trait), _)| {
                self.trait_defs_refer_to_same_nominal_trait(*impl_trait, trait_def_id)
            })
            .flat_map(|(_, methods)| methods.iter())
            .find_map(|(name, method_def_id)| {
                if *name != method_name {
                    return None;
                }
                let impl_self_ty = self.impl_self_ty_by_method.get(method_def_id)?;
                if self.ty_matches_for_candidate(impl_self_ty, &self_ty) {
                    return Some(*method_def_id);
                }
                let impl_inner = self.shallow_resolve(impl_self_ty.clone());
                match (&impl_inner, &self_ty) {
                    (TyKind::Adt(a_def, _), TyKind::Adt(b_def, _)) if a_def == b_def => {
                        Some(*method_def_id)
                    }
                    _ => None,
                }
            })
    }

    fn check_core_fmt_write_fmt_call(
        &mut self,
        path: &HirPath,
        args: &[HirExpr],
        span: Span,
        callee: &HirExpr,
    ) -> Option<TyKind> {
        if !matches!(
            self.path_to_string(path).as_str(),
            "core::fmt::Write::write_fmt" | "std::fmt::Write::write_fmt"
        ) || args.len() != 2
        {
            return None;
        }

        let recv_ty = self.check_expr(&args[0]);
        match self.shallow_resolve(recv_ty) {
            TyKind::Ref(inner, Mutability::Mut) => {
                let _ = self.shallow_resolve(*inner);
            }
            other => {
                let expected = TyKind::Ref(Box::new(other.clone()), Mutability::Mut);
                self.unify(&expected, &other, span);
            }
        }

        self.expr_types
            .insert(callee.id, TyKind::FnDef(UNKNOWN_FN, vec![]));
        Some(self.check_format_arguments(&args[1]))
    }

    pub(super) fn check_format_arguments(&mut self, argument: &HirExpr) -> TyKind {
        let args_ty = self.check_expr(argument);
        if let Some(arguments_def_id) = self
            .resolve_qualified_type_path("core::fmt::Arguments")
            .or_else(|| self.lookup_intrinsic_def_by_path("Arguments"))
        {
            let expected_args_ty = TyKind::Adt(arguments_def_id, vec![]);
            if self.ty_matches_for_candidate(&expected_args_ty, &args_ty) {
                self.unify(&expected_args_ty, &args_ty, argument.span);
            }
        }

        self.resolve_qualified_type_alias("core::fmt::Result")
            .or_else(|| self.resolve_qualified_type_alias("std::fmt::Result"))
            .unwrap_or(TyKind::Unit)
    }

    fn infer_trait_self_from_expected_ret(
        &self,
        template: &TyKind,
        trait_def_id: DefId,
        expected: &TyKind,
    ) -> Option<TyKind> {
        let mut found = None;
        self.collect_trait_self_from_expected_ret(template, trait_def_id, expected, &mut found);
        found
    }

    fn collect_trait_self_from_expected_ret(
        &self,
        template: &TyKind,
        trait_def_id: DefId,
        expected: &TyKind,
        found: &mut Option<TyKind>,
    ) {
        let template = self.shallow_resolve(template.clone());
        let expected = self.shallow_resolve(expected.clone());
        match (&template, &expected) {
            (TyKind::Adt(def_id, substs), expected)
                if self.trait_defs_refer_to_same_nominal_trait(*def_id, trait_def_id)
                    && substs.is_empty() =>
            {
                if found.is_none() {
                    *found = Some(expected.clone());
                }
            }
            (TyKind::Adt(t_def, t_args), TyKind::Adt(e_def, e_args))
                if t_def == e_def && t_args.len() == e_args.len() =>
            {
                for (template_arg, expected_arg) in t_args.iter().zip(e_args.iter()) {
                    self.collect_trait_self_from_expected_ret(
                        template_arg,
                        trait_def_id,
                        expected_arg,
                        found,
                    );
                }
            }
            (TyKind::Ref(t_inner, _), TyKind::Ref(e_inner, _))
            | (TyKind::RawPtr(t_inner, _), TyKind::RawPtr(e_inner, _))
            | (TyKind::Slice(t_inner), TyKind::Slice(e_inner)) => {
                self.collect_trait_self_from_expected_ret(t_inner, trait_def_id, e_inner, found);
            }
            (TyKind::Tuple(t_tys), TyKind::Tuple(e_tys)) if t_tys.len() == e_tys.len() => {
                for (template_ty, expected_ty) in t_tys.iter().zip(e_tys.iter()) {
                    self.collect_trait_self_from_expected_ret(
                        template_ty,
                        trait_def_id,
                        expected_ty,
                        found,
                    );
                }
            }
            (TyKind::Array(t_inner, t_len), TyKind::Array(e_inner, e_len)) if t_len == e_len => {
                self.collect_trait_self_from_expected_ret(t_inner, trait_def_id, e_inner, found);
            }
            (TyKind::FnPtr(t_params, t_ret), TyKind::FnPtr(e_params, e_ret))
                if t_params.len() == e_params.len() =>
            {
                for (template_param, expected_param) in t_params.iter().zip(e_params.iter()) {
                    self.collect_trait_self_from_expected_ret(
                        template_param,
                        trait_def_id,
                        expected_param,
                        found,
                    );
                }
                self.collect_trait_self_from_expected_ret(t_ret, trait_def_id, e_ret, found);
            }
            _ => {}
        }
    }

    fn infer_trait_self_from_receiver_arg(
        &self,
        param: &TyKind,
        trait_def_id: DefId,
        arg: &TyKind,
    ) -> Option<TyKind> {
        match self.shallow_resolve(param.clone()) {
            TyKind::Adt(def_id, substs)
                if self.trait_defs_refer_to_same_nominal_trait(def_id, trait_def_id)
                    && substs.is_empty() =>
            {
                Some(self.shallow_resolve(arg.clone()))
            }
            TyKind::Ref(inner, _) => {
                if matches!(
                    self.shallow_resolve(inner.as_ref().clone()),
                    TyKind::Adt(def_id, ref substs)
                        if self.trait_defs_refer_to_same_nominal_trait(def_id, trait_def_id)
                            && substs.is_empty()
                ) {
                    return match self.shallow_resolve(arg.clone()) {
                        TyKind::Ref(arg_inner, _) => Some(*arg_inner),
                        other => Some(other),
                    };
                }
                None
            }
            TyKind::RawPtr(inner, _) => {
                if matches!(
                    self.shallow_resolve(inner.as_ref().clone()),
                    TyKind::Adt(def_id, ref substs)
                        if self.trait_defs_refer_to_same_nominal_trait(def_id, trait_def_id)
                            && substs.is_empty()
                ) {
                    return match self.shallow_resolve(arg.clone()) {
                        TyKind::RawPtr(arg_inner, _) => Some(*arg_inner),
                        other => Some(other),
                    };
                }
                None
            }
            _ => None,
        }
    }

    pub(super) fn is_trait_self_receiver_ty(&self, ty: &TyKind, trait_def_id: DefId) -> bool {
        match self.shallow_resolve(ty.clone()) {
            TyKind::Adt(def_id, substs)
                if self.trait_defs_refer_to_same_nominal_trait(def_id, trait_def_id)
                    && substs.is_empty() =>
            {
                true
            }
            TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                self.is_trait_self_receiver_ty(&inner, trait_def_id)
            }
            _ => false,
        }
    }

    fn ty_mentions_trait_self(&self, ty: &TyKind, trait_def_id: DefId) -> bool {
        match self.shallow_resolve(ty.clone()) {
            TyKind::Adt(def_id, substs) => {
                (self.trait_defs_refer_to_same_nominal_trait(def_id, trait_def_id)
                    && substs.is_empty())
                    || substs
                        .iter()
                        .any(|ty| self.ty_mentions_trait_self(ty, trait_def_id))
            }
            TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                self.ty_mentions_trait_self(&inner, trait_def_id)
            }
            TyKind::Tuple(tys) => tys
                .iter()
                .any(|ty| self.ty_mentions_trait_self(ty, trait_def_id)),
            TyKind::Array(inner, _) | TyKind::Slice(inner) => {
                self.ty_mentions_trait_self(&inner, trait_def_id)
            }
            TyKind::FnPtr(params, ret) => {
                params
                    .iter()
                    .any(|ty| self.ty_mentions_trait_self(ty, trait_def_id))
                    || self.ty_mentions_trait_self(&ret, trait_def_id)
            }
            TyKind::Projection(self_ty, _, _) => {
                self.ty_mentions_trait_self(&self_ty, trait_def_id)
            }
            _ => false,
        }
    }

    fn is_method_receiver_candidate(&self, ty: &TyKind) -> bool {
        match self.shallow_resolve(ty.clone()) {
            TyKind::Adt(_, _) | TyKind::Param(_) => true,
            TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                self.is_method_receiver_candidate(&inner)
            }
            _ => false,
        }
    }

    fn assoc_parent_ty_for_path(&mut self, path: &HirPath) -> Option<TyKind> {
        if path.segments.len() < 2 {
            return None;
        }
        let ty = self.path_segments_to_ty(&path.segments[..path.segments.len() - 1]);
        Some(match self.shallow_resolve(ty) {
            TyKind::Adt(def_id, substs) => self.fresh_adt_ty(def_id, substs),
            other => other,
        })
    }

    fn instantiate_assoc_fn_sig(
        &mut self,
        def_id: DefId,
        parent_ty: &TyKind,
    ) -> Option<(Vec<TyKind>, TyKind)> {
        let (param_tys, ret_ty) = self.instantiate_fn_sig(def_id)?;
        let Some(impl_self_ty) = self.impl_self_ty_by_method.get(&def_id).cloned() else {
            return Some((param_tys, ret_ty));
        };
        let Some(impl_substs) = self.infer_receiver_substs(&impl_self_ty, parent_ty) else {
            return Some((param_tys, ret_ty));
        };
        Some((
            param_tys
                .iter()
                .map(|ty| self.substitute_params(ty, &impl_substs))
                .collect(),
            self.substitute_params(&ret_ty, &impl_substs),
        ))
    }

    fn generic_param_assoc_fn_on_path(&self, path: &HirPath) -> Option<DefId> {
        if path.segments.len() != 2 {
            return None;
        }
        let param = path.segments[0].ident;
        let method_name = path.segments[1].ident;
        let param_idx = *self.current_generic_params.get(&param)?;
        self.current_generic_bounds
            .get(&param_idx)?
            .iter()
            .find_map(|trait_def_id| {
                self.trait_methods
                    .get(trait_def_id)?
                    .iter()
                    .find_map(|(name, def_id)| (*name == method_name).then_some(*def_id))
            })
    }

    pub(super) fn check_assoc_fn_call_on_qualified_path(
        &mut self,
        qpath: &HirQualifiedPath,
        args: &[HirExpr],
        span: Span,
        callee: &HirExpr,
    ) -> Option<TyKind> {
        if qpath.trait_path.is_none() {
            if let Some(ret_ty) =
                self.check_inherent_qualified_slice_call(qpath, args, span, callee)
            {
                return Some(ret_ty);
            }
            if let Some(ret_ty) = self.check_inherent_qualified_primitive_call(qpath, args, callee)
            {
                return Some(ret_ty);
            }
        }
        let trait_path = qpath.trait_path.as_ref()?;
        let trait_def_id = self.resolve_trait_bound_def(trait_path)?;
        let method_name = qpath.path.segments.last()?.ident;
        let method_def_id = self
            .trait_methods
            .get(&trait_def_id)?
            .iter()
            .find_map(|(name, def_id)| (*name == method_name).then_some(*def_id))?;
        let (param_tys, ret_ty) = self.fn_sigs.get(&method_def_id).cloned()?;
        let trait_substs = trait_path
            .segments
            .last()
            .and_then(|segment| segment.args.as_ref())
            .map(|args| {
                args.args
                    .iter()
                    .filter_map(|arg| match arg {
                        HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let self_ty = self.hir_ty_to_ty(&qpath.self_ty);
        let param_tys = param_tys
            .iter()
            .map(|ty| {
                let ty = self.substitute_params(ty, &trait_substs);
                self.substitute_trait_self(&ty, trait_def_id, &self_ty)
            })
            .collect::<Vec<_>>();
        let ret_ty = {
            let ty = self.substitute_params(&ret_ty, &trait_substs);
            self.substitute_trait_self(&ty, trait_def_id, &self_ty)
        };
        if param_tys.len() != args.len() {
            return None;
        }
        let arg_tys = args
            .iter()
            .map(|arg| self.check_expr(arg))
            .collect::<Vec<_>>();
        for (arg, param) in arg_tys.iter().zip(param_tys.iter()) {
            self.unify(param, arg, span);
        }
        self.expr_types
            .insert(callee.id, TyKind::FnDef(method_def_id, vec![]));
        Some(ret_ty)
    }

    fn check_inherent_qualified_slice_call(
        &mut self,
        qpath: &HirQualifiedPath,
        args: &[HirExpr],
        span: Span,
        callee: &HirExpr,
    ) -> Option<TyKind> {
        let method_name = qpath.path.segments.last()?.ident;
        if self.interner.resolve(method_name) != "get_unchecked" || args.len() != 2 {
            return None;
        }

        let self_ty = self.shallow_resolve(self.hir_ty_to_ty(&qpath.self_ty));
        let elem_ty = match self_ty {
            TyKind::Slice(elem) | TyKind::Array(elem, _) => elem,
            _ => return None,
        };

        let receiver_ty = self.check_expr(&args[0]);
        let receiver_mut = match self.shallow_resolve(receiver_ty.clone()) {
            TyKind::Ref(_, mutability) => mutability,
            _ => Mutability::Immutable,
        };
        let expected_receiver = TyKind::Ref(Box::new(TyKind::Slice(elem_ty.clone())), receiver_mut);
        self.unify(&expected_receiver, &receiver_ty, args[0].span);

        let returns_slice = matches!(&args[1].kind, HirExprKind::Range(_, _, _));
        if let HirExprKind::Range(start, end, _) = &args[1].kind {
            if let Some(start) = start {
                let start_ty = self.check_expr(start);
                self.unify(&TyKind::Uint(UintTy::Usize), &start_ty, start.span);
            }
            if let Some(end) = end {
                let end_ty = self.check_expr(end);
                self.unify(&TyKind::Uint(UintTy::Usize), &end_ty, end.span);
            }
        } else {
            let idx_ty = self.check_expr(&args[1]);
            self.unify(&TyKind::Uint(UintTy::Usize), &idx_ty, args[1].span);
        }

        self.expr_types
            .insert(callee.id, TyKind::FnDef(UNKNOWN_FN, vec![]));
        Some(if returns_slice {
            TyKind::Ref(Box::new(TyKind::Slice(elem_ty)), receiver_mut)
        } else {
            TyKind::Ref(elem_ty, receiver_mut)
        })
    }

    fn check_inherent_qualified_primitive_call(
        &mut self,
        qpath: &HirQualifiedPath,
        args: &[HirExpr],
        callee: &HirExpr,
    ) -> Option<TyKind> {
        if qpath.trait_path.is_some() || args.len() != 1 {
            return None;
        }
        let method_name = self.interner.resolve(qpath.path.segments.last()?.ident);
        if !matches!(
            method_name,
            "from_le_bytes" | "from_be_bytes" | "from_ne_bytes"
        ) {
            return None;
        }
        let owner = self.primitive_hir_ty_name(&qpath.self_ty)?;
        let full = format!("{owner}::{method_name}");
        let ret_ty = Self::primitive_from_bytes_return_type(&full)?;

        let arg_ty = self.check_expr(&args[0]);
        if let Some(width) = self.primitive_byte_width(&ret_ty) {
            let expected = TyKind::Array(Box::new(TyKind::Uint(UintTy::U8)), width);
            self.unify(&expected, &arg_ty, args[0].span);
        }
        self.expr_types
            .insert(callee.id, TyKind::FnDef(UNKNOWN_FN, vec![]));
        Some(ret_ty)
    }

    fn primitive_hir_ty_name(&self, ty: &HirTy) -> Option<&'static str> {
        let HirTy::Path(path) = ty else {
            return None;
        };
        let name = self.interner.resolve(path.segments.last()?.ident);
        match name {
            "u8" => Some("u8"),
            "u16" => Some("u16"),
            "u32" => Some("u32"),
            "u64" => Some("u64"),
            "u128" => Some("u128"),
            "usize" => Some("usize"),
            "i8" => Some("i8"),
            "i16" => Some("i16"),
            "i32" => Some("i32"),
            "i64" => Some("i64"),
            "i128" => Some("i128"),
            "isize" => Some("isize"),
            _ => None,
        }
    }

    pub(super) fn substitute_trait_self(&self, ty: &TyKind, trait_def_id: DefId, self_ty: &TyKind) -> TyKind {
        match ty {
            TyKind::Adt(def_id, substs)
                if self.trait_defs_refer_to_same_nominal_trait(*def_id, trait_def_id)
                    && substs.is_empty() =>
            {
                self_ty.clone()
            }
            TyKind::Ref(inner, m) => TyKind::Ref(
                Box::new(self.substitute_trait_self(inner, trait_def_id, self_ty)),
                *m,
            ),
            TyKind::RawPtr(inner, m) => TyKind::RawPtr(
                Box::new(self.substitute_trait_self(inner, trait_def_id, self_ty)),
                *m,
            ),
            TyKind::Tuple(tys) => TyKind::Tuple(
                tys.iter()
                    .map(|ty| self.substitute_trait_self(ty, trait_def_id, self_ty))
                    .collect(),
            ),
            TyKind::Array(inner, n) => TyKind::Array(
                Box::new(self.substitute_trait_self(inner, trait_def_id, self_ty)),
                *n,
            ),
            TyKind::Slice(inner) => TyKind::Slice(Box::new(self.substitute_trait_self(
                inner,
                trait_def_id,
                self_ty,
            ))),
            TyKind::FnDef(def_id, substs) => TyKind::FnDef(
                *def_id,
                substs
                    .iter()
                    .map(|ty| self.substitute_trait_self(ty, trait_def_id, self_ty))
                    .collect(),
            ),
            TyKind::FnPtr(params, ret) => TyKind::FnPtr(
                params
                    .iter()
                    .map(|ty| self.substitute_trait_self(ty, trait_def_id, self_ty))
                    .collect(),
                Box::new(self.substitute_trait_self(ret, trait_def_id, self_ty)),
            ),
            TyKind::Adt(def_id, substs) => TyKind::Adt(
                *def_id,
                substs
                    .iter()
                    .map(|ty| self.substitute_trait_self(ty, trait_def_id, self_ty))
                    .collect(),
            ),
            TyKind::Projection(inner, projection_trait, assoc_name) => {
                let projected = TyKind::Projection(
                    Box::new(self.substitute_trait_self(inner, trait_def_id, self_ty)),
                    *projection_trait,
                    *assoc_name,
                );
                self.resolve_generic_assoc_binding(projected)
            }
            _ => ty.clone(),
        }
    }

    pub(super) fn resolve_generic_assoc_binding(&self, ty: TyKind) -> TyKind {
        let TyKind::Projection(self_ty, trait_def_id, assoc_name) = &ty else {
            return ty;
        };
        let owner = self.shallow_resolve(self_ty.as_ref().clone());
        let TyKind::Param(param_idx) = owner else {
            let known = self.assoc_type_impls.iter().find(|known| {
                known.assoc_name == *assoc_name && known.self_ty == owner
                    && trait_def_id.is_none_or(|id| known.trait_def_id == id || known.trait_def_id == DefId(u32::MAX))
            });
            return known.map_or(ty, |known| known.assoc_ty.clone());
        };
        let Some(trait_def_id) = trait_def_id else {
            return ty;
        };
        self.current_generic_assoc_bindings
            .get(&(param_idx, *trait_def_id, *assoc_name))
            .cloned()
            .unwrap_or(ty)
    }

    /// The signature of a method for one call, with the types that stand for
    /// the parameters of its impl block and of the method itself.
    pub(super) fn method_sig_for_call(
        &mut self,
        def_id: DefId,
        impl_substs: Option<Vec<TyKind>>,
    ) -> Option<(Vec<TyKind>, TyKind, Vec<TyKind>)> {
        let (param_tys, ret_ty) = self.fn_sigs.get(&def_id).cloned()?;
        let own = self.generic_fn_param_indices.get(&def_id).cloned().unwrap_or_default();
        let mut substs = impl_substs.unwrap_or_default();
        if let Some(last) = own.iter().copied().max() {
            for idx in substs.len() as u32..=last {
                substs.push(TyKind::Param(idx));
            }
        }
        for idx in own {
            substs[idx as usize] = self.fresh_infer(InferKind::General);
        }
        self.expect_functions(def_id, &substs);
        let param_tys = param_tys.iter().map(|ty| self.substitute_params(ty, &substs)).collect();
        let ret_ty = self.substitute_params(&ret_ty, &substs);
        Some((param_tys, ret_ty, substs))
    }

    pub(super) fn note_call_substs(&mut self, call: HirId, def_id: DefId, substs: Vec<TyKind>) {
        if !substs.is_empty() {
            self.generic_call_substs.insert(call, (def_id, substs));
        }
    }

    pub(super) fn instantiate_fn_sig(&mut self, def_id: DefId) -> Option<(Vec<TyKind>, TyKind)> {
        let (param_tys, ret_ty) = self.fn_sigs.get(&def_id).cloned()?;
        let indices = self
            .generic_fn_param_indices
            .get(&def_id)
            .cloned()
            .unwrap_or_default();
        if indices.is_empty() {
            return Some((param_tys, ret_ty));
        }
        let max_idx = indices.iter().copied().max().unwrap_or(0) as usize;
        let mut infer_vars = (0..=max_idx)
            .map(|idx| TyKind::Param(idx as u32))
            .collect::<Vec<_>>();
        for idx in indices {
            infer_vars[idx as usize] = self.fresh_infer(InferKind::General);
        }
        self.expect_functions(def_id, &infer_vars);
        Some((
            param_tys
                .iter()
                .map(|ty| self.substitute_params(ty, &infer_vars))
                .collect(),
            self.substitute_params(&ret_ty, &infer_vars),
        ))
    }

    pub(super) fn fresh_adt_ty(&mut self, def_id: DefId, substs: Vec<TyKind>) -> TyKind {
        if !substs.is_empty() {
            return TyKind::Adt(def_id, substs);
        }
        let count = self.adt_generic_counts.get(&def_id).copied().unwrap_or(0);
        let substs = (0..count)
            .map(|_| self.fresh_infer(InferKind::General))
            .collect();
        TyKind::Adt(def_id, substs)
    }

    pub(super) fn ty_matches_for_candidate(&self, expected: &TyKind, actual: &TyKind) -> bool {
        let expected = self.shallow_resolve(expected.clone());
        let actual = self.shallow_resolve(actual.clone());
        match (&expected, &actual) {
            (TyKind::Error, _) | (_, TyKind::Error) => true,
            (TyKind::Infer(_), _) | (_, TyKind::Infer(_)) => true,
            (TyKind::Param(_), _) | (_, TyKind::Param(_)) => true,
            (TyKind::Adt(a, a_args), TyKind::Adt(b, b_args)) => {
                if a != b && self.is_box_def(*b) && b_args.len() == 1 {
                    return self.ty_matches_for_candidate(&expected, &b_args[0]);
                }
                a == b
                    && a_args.len() == b_args.len()
                    && a_args
                        .iter()
                        .zip(b_args.iter())
                        .all(|(a, b)| self.ty_matches_for_candidate(a, b))
            }
            (TyKind::Ref(a, a_mut), TyKind::Ref(b, b_mut)) => {
                a_mut == b_mut && self.ty_matches_for_candidate(a, b)
            }
            (TyKind::RawPtr(a, a_mut), TyKind::RawPtr(b, b_mut)) => {
                a_mut == b_mut && self.ty_matches_for_candidate(a, b)
            }
            (TyKind::Tuple(a), TyKind::Tuple(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|(a, b)| self.ty_matches_for_candidate(a, b))
            }
            (TyKind::Array(a, a_len), TyKind::Array(b, b_len)) => {
                (a_len == b_len
                    || Self::const_len_param_idx(*a_len).is_some()
                    || Self::const_len_param_idx(*b_len).is_some())
                    && self.ty_matches_for_candidate(a, b)
            }
            (TyKind::Slice(a), TyKind::Slice(b)) => self.ty_matches_for_candidate(a, b),
            _ => expected == actual,
        }
    }

    /// A trait's method on a type of the language, such as `5u32.size()`.
    pub(super) fn trait_method_of_plain_type(
        &self,
        method_name: Symbol,
        ty: &TyKind,
    ) -> Option<(DefId, Vec<TyKind>)> {
        if !matches!(
            ty,
            TyKind::Str | TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_)
        ) {
            return None;
        }
        self.trait_impls
            .values()
            .flatten()
            .filter(|(name, id)| {
                *name == method_name && self.impl_self_ty_by_method.get(id) == Some(ty)
            })
            .map(|(_, id)| *id)
            .min_by_key(|id| id.0)
            .map(|id| (id, Vec::new()))
    }

    pub(super) fn resolve_impl_method_by_receiver(
        &self,
        method_name: Symbol,
        base_ty: &TyKind,
        inner_ty: &TyKind,
    ) -> Option<(DefId, Vec<TyKind>)> {
        let mut fallback_match = None;

        for methods in self.resolve.impl_methods.values() {
            for (candidate_name, method_def_id) in methods {
                if *candidate_name != method_name {
                    continue;
                }
                let Some((param_tys, _)) = self.fn_sigs.get(method_def_id) else {
                    continue;
                };
                let Some(self_param_ty) = param_tys.first() else {
                    continue;
                };
                let impl_self_ty = self.impl_self_ty_by_method.get(method_def_id);
                let receiver_template = impl_self_ty.unwrap_or(self_param_ty);
                if matches!(
                    self.shallow_resolve(receiver_template.clone()),
                    TyKind::Param(_)
                ) {
                    continue;
                }
                if !self.is_method_receiver_candidate(receiver_template) {
                    continue;
                }
                let impl_substs = self
                    .infer_receiver_substs(receiver_template, base_ty)
                    .or_else(|| self.infer_receiver_substs(receiver_template, inner_ty));
                let Some(impl_substs) = impl_substs else {
                    continue;
                };

                fallback_match = Some((*method_def_id, impl_substs));
            }
        }

        fallback_match
    }
}
