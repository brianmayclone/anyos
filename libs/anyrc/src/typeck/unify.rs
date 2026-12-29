//! Types that must be the same, and what follows for those not known yet.
use crate::ast::Mutability;
use crate::coerce::{self, CoercionKind};
use crate::diagnostics::Span;
use crate::prelude::*;
use super::{FloatTy, InferKind, InferVar, IntTy, TyKind, TypeChecker};

impl<'a> TypeChecker<'a> {
    fn fn_def_as_fn_ptr(&self, ty: &TyKind) -> Option<TyKind> {
        match self.shallow_resolve(ty.clone()) {
            TyKind::FnPtr(params, ret) => Some(TyKind::FnPtr(params, ret)),
            TyKind::FnDef(def_id, _) => {
                let (params, ret) = self.fn_sigs.get(&def_id)?.clone();
                Some(TyKind::FnPtr(params, Box::new(ret)))
            }
            _ => None,
        }
    }

    pub(super) fn branch_fn_pointer(&self, a: &TyKind, b: &TyKind) -> Option<TyKind> {
        let (TyKind::FnDef(left, lhs), TyKind::FnDef(right, rhs)) = (a, b) else {
            return None;
        };
        if left == right || !lhs.is_empty() || !rhs.is_empty()
            || !self.plain_rust_fns.contains(left) || !self.plain_rust_fns.contains(right)
        {
            return None;
        }
        // Argument coercions at a call site do not make two signatures identical.
        let pointer = self.fn_def_as_fn_ptr(a)?;
        (pointer == self.fn_def_as_fn_ptr(b)?).then_some(pointer)
    }

    fn common_fn_item_ty(&mut self, a: &TyKind, b: &TyKind, span: Span) -> Option<TyKind> {
        let a_ptr = self.fn_def_as_fn_ptr(a)?;
        let b_ptr = self.fn_def_as_fn_ptr(b)?;
        let TyKind::FnPtr(a_params, a_ret) = &a_ptr else {
            return None;
        };
        let TyKind::FnPtr(b_params, b_ret) = &b_ptr else {
            return None;
        };
        if a_params.len() != b_params.len() {
            return None;
        }
        for (ap, bp) in a_params.iter().zip(b_params.iter()) {
            self.unify(ap, bp, span);
        }
        self.unify(a_ret, b_ret, span);
        Some(a_ptr)
    }

    pub(super) fn common_coerced_ty(&mut self, a: &TyKind, b: &TyKind, span: Span) -> Option<TyKind> {
        if let Some(fn_ptr) = self.common_fn_item_ty(a, b, span) {
            return Some(fn_ptr);
        }

        let a = self.shallow_resolve(a.clone());
        let b = self.shallow_resolve(b.clone());
        match (&a, &b) {
            (TyKind::Tuple(a_tys), TyKind::Tuple(b_tys)) if a_tys.len() == b_tys.len() => {
                let mut elems = Vec::new();
                for (a_ty, b_ty) in a_tys.iter().zip(b_tys.iter()) {
                    if let Some(coerced) = self.common_coerced_ty(a_ty, b_ty, span) {
                        elems.push(coerced);
                    } else if self.ty_matches_for_candidate(a_ty, b_ty) {
                        elems.push(a_ty.clone());
                    } else if self.ty_matches_for_candidate(b_ty, a_ty) {
                        elems.push(b_ty.clone());
                    } else {
                        return None;
                    }
                }
                Some(TyKind::Tuple(elems))
            }
            _ => None,
        }
    }

    fn ref_deref_target_matches(
        &mut self,
        expected_inner: &TyKind,
        actual_inner: &TyKind,
        span: Span,
    ) -> bool {
        let mut current = self.shallow_resolve(actual_inner.clone());
        for _ in 0..8 {
            let Some(target) = self.lookup_deref_target(&current) else {
                return false;
            };
            let target = self.shallow_resolve(target);
            if self.ref_inner_matches_or_coerces(expected_inner, &target, span) {
                return true;
            }
            if target == current {
                return false;
            }
            current = target;
        }
        false
    }

