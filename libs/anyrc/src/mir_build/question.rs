//! `value?`: goes on with the content, or leaves the function.
use super::MirBuilder;
use crate::diagnostics::Span;
use crate::hir::{DefId, HirExpr};
use crate::mir::*;
use crate::prelude::*;
use crate::typeck::TyKind;

impl<'a> MirBuilder<'a> {
    pub(super) fn lower_question(&mut self, expr: &HirExpr, inner: &HirExpr) -> Operand {
        let ty = self.get_expr_ty(inner);
        let value = self.lower_place(inner);
        let TyKind::Adt(id, args) = &ty else { return self.unknown_instance() };
        let is_option = self.type_def_name_is(*id, "Option");
        // `Ok` is the first variant of Result, `Some` the second one of Option.
        let good = if is_option { 1 } else { 0 };
        let (go_on, leave) = (self.push_block(), self.push_block());
        let variant = self.discriminant(value.clone(), expr.span);
        self.terminate(Terminator::SwitchInt { operand: variant, targets: vec![(good, go_on)], default: leave });

        self.current_block = leave;
        let result = self.locals[0].ty.clone();
        if let TyKind::Adt(result_id, result_args) = &result {
            let mut fields = Vec::new();
            if let (false, Some(from), Some(to)) = (is_option, args.get(1), result_args.get(1)) {
                let error = Operand::Copy(self.variant_field(&value, from, 1, expr.span));
                fields.push(self.converted_error(error, from, to, expr.span));
            }
            let variant = 1 - good as usize;
            let mut parts = vec![Operand::Constant(Constant {
                ty: TyKind::Int(crate::typeck::IntTy::I64),
                value: ConstValue::Int(variant as i128),
            })];
            parts.extend(fields);
            let left = self.alloc_temp(result.clone(), expr.span);
            self.emit_assign(
                Place::local(left),
                Rvalue::Aggregate(AggregateKind::Adt(*result_id, variant), parts),
                expr.span,
            );
            self.emit_assign(Place::local(Local(0)), Rvalue::Use(Operand::Copy(Place::local(left))), expr.span);
        }
        self.terminate(Terminator::Return);

        self.current_block = go_on;
        let content = self.get_expr_ty(expr);
        Operand::Copy(self.variant_field(&value, &content, 1, expr.span))
    }

    /// The error as the function reports it, with its own `From` if it has one.
    fn converted_error(&mut self, error: Operand, from: &TyKind, to: &TyKind, span: Span) -> Operand {
        if from == to {
            return error;
        }
        let Some((id, name)) = self.conversion(from, to) else { return error };
        let symbol = self.fn_symbol_for_def(id, name);
        let func = Operand::Constant(Constant {
            ty: TyKind::FnDef(id, Vec::new()),
            value: ConstValue::FnItem(symbol),
        });
        let dest = Place::local(self.alloc_temp(to.clone(), span));
        let target = self.push_block();
        self.terminate(Terminator::Call { func, args: vec![error], dest: dest.clone(), target });
        self.current_block = target;
        Operand::Copy(dest)
    }

    /// The `from` of `to` that takes a value of the type `from`.
    fn conversion(&self, from: &TyKind, to: &TyKind) -> Option<(DefId, crate::intern::Symbol)> {
        let of_program = self.typeck.trait_impls.values().flatten();
        of_program
            .filter(|(name, id)| {
                self.interner.resolve(*name) == "from"
                    && self.typeck.impl_self_ty_by_method.get(id) == Some(to)
                    && self.typeck.fn_sigs.get(id).is_some_and(|(params, _)| params.first() == Some(from))
            })
            .map(|(name, id)| (*id, *name))
            .min_by_key(|(id, _)| id.0)
    }
}
