//! `value.try_into()`: numbers of another type, and parts of a list as an array.
use super::MirBuilder;
use crate::ast::BinOp;
use crate::diagnostics::Span;
use crate::hir::HirExpr;
use crate::mir::*;
use crate::prelude::*;
use crate::typeck::{IntTy, TyKind};

impl<'a> MirBuilder<'a> {
    /// None if the program has its own conversion between these types.
    pub(super) fn lower_try_into(&mut self, expr: &HirExpr, receiver: &HirExpr) -> Option<Operand> {
        let result_ty = self.get_expr_ty(expr);
        let TyKind::Adt(_, args) = &result_ty else { return None };
        let target = args.first()?.clone();
        let source = self.get_expr_ty(receiver);
        let span = expr.span;
        let is_number = |ty: &TyKind| matches!(ty, TyKind::Int(_) | TyKind::Uint(_));
        if is_number(&source) && is_number(&target) {
            let value = self.lower_expr(receiver);
            let value = self.kept(source.clone(), Rvalue::Use(value), span);
            let made = self.kept(target.clone(), Rvalue::Cast(Operand::Copy(value.clone()), target.clone()), span);
            let back = self.kept(source.clone(), Rvalue::Cast(Operand::Copy(made.clone()), source.clone()), span);
            let same = self.holds(BinOp::Eq, Operand::Copy(back), Operand::Copy(value.clone()), span);
            // -1 and the largest number have the same bits.
            let below = |builder: &mut Self, place: &Place, ty: &TyKind| {
                if matches!(ty, TyKind::Uint(_)) {
                    return Operand::Constant(Constant { ty: TyKind::Bool, value: ConstValue::Bool(false) });
                }
                let zero = Operand::Constant(Constant { ty: ty.clone(), value: ConstValue::Int(0) });
                builder.holds(BinOp::Lt, Operand::Copy(place.clone()), zero, span)
            };
            let before = below(self, &value, &source);
            let after = below(self, &made, &target);
            let sign = self.holds(BinOp::Eq, before, after, span);
            return Some(self.fitting(result_ty, vec![same, sign], Operand::Copy(made), span));
        }

        let TyKind::Ref(list, _) = &source else { return None };
        let elements = match &**list {
            TyKind::Slice(of) => of,
            _ => return None,
        };
        let (count, by_ref) = match &target {
            TyKind::Array(of, count) if of == elements => (*count, false),
            TyKind::Ref(_, crate::ast::Mutability::Mut)
                if matches!(source, TyKind::Ref(_, crate::ast::Mutability::Immutable)) => return None,
            TyKind::Ref(of, _) => match &**of {
                TyKind::Array(of, count) if of == elements => (*count, true),
                _ => return None,
            },
            _ => return None,
        };
        let list = self.lower_expr(receiver);
        let list = self.kept(source.clone(), Rvalue::Use(list), span);
        // The second word of a slice reference is its runtime length.
        let mut length = list.clone();
        length.projections.push(Projection::Field(1));
        let fits = self.holds(BinOp::Eq, Operand::Copy(length), self.const_usize(count as u128), span);
        let array = TyKind::Array(elements.clone(), count);
        let address_ty = if by_ref {
            target
        } else {
            TyKind::Ref(Box::new(array), crate::ast::Mutability::Immutable)
        };
        let address = self.kept(address_ty.clone(), Rvalue::Cast(Operand::Copy(list), address_ty), span);
        // Reading the elements is only right if they are all there.
        if by_ref {
            return Some(self.fitting(result_ty, vec![fits], Operand::Copy(address), span));
        }
        let mut elements = address;
        elements.projections.push(Projection::Deref);
        Some(self.fitting(result_ty, vec![fits], Operand::Copy(elements), span))
    }

    fn kept(&mut self, ty: TyKind, value: Rvalue, span: Span) -> Place {
        let place = Place::local(self.alloc_temp(ty, span));
        self.emit_assign(place.clone(), value, span);
        place
    }

    fn holds(&mut self, op: BinOp, left: Operand, right: Operand, span: Span) -> Operand {
        Operand::Copy(self.kept(TyKind::Bool, Rvalue::BinaryOp(op, left, right), span))
    }

    /// `Ok(value)` if all conditions hold, otherwise `Err(())`.
    fn fitting(&mut self, ty: TyKind, conditions: Vec<Operand>, value: Operand, span: Span) -> Operand {
        let TyKind::Adt(id, _) = &ty else { return self.unknown_instance() };
        let id = *id;
        let result = Place::local(self.alloc_temp(ty, span));
        let (fail, end) = (self.push_block(), self.push_block());
        for condition in conditions {
            self.continue_if(condition, fail);
        }
        for (block, variant, value) in [
            (self.current_block, 0, value),
            (fail, 1, Operand::Constant(Constant { ty: TyKind::Unit, value: ConstValue::Unit })),
        ] {
            self.current_block = block;
            let number = Constant { ty: TyKind::Int(IntTy::I64), value: ConstValue::Int(variant as i128) };
            let parts = vec![Operand::Constant(number), value];
            self.emit_assign(result.clone(), Rvalue::Aggregate(AggregateKind::Adt(id, variant), parts), span);
            self.terminate(Terminator::Goto(end));
        }
        self.current_block = end;
        Operand::Copy(result)
    }
}