    fn ref_inner_matches_or_coerces(
        &mut self,
        expected: &TyKind,
        actual: &TyKind,
        span: Span,
    ) -> bool {
        if self.ty_matches_for_candidate(expected, actual) {
            return true;
        }
        match (expected, actual) {
            (TyKind::Slice(expected_elem), TyKind::Array(actual_elem, _)) => {
                self.unify(expected_elem, actual_elem, span);
                true
            }
            (TyKind::Slice(expected_elem), TyKind::Adt(def_id, substs))
                if self.is_vec_def(*def_id) && substs.len() == 1 =>
            {
                self.unify(expected_elem, &substs[0], span);
                true
            }
            (TyKind::Str, TyKind::Adt(def_id, _)) if self.is_string_def(*def_id) => true,
            _ => false,
        }
    }

    pub(super) fn unify(&mut self, expected: &TyKind, actual: &TyKind, span: Span) {
        let expected = self.shallow_resolve(expected.clone());
        let actual = self.shallow_resolve(actual.clone());

        if expected == actual {
            return;
        }

        match (&expected, &actual) {
            (TyKind::Error, _) | (_, TyKind::Error) => return,
            (TyKind::Never, _) | (_, TyKind::Never) => return,
            (TyKind::Unit, other) | (other, TyKind::Unit)
                if Self::contains_synthetic_def(other) =>
            {
                return
            }
            (TyKind::Projection(_, _, _), _) | (_, TyKind::Projection(_, _, _)) => return,
            // Inside a generic function its own parameter is a type like others.
            (TyKind::Infer(v), TyKind::Param(_)) => {
                self.bind_infer_var(*v, &expected, actual, span);
                return;
            }
            (TyKind::Param(_), TyKind::Infer(v)) => {
                self.bind_infer_var(*v, &actual, expected, span);
                return;
            }
            (TyKind::Param(_), _) | (_, TyKind::Param(_)) => return,
            (TyKind::DynTrait(_), TyKind::Param(_)) | (TyKind::Param(_), TyKind::DynTrait(_)) => {
                return
            }
            (TyKind::Adt(expected_def, _), TyKind::FnDef(actual_def, _))
                if expected_def == actual_def
                    || self.def_ids_share_intrinsic_path(*expected_def, *actual_def) =>
            {
                return
            }
            (TyKind::Adt(expected_def, _), TyKind::Adt(actual_def, actual_substs))
                if expected_def != actual_def
                    && self.is_box_def(*actual_def)
                    && actual_substs.len() == 1 =>
            {
                self.unify(&expected, &actual_substs[0], span);
                return;
            }

            (TyKind::Infer(v), _) => {
                self.bind_infer_var(*v, &expected, actual, span);
                return;
            }
            (_, TyKind::Infer(v)) => {
                self.bind_infer_var(*v, &actual, expected, span);
                return;
            }

            (TyKind::Ref(a, _), TyKind::Ref(b, _))
                if matches!(self.shallow_resolve(a.as_ref().clone()), TyKind::Infer(_))
                    || matches!(self.shallow_resolve(b.as_ref().clone()), TyKind::Infer(_)) =>
            {
                self.unify(a, b, span);
                return;
            }
            (TyKind::Adt(a, lhs), TyKind::Adt(b, rhs)) if a == b => {
                // A surrounding Result<T, E> can supply the target of try_into().
                for (left, right) in lhs.iter().zip(rhs) {
                    self.unify(left, right, span);
                }
                return;
            }
            _ if Self::contains_deferred_ty(&expected) || Self::contains_deferred_ty(&actual) => {
                return
            }
            _ if self.has_from_conversion(&actual, &expected) => return,

            (TyKind::Ref(a, am), TyKind::Ref(b, bm)) if am == bm => {
                if let TyKind::Ref(nested, _) = b.as_ref() {
                    self.unify(a, nested, span);
                    return;
                }
                if let (TyKind::Array(a_elem, _), TyKind::Array(b_elem, _)) =
                    (a.as_ref(), b.as_ref())
                {
                    self.unify(a_elem, b_elem, span);
                    return;
                }
                // Allow &T -> &dyn Trait coercion
                if matches!(a.as_ref(), TyKind::DynTrait(_))
                    && matches!(b.as_ref(), TyKind::Adt(_, _))
                {
                    return;
                }
                if matches!(a.as_ref(), TyKind::Str)
                    && matches!(b.as_ref(), TyKind::Adt(def_id, _) if self.is_string_def(*def_id))
                {
                    return;
                }
                if matches!(b.as_ref(), TyKind::Str)
                    && matches!(a.as_ref(), TyKind::Adt(def_id, _) if self.is_string_def(*def_id))
                {
                    return;
                }
                if self.ref_deref_target_matches(a, b, span) {
                    return;
                }
                if let TyKind::Slice(slice_elem) = a.as_ref() {
                    match b.as_ref() {
                        TyKind::Array(array_elem, _) => {
                            self.unify(slice_elem, array_elem, span);
                            return;
                        }
                        TyKind::Adt(def_id, substs)
                            if self.is_vec_def(*def_id) && substs.len() == 1 =>
                        {
                            self.unify(slice_elem, &substs[0], span);
                            return;
                        }
                        TyKind::Adt(def_id, substs)
                            if self.is_vec_def(*def_id) && substs.is_empty() =>
                        {
                            return;
                        }
                        _ => {}
                    }
                }
                if let TyKind::Adt(def_id, substs) = a.as_ref() {
                    if self.is_vec_def(*def_id) && substs.len() == 1 {
                        match b.as_ref() {
                            TyKind::Array(array_elem, _) => {
                                self.unify(&substs[0], array_elem, span);
                                return;
                            }
                            TyKind::Slice(slice_elem) => {
                                self.unify(&substs[0], slice_elem, span);
                                return;
                            }
                            _ => {}
                        }
                    }
                }
                if let TyKind::Slice(slice_elem) = b.as_ref() {
                    match a.as_ref() {
                        TyKind::Array(array_elem, _) => {
                            self.unify(slice_elem, array_elem, span);
                            return;
                        }
                        TyKind::Adt(def_id, substs)
                            if self.is_vec_def(*def_id) && substs.len() == 1 =>
                        {
                            self.unify(slice_elem, &substs[0], span);
                            return;
                        }
                        TyKind::Adt(def_id, substs)
                            if self.is_vec_def(*def_id) && substs.is_empty() =>
                        {
                            return;
                        }
                        _ => {}
                    }
                }
                if let TyKind::Adt(def_id, substs) = b.as_ref() {
                    if self.is_vec_def(*def_id) && substs.len() == 1 {
                        match a.as_ref() {
                            TyKind::Array(array_elem, _) => {
                                self.unify(&substs[0], array_elem, span);
                                return;
                            }
                            TyKind::Slice(slice_elem) => {
                                self.unify(&substs[0], slice_elem, span);
                                return;
                            }
                            _ => {}
                        }
                    }
                    if self.is_box_def(*def_id) && substs.len() == 1 {
                        self.unify(a, &substs[0], span);
                        return;
                    }
                }
                if let TyKind::Adt(def_id, substs) = a.as_ref() {
                    if self.is_box_def(*def_id) && substs.len() == 1 {
                        self.unify(&substs[0], b, span);
                        return;
                    }
                }
                self.unify(a, b, span);
                return;
            }

            (TyKind::RawPtr(a, am), TyKind::RawPtr(b, bm)) if am == bm => {
                self.unify(a, b, span);
                return;
            }
            (TyKind::RawPtr(a, _), TyKind::RawPtr(b, _)) => {
                self.unify(a, b, span);
                return;
            }
            (TyKind::Ref(a, _), TyKind::Ref(b, _)) => {
                if let TyKind::Adt(def_id, substs) = b.as_ref() {
                    if self.is_box_def(*def_id) && substs.len() == 1 {
                        self.unify(a, &substs[0], span);
                        return;
                    }
                }
                self.unify(a, b, span);
                return;
            }

            (TyKind::RawPtr(expected_inner, _), TyKind::Ref(actual_inner, _))
                if coerce::classify(&expected, &actual) == Some(CoercionKind::RefToRawPtr) =>
            {
                self.unify(expected_inner, actual_inner, span);
                return;
            }

            (TyKind::Ref(expected_inner, _), TyKind::Adt(def_id, substs))
                if self.is_box_def(*def_id) && substs.len() == 1 =>
            {
                self.unify(expected_inner, &substs[0], span);
                return;
            }

            (TyKind::Ref(expected_inner, _), TyKind::Adt(_, _))
                if self.ref_deref_target_matches(expected_inner, &actual, span) =>
            {
                return;
            }

            (TyKind::Ref(expected_inner, Mutability::Immutable), TyKind::Adt(def_id, substs))
                if self.is_vec_def(*def_id) && substs.len() == 1 =>
            {
                if let TyKind::Slice(expected_elem) = expected_inner.as_ref() {
                    self.unify(expected_elem, &substs[0], span);
                    return;
                }
            }

            (TyKind::Ref(expected_inner, Mutability::Immutable), TyKind::Adt(def_id, _))
                if matches!(expected_inner.as_ref(), TyKind::Str)
                    && self.is_string_def(*def_id) =>
            {
                return;
            }

            (TyKind::Adt(def_id, _), TyKind::Ref(actual_inner, Mutability::Immutable))
                if self.is_string_def(*def_id) && matches!(actual_inner.as_ref(), TyKind::Str) =>
            {
                return;
            }

            (TyKind::Str, TyKind::Ref(actual_inner, Mutability::Immutable))
                if matches!(actual_inner.as_ref(), TyKind::Str) =>
            {
                return;
            }

            (TyKind::Ref(expected_inner, Mutability::Immutable), TyKind::Str)
                if matches!(expected_inner.as_ref(), TyKind::Str) =>
            {
                return;
            }

            (TyKind::Tuple(a), TyKind::Tuple(b)) if a.len() == b.len() => {
                for (x, y) in a.clone().iter().zip(b.clone().iter()) {
                    self.unify(x, y, span);
                }
                return;
            }

            (TyKind::Array(a, an), TyKind::Array(b, bn))
                if an == bn
                    || Self::const_len_param_idx(*an).is_some()
                    || Self::const_len_param_idx(*bn).is_some() =>
            {
                self.unify(a, b, span);
                return;
            }

            (TyKind::Slice(a), TyKind::Array(b, _)) | (TyKind::Array(b, _), TyKind::Slice(a)) => {
                self.unify(a, b, span);
                return;
            }

            (TyKind::Slice(a), TyKind::Adt(def_id, substs))
            | (TyKind::Adt(def_id, substs), TyKind::Slice(a))
                if self.is_vec_def(*def_id) && substs.len() <= 1 =>
            {
                if let Some(elem) = substs.first() {
                    self.unify(a, elem, span);
                }
                return;
            }

            (TyKind::Adt(def_id, substs), TyKind::Array(elem, _))
            | (TyKind::Array(elem, _), TyKind::Adt(def_id, substs))
                if self.is_vec_def(*def_id) && substs.len() <= 1 =>
            {
                if let Some(vec_elem) = substs.first() {
                    self.unify(vec_elem, elem, span);
                }
                return;
            }

            (TyKind::Adt(def_id, substs), TyKind::Ref(actual_inner, Mutability::Immutable))
                if self.is_vec_def(*def_id) && substs.len() <= 1 =>
            {
                match actual_inner.as_ref() {
                    TyKind::Array(elem, _) | TyKind::Slice(elem) => {
                        if let Some(vec_elem) = substs.first() {
                            self.unify(vec_elem, elem, span);
                        }
                        return;
                    }
                    _ => {}
                }
            }

            (TyKind::Str, TyKind::Adt(def_id, _)) | (TyKind::Adt(def_id, _), TyKind::Str)
                if self.is_string_def(*def_id) =>
            {
                return;
            }

            (TyKind::Adt(a, _), TyKind::Adt(b, _)) if a.0 >= 10000 || b.0 >= 10000 => return,
            (TyKind::DynTrait(a), TyKind::DynTrait(b)) if a == b => return,

            // Allow coercion from FnDef to FnPtr if signatures match
            (
                TyKind::FnPtr(expected_params, expected_ret),
                TyKind::FnPtr(actual_params, actual_ret),
            ) if expected_params.len() == actual_params.len() => {
                for (ep, ap) in expected_params.iter().zip(actual_params.iter()) {
                    self.unify(ep, ap, span);
                }
                self.unify(expected_ret, actual_ret, span);
                return;
            }

            (TyKind::FnPtr(expected_params, expected_ret), TyKind::FnDef(def_id, _)) => {
                if let Some((actual_params, actual_ret)) = self.fn_sigs.get(def_id).cloned() {
                    if expected_params.len() == actual_params.len() {
                        for (ep, ap) in expected_params.clone().iter().zip(actual_params.iter()) {
                            self.unify(ep, ap, span);
                        }
                        self.unify(expected_ret, &actual_ret, span);
                        return;
                    }
                }
            }

            _ => {}
        }

        self.error(
            span,
            &format!(
                "type mismatch: expected {}, found {}",
                self.describe_ty(&expected),
                self.describe_ty(&actual),
            ),
        );
    }

