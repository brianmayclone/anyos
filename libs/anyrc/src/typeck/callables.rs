//! Functions as values: bounds like `F: Fn(u32) -> bool`, and closures.
use super::{InferKind, TyKind, TypeChecker};
use crate::ast::Mutability;
use crate::diagnostics::Span;
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;

/// What a function takes and gives back.
pub(super) type Signature = (Vec<TyKind>, TyKind);

impl<'a> TypeChecker<'a> {
    /// The signature that `Fn(A) -> B` asks for. The parser puts the result
    /// behind the parameters.
    fn signature_of_bound(&self, bound: &HirTraitBound) -> Option<Signature> {
        let segment = bound.path.segments.last()?;
        if !matches!(self.interner.resolve(segment.ident), "Fn" | "FnMut" | "FnOnce") {
            return None;
        }
        let mut types: Vec<TyKind> = segment
            .args
            .as_ref()?
            .args
            .iter()
            .filter_map(|arg| match arg {
                HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                _ => None,
            })
            .collect();
        let result = types.pop()?;
        Some((types, result))
    }

    /// Keeps the signatures of the type parameters that stand for functions.
    pub(super) fn note_function_bounds(&mut self, params: &[HirGenericParam]) {
        for param in params {
            let HirGenericParam::Type(name, bounds, ..) = param else { continue };
            let Some(&index) = self.current_generic_params.get(name) else { continue };
            if let Some(signature) = bounds.iter().find_map(|bound| self.signature_of_bound(bound)) {
                self.current_fn_bounds.insert(index, signature);
            }
        }
    }

    /// A call of `function` begins: whatever is given for its type parameters
    /// has to fit their signatures.
    pub(super) fn expect_functions(&mut self, function: DefId, given: &[TyKind]) {
        for (index, (params, result)) in self.fn_bounds.get(&function).cloned().unwrap_or_default() {
            let Some(ty) = given.get(index as usize) else { continue };
            if let TyKind::Infer(var) = self.shallow_resolve(ty.clone()) {
                let params = params.iter().map(|ty| self.substitute_params(ty, given)).collect();
                let result = self.substitute_params(&result, given);
                self.expected_fns.insert(var, (params, result));
            }
        }
    }

    /// The function behind an open type is known now.
    pub(super) fn meet_expectation(&mut self, (params, result): Signature, found: &TyKind, span: Span) {
        let (own_params, own_result) = match found {
            TyKind::Infer(var) => {
                self.expected_fns.insert(*var, (params, result));
                return;
            }
            TyKind::FnPtr(params, result) => (params.clone(), (**result).clone()),
            TyKind::FnDef(id, _) => match self.fn_sigs.get(id).cloned() {
                Some(signature) => signature,
                None => return,
            },
            TyKind::Param(index) => match self.current_fn_bounds.get(index).cloned() {
                Some(signature) => signature,
                None => return,
            },
            _ => return,
        };
        for (expected, own) in params.iter().zip(&own_params) {
            self.unify(expected, own, span);
        }
        self.unify(&result, &own_result, span);
    }

    /// The signature that the place of a closure asks for.
    pub(super) fn expected_signature(&self, expected: &TyKind) -> Option<Signature> {
        match self.shallow_resolve(expected.clone()) {
            TyKind::Infer(var) => self.expected_fns.get(&var).cloned(),
            TyKind::FnPtr(params, result) => Some((params, *result)),
            TyKind::Ref(inner, _) => self.expected_signature(&inner),
            _ => None,
        }
    }

    /// Checks a closure that a method of the language takes, and gives the type
    /// of its result. None if the argument is no closure with these parameters.
    pub(super) fn closure_result(&mut self, arg: &HirExpr, params: Vec<TyKind>, result: Option<TyKind>) -> Option<TyKind> {
        let HirExprKind::Closure(own, ..) = &arg.kind else { return None };
        if own.len() != params.len() {
            return None;
        }
        let ty = self.check_closure(arg, params, result);
        self.expr_types.insert(arg.id, ty.clone());
        let TyKind::FnDef(id, _) = ty else { return None };
        self.fn_sigs.get(&id).map(|(_, result)| result.clone())
    }

