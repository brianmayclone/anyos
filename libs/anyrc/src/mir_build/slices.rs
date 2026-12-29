//! Slices and text: values that consist of an address and a length.
//!
//! A reference to a slice has two parts, field 0 is the address of the first
//! element and field 1 the number of elements. A reference to an array has
//! only the address, the length is part of the type. `add_lengths` completes
//! it wherever a slice is expected.
use super::MirBuilder;
use crate::ast::{BinOp, Mutability};
use crate::codegen::layout::Layouts;
use crate::hir::*;
use crate::diagnostics::Span;
use crate::mir::*;
use crate::prelude::*;
use crate::trait_lookup::subst_ty;
use crate::typeck::{TyKind, TypeckResult, UintTy};

const USIZE: TyKind = TyKind::Uint(UintTy::Usize);

/// The parts of a slice, an array or a text.
struct Parts {
    start: Operand,
    len: Operand,
    elem: TyKind,
}

fn without_parens(expr: &HirExpr) -> &HirExpr {
    match &expr.kind {
        HirExprKind::Paren(inner) => without_parens(inner),
        _ => expr,
    }
}

fn is_range(expr: &HirExpr) -> bool {
    matches!(without_parens(expr).kind, HirExprKind::Range(..))
}


impl<'a> MirBuilder<'a> {
    fn is_sequence(ty: &TyKind) -> bool {
        match ty {
            TyKind::Ref(inner, _) => Self::is_sequence(inner),
            _ => matches!(ty, TyKind::Slice(_) | TyKind::Array(..) | TyKind::Str),
        }
    }

    fn slice_parts(&mut self, expr: &HirExpr) -> Option<Parts> {
        let mut ty = self.get_expr_ty(expr);
        if !Self::is_sequence(&ty) {
            return None;
        }
        let mut place = self.lower_place(expr);
        while let TyKind::Ref(inner, _) = ty {
            place.projections.push(Projection::Deref);
            ty = *inner;
        }
        let elem = match &ty {
            TyKind::Slice(elem) | TyKind::Array(elem, _) => (**elem).clone(),
            _ => TyKind::Uint(UintTy::U8),
        };
        let (start, len) = self.parts_of_place(place, &ty, expr.span)?;
        Some(Parts { start, len, elem })
    }

    /// The address and the length of the slice, array or text at this place.
    pub(super) fn parts_of_place(&mut self, place: Place, ty: &TyKind, span: Span) -> Option<(Operand, Operand)> {
        if let TyKind::Array(elem, len) = ty {
            let start = self.address_of(place, TyKind::RawPtr(elem.clone(), Mutability::Mut), span);
            return Some((start, self.const_usize(*len as u128)));
        }
        let whole = TyKind::Ref(Box::new(ty.clone()), Mutability::Immutable);
        let Operand::Copy(whole) = self.address_of(place, whole, span) else { return None };
        let part = |index| {
            let mut part = whole.clone();
            part.projections.push(Projection::Field(index));
            Operand::Copy(part)
        };
        Some((part(0), part(1)))
    }

    /// The address of a place as a value of the type `ty`. The address of what
    /// a reference points to is that reference with all of its parts.
    pub(super) fn address_of(&mut self, mut place: Place, ty: TyKind, span: Span) -> Operand {
        let address = self.alloc_temp(ty, span);
        let value = if place.projections.last() == Some(&Projection::Deref) {
            place.projections.pop();
            Rvalue::Use(Operand::Copy(place))
        } else {
            Rvalue::Ref(BorrowKind::Shared, place)
        };
        self.emit_assign(Place::local(address), value, span);
        Operand::Copy(Place::local(address))
    }

    /// The part of a slice that a range names, as a reference of type `ty`.
    fn part_of_slice(&mut self, parts: Parts, range: &HirExpr, ty: TyKind) -> Option<Operand> {
        let HirExprKind::Range(start, end, inclusive) = &without_parens(range).kind else { return None };
        let (first, len) = self.lower_slice_range_bounds(
            start.as_deref(),
            end.as_deref(),
            *inclusive,
            parts.len,
            range.span,
        );
        let start = self.element_address(parts.start, first, &parts.elem, range.span);
        let part = self.alloc_temp(ty, range.span);
        self.emit_assign(
            Place::local(part),
            Rvalue::Aggregate(AggregateKind::Tuple, vec![start, len?]),
            range.span,
        );
        Some(Operand::Copy(Place::local(part)))
    }

    pub(super) fn element_address(&mut self, start: Operand, index: Operand, elem: &TyKind, span: Span) -> Operand {
        let size = self.estimate_ty_size(elem).max(1);
        let distance = match size {
            1 => index,
            _ => self.lower_usize_binop(BinOp::Mul, index, self.const_usize(size as u128), span),
        };
        self.lower_usize_binop(BinOp::Add, start, distance, span)
    }

    /// `base[index]`
    pub(super) fn index_place(&mut self, base: &HirExpr, index: &HirExpr, span: Span) -> Place {
        if is_range(index) {
            if let Some(parts) = self.slice_parts(base) {
                let of = match Self::peel_refs(&self.get_expr_ty(base)) {
                    TyKind::Str => TyKind::Str,
                    _ => TyKind::Slice(Box::new(parts.elem.clone())),
                };
                let ty = TyKind::Ref(Box::new(of), Mutability::Mut);
                if let Some(Operand::Copy(mut part)) = self.part_of_slice(parts, index, ty) {
                    part.projections.push(Projection::Deref);
                    return part;
                }
            }
        }
        let mut place = self.lower_place(base);
        let mut ty = self.get_expr_ty(base);
        while let TyKind::Ref(inner, _) = ty {
            place.projections.push(Projection::Deref);
            ty = *inner;
        }
        let value = self.lower_expr(index);
        let local = self.alloc_temp(self.get_expr_ty(index), span);
        self.emit_assign(Place::local(local), Rvalue::Use(value), span);
        if let TyKind::Adt(id, params) = &ty {
            if let [elem] = params.as_slice() {
                if self.resolve.intrinsic_fns.get(id).is_some_and(|path| path == "Vec")
                    && !is_range(index)
                {
                    return self.vec_element(place, local, elem, span);
                }
            }
        }
        place.projections.push(Projection::Index(local));
        place
    }