    pub(super) fn unify_with_context(
        &mut self,
        expected: &TyKind,
        actual: &TyKind,
        span: Span,
        context: &str,
    ) {
        let old = self.current_unify_context.replace(context.to_string());
        self.unify(expected, actual, span);
        self.current_unify_context = old;
    }

    fn bind_infer_var(
        &mut self,
        var: InferVar,
        infer_ty: &TyKind,
        concrete_ty: TyKind,
        span: Span,
    ) {
        if self.infer_var_accepts(var, &concrete_ty) {
            self.substitutions.insert(var, concrete_ty.clone());
            if let Some(signature) = self.expected_fns.remove(&var) {
                self.meet_expectation(signature, &concrete_ty, span);
            }
            return;
        }

        let kind = self
            .infer_kinds
            .get(&var)
            .copied()
            .unwrap_or(InferKind::General);
        self.error(
            span,
            &format!(
                "type mismatch: expected {} ({:?}), found {}",
                self.describe_ty(infer_ty),
                kind,
                self.describe_ty(&concrete_ty),
            ),
        );
    }

    fn infer_var_accepts(&self, var: InferVar, ty: &TyKind) -> bool {
        match self
            .infer_kinds
            .get(&var)
            .copied()
            .unwrap_or(InferKind::General)
        {
            InferKind::General => true,
            InferKind::Integer => matches!(
                self.shallow_resolve(ty.clone()),
                TyKind::Int(_) | TyKind::Uint(_) | TyKind::Infer(_)
            ),
            InferKind::Float => matches!(
                self.shallow_resolve(ty.clone()),
                TyKind::Float(_) | TyKind::Infer(_)
            ),
        }
    }