    pub(super) fn check_closure(
        &mut self,
        expr: &HirExpr,
        expected_params: Vec<TyKind>,
        expected_result: Option<TyKind>,
    ) -> TyKind {
        let HirExprKind::Closure(params, result, body, is_move) = &expr.kind else {
            return TyKind::Error;
        };
        let id = DefId(self.next_closure_def_id);
        self.next_closure_def_id += 1;
        self.closure_defs.insert(expr.id, id);
        let mut types = Vec::new();
        for (index, param) in params.iter().enumerate() {
            let ty = match expected_params.get(index) {
                Some(ty) => ty.clone(),
                None if matches!(param.ty, HirTy::Infer(_)) => self.fresh_infer(InferKind::General),
                None => self.hir_ty_to_ty(&param.ty),
            };
            self.bind_closure_param(param, ty.clone());
            types.push(ty);
        }
        let result = self.check_closure_body_return(result.as_deref(), expected_result, body, expr.span);
        self.fn_sigs.insert(id, (types, result));
        let captures = self.resolve.captures.get(&expr.id).cloned().unwrap_or_default();
        let captured = captures.iter().map(|variable| {
            let ty = self.local_types.get(variable).cloned().unwrap_or(TyKind::Error);
            if *is_move { ty } else { TyKind::RawPtr(Box::new(ty), Mutability::Mut) }
        });
        TyKind::FnDef(id, captured.collect())
    }

    /// A call of a value that is, or points to, something with the type of a
    /// parameter: `f(v)` with `F: Fn(u32) -> u32`.
    pub(super) fn signature_of_value(&self, ty: &TyKind) -> Option<Signature> {
        match self.shallow_resolve(ty.clone()) {
            TyKind::Param(index) => self.current_fn_bounds.get(&index).cloned(),
            TyKind::Ref(inner, _) => match self.shallow_resolve(*inner) {
                TyKind::FnPtr(params, result) => Some((params, *result)),
                TyKind::FnDef(id, _) => self.fn_sigs.get(&id).cloned(),
                inner => self.signature_of_value(&inner),
            },
            _ => None,
        }
    }

    /// Whether arguments of this method wait until its signature is known.
    pub(super) fn method_takes_function(&self, name: Symbol, base: &TyKind, inner: &TyKind) -> bool {
        self.resolve_impl_method_by_receiver(name, base, inner)
            .is_some_and(|(id, _)| self.fn_bounds.contains_key(&id))
    }

    /// The type of an argument. A closure can still be unchecked.
    pub(super) fn argument_ty(&mut self, arg: &HirExpr, param: &TyKind) -> TyKind {
        match self.expr_types.get(&arg.id) {
            Some(ty) => ty.clone(),
            None => self.check_expr_with_expected(arg, param),
        }
    }

    /// `receiver.name(args)` with a method that the program itself has.
    pub(super) fn check_impl_method(
        &mut self,
        call: &HirExpr,
        name: Symbol,
        base: &TyKind,
        inner: &TyKind,
        args: &[HirExpr],
    ) -> Option<TyKind> {
        let (method, impl_substs) = self
            .resolve_impl_method_by_receiver(name, base, inner)
            .or_else(|| self.trait_method_of_plain_type(name, inner))?;
        let (params, result, substs) = self.method_sig_for_call(method, Some(impl_substs))?;
        self.note_call_substs(call.id, method, substs);
        let params = params.get(1..).unwrap_or_default();
        if args.len() != params.len() {
            let name = self.interner.resolve(name);
            let text = format!(
                "wrong number of arguments for method {}: expected {}, found {}",
                name,
                params.len(),
                args.len(),
            );
            self.error(call.span, &text);
            return Some(result);
        }
        for (arg, param) in args.iter().zip(params) {
            let ty = self.argument_ty(arg, param);
            self.unify(param, &ty, arg.span);
        }
        Some(result)
    }
}
