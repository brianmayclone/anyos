//! Closures and calls of values.
//!
//! The value of a function is the address of its code. A closure that uses
//! variables around it is that address followed by these variables, or by
//! pointers to them if it does not own them. Its code gets a pointer to this
//! value as an additional first parameter.
use super::MirBuilder;
use crate::ast::Mutability;
use crate::diagnostics::Span;
use crate::hir::*;
use crate::mir::*;
use crate::prelude::*;
use crate::trait_lookup::subst_ty;
use crate::typeck::TyKind;
use anyos_std::collections::HashMap;

fn pointer_to(ty: TyKind) -> TyKind {
    TyKind::RawPtr(Box::new(ty), Mutability::Mut)
}

impl<'a> MirBuilder<'a> {
    /// The place of a variable that this name means.
    pub(super) fn variable(&self, name: HirId) -> Option<Place> {
        self.variable_place(self.resolve.resolutions.get(&name)?)
    }

    fn variable_place(&self, variable: &DefId) -> Option<Place> {
        let own = || self.var_map.get(variable).map(|local| Place::local(*local));
        self.captured.get(variable).cloned().or_else(own)
    }

    pub(super) fn lower_closure(&mut self, expr: &HirExpr, params: &[HirParam], body: &HirExpr, is_move: bool) -> Operand {
        let name = format!("{}::__closure_{}", self.interner.resolve(self.symbol), self.closure_counter);
        self.closure_counter += 1;
        let symbol = self.interner.intern(&name);
        let ty = self.get_expr_ty(expr);
        let captures = self.resolve.captures.get(&expr.id).cloned().unwrap_or_default();
        self.lower_closure_body(symbol, expr, &ty, &captures, params, body, is_move);
        let code = Operand::Constant(Constant {
            ty: TyKind::FnDef(self.typeck.closure_defs[&expr.id], Vec::new()),
            value: ConstValue::FnItem(symbol),
        });
        let TyKind::FnDef(_, captured) = &ty else { return code };
        if captures.is_empty() {
            return code;
        }
        let captured = captured.clone();
        let value = self.alloc_temp(ty, expr.span);
        let part = |index| Place { local: value, projections: vec![Projection::Field(index)] };
        self.emit_assign(part(0), Rvalue::Use(code), expr.span);
        for (index, (variable, ty)) in captures.iter().zip(captured).enumerate() {
            let Some(place) = self.variable_place(variable) else { continue };
            let content = if is_move { Operand::Copy(place) } else { self.address_of(place, ty, expr.span) };
            self.emit_assign(part(1 + index), Rvalue::Use(content), expr.span);
        }
        Operand::Copy(Place::local(value))
    }

    fn lower_closure_body(
        &mut self,
        symbol: crate::intern::Symbol,
        expr: &HirExpr,
        ty: &TyKind,
        captures: &[DefId],
        params: &[HirParam],
        body: &HirExpr,
        is_move: bool,
    ) {
        let signature = self.typeck.closure_defs.get(&expr.id).and_then(|id| self.typeck.fn_sigs.get(id));
        let (types, result) = match signature {
            Some((params, result)) => {
                let params: Vec<TyKind> = params.iter().map(|ty| subst_ty(ty, self.substs)).collect();
                (params, subst_ty(result, self.substs))
            }
            None => (Vec::new(), TyKind::Unit),
        };
        let blocks = core::mem::take(&mut self.blocks);
        let locals = core::mem::take(&mut self.locals);
        let block = self.current_block;
        let variables = core::mem::take(&mut self.var_map);
        let captured = core::mem::take(&mut self.captured);
        self.current_block = self.push_block();
        self.alloc_local(result, None, Span::dummy());
        if !captures.is_empty() {
            let own = self.alloc_local(pointer_to(ty.clone()), None, expr.span);
            for (index, variable) in captures.iter().enumerate() {
                let mut projections = vec![Projection::Deref, Projection::Field(1 + index)];
                if !is_move {
                    projections.push(Projection::Deref);
                }
                self.captured.insert(*variable, Place { local: own, projections });
            }
        }
        let given: Vec<(Local, TyKind)> = params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                let ty = types.get(index).cloned().unwrap_or(TyKind::Error);
                (self.alloc_local(ty.clone(), None, param.span), ty)
            })
            .collect();
        let arg_count = self.locals.len() - 1;
        for (param, (local, ty)) in params.iter().zip(given) {
            self.bind_names(&param.pat, Place::local(local), &ty, param.span);
        }
        let result = self.lower_expr(body);
        self.emit_assign(Place::local(Local(0)), Rvalue::Use(result), expr.span);
        self.terminate(Terminator::Return);
        self.extra_bodies.push(MirBody {
            basic_blocks: core::mem::replace(&mut self.blocks, blocks),
            locals: core::mem::replace(&mut self.locals, locals),
            arg_count,
            name: symbol,
            span: expr.span,
            no_mangle: false,
        });
        self.current_block = block;
        self.var_map = variables;
        self.captured = captured;
    }

    /// `f(args)` where `f` is a value and not the name of a function.
    pub(super) fn lower_value_call(&mut self, call: &HirExpr, callee: &HirExpr, args: &[HirExpr]) -> Option<Operand> {
        let mut callee = callee;
        while let HirExprKind::Paren(inner) = &callee.kind {
            callee = inner;
        }
        let is_name = matches!(callee.kind, HirExprKind::Path(_) | HirExprKind::QualifiedPath(_));
        if is_name && self.variable(callee.id).is_none() {
            return None;
        }
        let mut ty = self.get_expr_ty(callee);
        let mut steps = Vec::new();
        while let TyKind::Ref(inner, _) = ty {
            steps.push(Projection::Deref);
            ty = *inner;
        }
        let has_variables = match &ty {
            TyKind::FnDef(_, captured) => !captured.is_empty(),
            TyKind::FnPtr(..) => false,
            _ => return None,
        };
        let mut place = self.lower_place(callee);
        place.projections.extend(steps);
        let mut given = Vec::new();
        let func = if has_variables {
            given.push(self.address_of(place.clone(), pointer_to(ty), call.span));
            place.projections.push(Projection::Field(0));
            Operand::Copy(place)
        } else {
            Operand::Copy(place)
        };
        given.extend(args.iter().map(|arg| self.lower_expr(arg)).collect::<Vec<_>>());
        let dest = Place::local(self.alloc_temp(self.get_expr_ty(call), call.span));
        let target = self.push_block();
        self.terminate(Terminator::Call { func, args: given, dest: dest.clone(), target });
        self.current_block = target;
        Some(Operand::Copy(dest))
    }
}

pub(super) type Captured = HashMap<DefId, Place>;