    pub(super) fn describe_ty(&self, ty: &TyKind) -> String {
        match ty {
            TyKind::Adt(def_id, substs) => {
                let name = self
                    .qualified_type_names
                    .iter()
                    .filter(|(_, candidate)| *candidate == def_id)
                    .map(|(path, _)| path.as_str())
                    .min_by_key(|path| path.len())
                    .map(str::to_string)
                    .or_else(|| {
                        self.type_name_to_def.iter().find_map(|(name, candidate)| {
                            (*candidate == *def_id)
                                .then(|| self.interner.resolve(*name).to_string())
                        })
                    })
                    .or_else(|| self.resolve.intrinsic_fns.get(def_id).cloned())
                    .unwrap_or_else(|| format!("Adt({:?})", def_id));
                if substs.is_empty() {
                    name
                } else {
                    let args = substs
                        .iter()
                        .map(|ty| self.describe_ty(ty))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{}<{}>", name, args)
                }
            }
            TyKind::Ref(inner, mutability) => {
                let marker = match mutability {
                    Mutability::Mut => "&mut ",
                    Mutability::Immutable => "&",
                };
                format!("{}{}", marker, self.describe_ty(inner))
            }
            TyKind::RawPtr(inner, mutability) => {
                let marker = match mutability {
                    Mutability::Mut => "*mut ",
                    Mutability::Immutable => "*const ",
                };
                format!("{}{}", marker, self.describe_ty(inner))
            }
            TyKind::Slice(inner) => format!("[{}]", self.describe_ty(inner)),
            TyKind::Array(inner, len) => format!("[{}; {}]", self.describe_ty(inner), len),
            TyKind::Tuple(items) => {
                let parts = items
                    .iter()
                    .map(|ty| self.describe_ty(ty))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({})", parts)
            }
            other => format!("{:?}", other),
        }
    }