    /// The methods of slices, arrays and text that only work with their parts.
    pub(super) fn lower_slice_method(
        &mut self,
        expr: &HirExpr,
        recv: &HirExpr,
        name: &str,
        args: &[HirExpr],
    ) -> Option<Operand> {
        if !matches!(
            (name, args.len()),
            ("len" | "is_empty" | "as_ptr" | "as_mut_ptr" | "as_bytes" | "as_slice", 0)
                | ("get_unchecked" | "get_unchecked_mut", 1)
        ) {
            return None;
        }
        let parts = self.slice_parts(recv)?;
        let ty = self.get_expr_ty(expr);
        let value = match name {
            "len" => return Some(parts.len),
            "is_empty" => Rvalue::BinaryOp(BinOp::Eq, parts.len, self.const_usize(0)),
            "as_ptr" | "as_mut_ptr" => Rvalue::Use(parts.start),
            "as_bytes" | "as_slice" => {
                Rvalue::Aggregate(AggregateKind::Tuple, vec![parts.start, parts.len])
            }
            _ if is_range(&args[0]) => return self.part_of_slice(parts, &args[0], ty),
            _ => {
                let index = self.lower_expr(&args[0]);
                Rvalue::Use(self.element_address(parts.start, index, &parts.elem, expr.span))
            }
        };
        let result = self.alloc_temp(ty, expr.span);
        self.emit_assign(Place::local(result), value, expr.span);
        Some(Operand::Copy(Place::local(result)))
    }
}

/// Adds the length wherever a reference to an array becomes one to a slice.
pub(super) fn add_lengths(body: &mut MirBody, typeck: &TypeckResult) {
    let layouts = &typeck.layouts;
    let mut locals = core::mem::take(&mut body.locals);
    for block in &mut body.basic_blocks {
        let mut statements = Vec::with_capacity(block.statements.len());
        for mut statement in core::mem::take(&mut block.statements) {
            if let StatementKind::Assign(place, value) = &mut statement.kind {
                let expected = place_ty(&locals, layouts, place);
                match value {
                    Rvalue::Use(operand) | Rvalue::Cast(operand, _) => {
                        if let Some(whole) = with_length(&locals, layouts, operand, &expected) {
                            *value = whole;
                        }
                    }
                    Rvalue::Aggregate(AggregateKind::Adt(id, _), operands)
                        if layouts.structs.contains_key(id) =>
                    {
                        for (index, operand) in operands.iter_mut().enumerate() {
                            let field = layouts.field_type(&expected, index);
                            complete(&mut locals, layouts, operand, &field, statement.span, &mut statements);
                        }
                    }
                    _ => {}
                }
            }
            statements.push(statement);
        }
        if let Terminator::Call { func: Operand::Constant(func), args, .. } = &mut block.terminator {
            if let TyKind::FnDef(id, substs) = &func.ty {
                let params = typeck.fn_sigs.get(id).map(|(params, _)| params.as_slice()).unwrap_or(&[]);
                for (operand, param) in args.iter_mut().zip(params) {
                    let expected = typeck.instance_ty(param, substs);
                    complete(&mut locals, layouts, operand, &expected, Span::dummy(), &mut statements);
                }
            }
        }
        block.statements = statements;
    }
    body.locals = locals;
}

/// Puts the completed value into a variable of its own if it needs a length.
fn complete(
    locals: &mut Vec<LocalDecl>,
    layouts: &Layouts,
    operand: &mut Operand,
    expected: &TyKind,
    span: Span,
    statements: &mut Vec<Statement>,
) {
    let Some(value) = with_length(locals, layouts, operand, expected) else { return };
    let local = Local(locals.len());
    locals.push(LocalDecl { ty: expected.clone(), mutability: Mutability::Immutable, name: None, span });
    statements.push(Statement { kind: StatementKind::Assign(Place::local(local), value), span });
    *operand = Operand::Copy(Place::local(local));
}

fn with_length(locals: &[LocalDecl], layouts: &Layouts, operand: &Operand, expected: &TyKind) -> Option<Rvalue> {
    let (TyKind::Ref(to, _) | TyKind::RawPtr(to, _)) = expected else { return None };
    let TyKind::Slice(_) = **to else { return None };
    let ty = match operand {
        Operand::Copy(place) | Operand::Move(place) => place_ty(locals, layouts, place),
        Operand::Constant(constant) => constant.ty.clone(),
        Operand::Ref(..) => return None,
    };
    let (TyKind::Ref(from, _) | TyKind::RawPtr(from, _)) = ty else { return None };
    let TyKind::Array(_, len) = *from else { return None };
    let len = Constant { ty: USIZE, value: ConstValue::Uint(len as u128) };
    Some(Rvalue::Aggregate(AggregateKind::Tuple, vec![operand.clone(), Operand::Constant(len)]))
}

fn place_ty(locals: &[LocalDecl], layouts: &Layouts, place: &Place) -> TyKind {
    layouts.place_type(&locals[place.local.0].ty, &place.projections)
}
