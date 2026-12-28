//! `==` and `!=` for values that are more than one number.
use super::MirBuilder;
use crate::ast::BinOp;
use crate::diagnostics::Span;
use crate::hir::HirExpr;
use crate::mir::*;
use crate::prelude::*;
use crate::typeck::{TyKind, UintTy};

type Typed<'b> = (&'b Place, &'b TyKind);

impl<'a> MirBuilder<'a> {
    fn is_plain(&self, ty: &TyKind) -> bool {
        match ty {
            TyKind::Ref(..) | TyKind::Tuple(_) | TyKind::Array(..) | TyKind::Slice(_) | TyKind::Str => false,
            TyKind::Adt(id, _) => {
                let layouts = &self.typeck.layouts;
                let has_fields = |variants: &Vec<Vec<TyKind>>| variants.iter().any(|fields| !fields.is_empty());
                !layouts.structs.contains_key(id) && !layouts.enums.get(id).is_some_and(has_fields)
            }
            _ => true,
        }
    }

    /// `left == right`. None if comparing two numbers is all it takes.
    pub(super) fn lower_equality(&mut self, op: BinOp, left: &HirExpr, right: &HirExpr, span: Span) -> Option<Operand> {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return None;
        }
        let (left_ty, right_ty) = (self.get_expr_ty(left), self.get_expr_ty(right));
        if self.is_plain(&left_ty) || self.is_plain(&right_ty) {
            return None;
        }
        let left = self.lower_place(left);
        let right = self.lower_place(right);
        let equal = self.equal((&left, &left_ty), (&right, &right_ty), span);
        if op == BinOp::Eq {
            return Some(equal);
        }
        Some(self.compared(BinOp::Eq, equal, self.const_usize(0), span))
    }

    /// One side of an operator. `&5 + 1` calculates with the 5.
    pub(super) fn lower_number(&mut self, expr: &HirExpr) -> Operand {
        let mut ty = self.get_expr_ty(expr);
        if !matches!(ty, TyKind::Ref(..)) {
            return self.lower_expr(expr);
        }
        let mut place = self.lower_place(expr);
        while let TyKind::Ref(of, _) = ty {
            place.projections.push(Projection::Deref);
            ty = *of;
        }
        Operand::Copy(place)
    }

    fn compared(&mut self, op: BinOp, left: Operand, right: Operand, span: Span) -> Operand {
        let result = self.alloc_temp(TyKind::Bool, span);
        self.emit_assign(Place::local(result), Rvalue::BinaryOp(op, left, right), span);
        Operand::Copy(Place::local(result))
    }

    /// Whether two values are the same, as a bool.
    pub(super) fn equal(&mut self, left: Typed, right: Typed, span: Span) -> Operand {
        let result = self.alloc_temp(TyKind::Bool, span);
        let (different, end) = (self.push_block(), self.push_block());
        self.continue_if_equal(left, right, different, span);
        for (block, value) in [(self.current_block, true), (different, false)] {
            self.current_block = block;
            let value = Operand::Constant(Constant { ty: TyKind::Bool, value: ConstValue::Bool(value) });
            self.emit_assign(Place::local(result), Rvalue::Use(value), span);
            self.terminate(Terminator::Goto(end));
        }
        self.current_block = end;
        Operand::Copy(Place::local(result))
    }

    fn continue_if_equal(&mut self, (left, left_ty): Typed, (right, right_ty): Typed, different: BlockId, span: Span) {
        let step = |place: &Place, step: Projection| {
            let mut place = place.clone();
            place.projections.push(step);
            place
        };
        if let TyKind::Ref(of, _) = left_ty {
            return self.continue_if_equal((&step(left, Projection::Deref), of), (right, right_ty), different, span);
        }
        if let TyKind::Ref(of, _) = right_ty {
            return self.continue_if_equal((left, left_ty), (&step(right, Projection::Deref), of), different, span);
        }
        match left_ty {
            TyKind::Array(..) | TyKind::Slice(_) | TyKind::Str => {
                self.continue_if_same_elements((left, left_ty), (right, right_ty), different, span);
            }
            TyKind::Tuple(parts) => {
                for (index, ty) in parts.iter().enumerate() {
                    let (left, right) = (step(left, Projection::Field(index)), step(right, Projection::Field(index)));
                    self.continue_if_equal((&left, ty), (&right, ty), different, span);
                }
            }
            TyKind::Adt(id, _) if !self.is_plain(left_ty) => {
                if let Some(result) = self.own_equality(left, left_ty, right, right_ty, span) {
                    return self.continue_if(result, different);
                }
                if let Some(fields) = self.typeck.layouts.structs.get(id).map(|fields| fields.len()) {
                    for index in 0..fields {
                        let ty = self.typeck.layouts.field_type(left_ty, index);
                        let (left, right) = (step(left, Projection::Field(index)), step(right, Projection::Field(index)));
                        self.continue_if_equal((&left, &ty), (&right, &ty), different, span);
                    }
                    return;
                }
                self.continue_if_same_variant(left, right, left_ty, different, span);
            }
            _ => {
                let same = self.compared(BinOp::Eq, Operand::Copy(left.clone()), Operand::Copy(right.clone()), span);
                self.continue_if(same, different);
            }
        }
    }

    fn continue_if_same_variant(&mut self, left: &Place, right: &Place, ty: &TyKind, different: BlockId, span: Span) {
        let number = self.discriminant(left.clone(), span);
        let other = self.discriminant(right.clone(), span);
        let same = self.compared(BinOp::Eq, number.clone(), other, span);
        self.continue_if(same, different);
        let TyKind::Adt(id, _) = ty else { return };
        let counts: Vec<usize> = match self.typeck.layouts.enums.get(id) {
            Some(variants) => variants.iter().map(|fields| fields.len()).collect(),
            None => return,
        };
        let (switch, end) = (self.current_block, self.push_block());
        let mut targets = Vec::new();
        for (variant, count) in counts.into_iter().enumerate().filter(|(_, count)| *count > 0) {
            let block = self.push_block();
            targets.push((variant as u128, block));
            self.current_block = block;
            for index in 0..count {
                let ty = self.variant_field_ty(ty, variant, index);
                let left = self.variant_field(left, &ty, index, span);
                let right = self.variant_field(right, &ty, index, span);
                self.continue_if_equal((&left, &ty), (&right, &ty), different, span);
            }
            self.terminate(Terminator::Goto(end));
        }
        self.blocks[switch.0].terminator = Terminator::SwitchInt { operand: number, targets, default: end };
        self.current_block = end;
    }

    fn continue_if_same_elements(&mut self, left: Typed, right: Typed, different: BlockId, span: Span) {
        let elem = |ty: &TyKind| match ty {
            TyKind::Array(elem, _) | TyKind::Slice(elem) => (**elem).clone(),
            _ => TyKind::Uint(UintTy::U8),
        };
        let (left_elem, right_elem) = (elem(left.1), elem(right.1));
        let Some((left, len)) = self.parts_of_place(left.0.clone(), left.1, span) else { return };
        let Some((right, other)) = self.parts_of_place(right.0.clone(), right.1, span) else { return };
        let same = self.compared(BinOp::Eq, len.clone(), other, span);
        self.continue_if(same, different);
        let index = self.alloc_temp(TyKind::Uint(UintTy::Usize), span);
        self.emit_assign(Place::local(index), Rvalue::Use(self.const_usize(0)), span);
        let (head, end) = (self.push_block(), self.push_block());
        self.terminate(Terminator::Goto(head));
        self.current_block = head;
        let more = self.compared(BinOp::Lt, Operand::Copy(Place::local(index)), len, span);
        self.continue_if(more, end);
        let left = self.element(left, index, &left_elem, span);
        let right = self.element(right, index, &right_elem, span);
        self.continue_if_equal((&left, &left_elem), (&right, &right_elem), different, span);
        let next = self.lower_usize_binop(BinOp::Add, Operand::Copy(Place::local(index)), self.const_usize(1), span);
        self.emit_assign(Place::local(index), Rvalue::Use(next), span);
        self.terminate(Terminator::Goto(head));
        self.current_block = end;
    }

    fn element(&mut self, start: Operand, index: Local, elem: &TyKind, span: Span) -> Place {
        let address = self.element_address(start, Operand::Copy(Place::local(index)), elem, span);
        let ty = TyKind::RawPtr(Box::new(elem.clone()), crate::ast::Mutability::Mut);
        let pointer = self.alloc_temp(ty, span);
        self.emit_assign(Place::local(pointer), Rvalue::Use(address), span);
        Place { local: pointer, projections: vec![Projection::Deref] }
    }

    /// The result of the function `eq` that the program wrote for this type.
    fn own_equality(
        &mut self,
        left: &Place,
        left_ty: &TyKind,
        right: &Place,
        right_ty: &TyKind,
        span: Span,
    ) -> Option<Operand> {
        let name = self.interner.lookup("eq")?;
        let id = self.typeck.trait_method_of(left_ty, name)?;
        let symbol = self.fn_symbol_for_def(id, name);
        let args = [(left, left_ty), (right, right_ty)].map(|(place, ty)| {
            let ty = TyKind::Ref(Box::new(ty.clone()), crate::ast::Mutability::Immutable);
            self.address_of(place.clone(), ty, span)
        });
        let substs = match left_ty {
            TyKind::Adt(_, args) => args.clone(),
            _ => Vec::new(),
        };
        let result = self.alloc_temp(TyKind::Bool, span);
        let next = self.push_block();
        self.terminate(Terminator::Call {
            func: Operand::Constant(Constant { ty: TyKind::FnDef(id, substs), value: ConstValue::FnItem(symbol) }),
            args: args.to_vec(),
            dest: Place::local(result),
            target: next,
        });
        self.current_block = next;
        Some(Operand::Copy(Place::local(result)))
    }
}