    pub(super) fn shallow_resolve(&self, ty: TyKind) -> TyKind {
        self.shallow_resolve_depth(ty, 0)
    }

    fn shallow_resolve_depth(&self, ty: TyKind, depth: usize) -> TyKind {
        if depth > 256 {
            return TyKind::Error;
        }
        match &ty {
            TyKind::Infer(v) => {
                if let Some(resolved) = self.substitutions.get(v) {
                    self.shallow_resolve_depth(resolved.clone(), depth + 1)
                } else {
                    ty
                }
            }
            _ => ty,
        }
    }

    pub(super) fn binary_operand_ty(&self, ty: TyKind) -> TyKind {
        let resolved = self.shallow_resolve(ty);
        match resolved {
            TyKind::Ref(inner, mutability) => {
                let inner = self.shallow_resolve(*inner);
                if matches!(&inner, TyKind::Str)
                    || matches!(&inner, TyKind::Adt(def_id, _) if self.is_string_def(*def_id))
                {
                    TyKind::Str
                } else if mutability == Mutability::Immutable
                    && Self::is_primitive_scalar_ty(&inner)
                {
                    inner
                } else {
                    TyKind::Ref(Box::new(inner), mutability)
                }
            }
            other => other,
        }
    }

    fn is_primitive_scalar_ty(ty: &TyKind) -> bool {
        matches!(
            ty,
            TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_)
        )
    }

    pub(super) fn resolve_ty_full(&self, ty: TyKind) -> TyKind {
        self.resolve_ty_full_depth(ty, 0)
    }

    fn resolve_ty_full_depth(&self, ty: TyKind, depth: usize) -> TyKind {
        if depth > 256 {
            return TyKind::Error;
        }
        match self.shallow_resolve(ty) {
            TyKind::Infer(v) => match self.infer_kinds.get(&v) {
                Some(InferKind::Integer) => TyKind::Int(IntTy::I32),
                Some(InferKind::Float) => TyKind::Float(FloatTy::F64),
                _ => TyKind::Error,
            },
            TyKind::Ref(inner, m) => {
                TyKind::Ref(Box::new(self.resolve_ty_full_depth(*inner, depth + 1)), m)
            }
            TyKind::RawPtr(inner, m) => {
                TyKind::RawPtr(Box::new(self.resolve_ty_full_depth(*inner, depth + 1)), m)
            }
            TyKind::Tuple(tys) => TyKind::Tuple(
                tys.into_iter()
                    .map(|t| self.resolve_ty_full_depth(t, depth + 1))
                    .collect(),
            ),
            TyKind::Array(inner, n) => {
                TyKind::Array(Box::new(self.resolve_ty_full_depth(*inner, depth + 1)), n)
            }
            TyKind::Slice(inner) => {
                TyKind::Slice(Box::new(self.resolve_ty_full_depth(*inner, depth + 1)))
            }
            TyKind::Projection(self_ty, trait_def_id, assoc_name) => self
                .resolve_generic_assoc_binding(TyKind::Projection(
                    Box::new(self.resolve_ty_full_depth(*self_ty, depth + 1)),
                    trait_def_id,
                    assoc_name,
                )),
            TyKind::Adt(id, args) => TyKind::Adt(id, self.resolve_all(args, depth)),
            TyKind::FnDef(id, args) => TyKind::FnDef(id, self.resolve_all(args, depth)),
            TyKind::FnPtr(params, result) => TyKind::FnPtr(
                self.resolve_all(params, depth),
                Box::new(self.resolve_ty_full_depth(*result, depth + 1)),
            ),
            other => other,
        }
    }

    fn resolve_all(&self, types: Vec<TyKind>, depth: usize) -> Vec<TyKind> {
        types.into_iter().map(|ty| self.resolve_ty_full_depth(ty, depth + 1)).collect()
    }
}
