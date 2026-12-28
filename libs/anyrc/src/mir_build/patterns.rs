//! Patterns: whether a value fits, and the names it is bound to.
//!
//! The tests of a pattern follow each other in one chain of blocks. The first
//! one that does not fit leaves it for the block `fail`.
use super::MirBuilder;
use crate::ast::{BinOp, Literal, Mutability};
use crate::diagnostics::Span;
use crate::hir::*;
use crate::intern::Symbol;
use crate::mir::*;
use crate::prelude::*;
use crate::trait_lookup::subst_ty;
use crate::typeck::{IntTy, TyKind, UintTy};
use anyos_std::collections::HashMap;

/// What a pattern is compared with.
#[derive(Clone)]
struct Subject {
    place: Place,
    ty: TyKind,
    /// The names become references of this kind, because the pattern looks
    /// through one.
    by_ref: Option<Mutability>,
}

/// The names of one arm. The alternatives of `a | b` share them.
type Names = HashMap<Symbol, Local>;

impl<'a> MirBuilder<'a> {
    pub(super) fn lower_match(&mut self, expr: &HirExpr, value: &HirExpr, arms: &[HirMatchArm]) -> Operand {
        let ty = self.get_expr_ty(value);
        let place = self.lower_place(value);
        let result = self.alloc_temp(self.get_expr_ty(expr), expr.span);
        let end = self.push_block();
        for arm in arms {
            let next = self.push_block();
            let subject = Subject { place: place.clone(), ty: ty.clone(), by_ref: None };
            self.fit(&arm.pat, subject, next, &mut Names::new(), arm.span);
            if let Some(guard) = &arm.guard {
                let fits = self.lower_expr(guard);
                self.continue_if(fits, next);
            }
            let value = self.lower_expr(&arm.body);
            self.emit_assign(Place::local(result), Rvalue::Use(value), arm.span);
            self.terminate(Terminator::Goto(end));
            self.current_block = next;
        }
        // The arms cover every value.
        self.terminate(Terminator::Unreachable);
        self.current_block = end;
        Operand::Copy(Place::local(result))
    }

    /// Binds the names of a pattern that fits every value.
    pub(super) fn bind_names(&mut self, pat: &HirPattern, place: Place, ty: &TyKind, span: Span) {
        let never = self.push_block();
        let subject = Subject { place, ty: ty.clone(), by_ref: None };
        self.fit(pat, subject, never, &mut Names::new(), span);
    }

    /// Goes on in a new block if the condition is true, and to `fail` if not.
    pub(super) fn continue_if(&mut self, condition: Operand, fail: BlockId) {
        let next = self.push_block();
        self.terminate(Terminator::SwitchInt { operand: condition, targets: vec![(0, fail)], default: next });
        self.current_block = next;
    }

    /// `left && right` and `left || right`: the right side only runs if it decides.
    pub(super) fn lower_logical(&mut self, op: BinOp, left: &HirExpr, right: &HirExpr, span: Span) -> Operand {
        let result = self.alloc_temp(TyKind::Bool, span);
        let left = self.lower_expr(left);
        self.emit_assign(Place::local(result), Rvalue::Use(left), span);
        let (more, end) = (self.push_block(), self.push_block());
        let (if_zero, otherwise) = if op == BinOp::And { (end, more) } else { (more, end) };
        self.terminate(Terminator::SwitchInt {
            operand: Operand::Copy(Place::local(result)),
            targets: vec![(0, if_zero)],
            default: otherwise,
        });
        self.current_block = more;
        let right = self.lower_expr(right);
        self.emit_assign(Place::local(result), Rvalue::Use(right), span);
        self.terminate(Terminator::Goto(end));
        self.current_block = end;
        Operand::Copy(Place::local(result))
    }

    /// The number of a variant of the enum `ty`.
    pub(super) fn variant_of(&self, ty: &TyKind, name: Symbol) -> Option<usize> {
        let TyKind::Adt(id, _) = ty else { return None };
        match self.typeck.enum_variants.get(id) {
            Some(variants) => variants.iter().position(|(variant, _)| *variant == name),
            None => self.known_enum_variant_index(*id, name),
        }
    }

    fn compare(&mut self, op: BinOp, left: Operand, right: Operand, span: Span) -> Operand {
        let result = self.alloc_temp(TyKind::Bool, span);
        self.emit_assign(Place::local(result), Rvalue::BinaryOp(op, left, right), span);
        Operand::Copy(Place::local(result))
    }

    /// The number of the variant that an enum has now.
    pub(super) fn discriminant(&mut self, place: Place, span: Span) -> Operand {
        let number = self.alloc_temp(TyKind::Int(IntTy::I64), span);
        self.emit_assign(Place::local(number), Rvalue::Discriminant(place), span);
        Operand::Copy(Place::local(number))
    }

    fn fit_variant(&mut self, subject: &Subject, variant: usize, fail: BlockId, span: Span) {
        let now = self.discriminant(subject.place.clone(), span);
        let wanted = Operand::Constant(Constant {
            ty: TyKind::Int(IntTy::I64),
            value: ConstValue::Int(variant as i128),
        });
        let fits = self.compare(BinOp::Eq, now, wanted, span);
        self.continue_if(fits, fail);
    }

    /// Follows the references that the pattern does not mention.
    fn look_through(&self, mut subject: Subject) -> Subject {
        while let TyKind::Ref(inner, mutability) = subject.ty {
            subject.place.projections.push(Projection::Deref);
            subject.ty = *inner;
            subject.by_ref = match (subject.by_ref, mutability) {
                (Some(Mutability::Immutable), _) | (_, Mutability::Immutable) => Some(Mutability::Immutable),
                _ => Some(Mutability::Mut),
            };
        }
        subject
    }

    /// The type of a field in the variant of an enum.
    pub(super) fn variant_field_ty(&self, ty: &TyKind, variant: usize, index: usize) -> TyKind {
        let TyKind::Adt(id, args) = ty else { return TyKind::Error };
        self.typeck
            .layouts
            .enums
            .get(id)
            .and_then(|variants| variants.get(variant)?.get(index))
            .map_or(TyKind::Error, |field| subst_ty(field, args))
    }

    /// A field of a variant. Its type is only known together with the variant,
    /// so it is reached with a pointer of the right type.
    pub(super) fn variant_field(&mut self, of: &Place, ty: &TyKind, index: usize, span: Span) -> Place {
        let mut field = of.clone();
        field.projections.push(Projection::Field(1 + index));
        let pointer = self.alloc_temp(TyKind::RawPtr(Box::new(ty.clone()), Mutability::Mut), span);
        self.emit_assign(Place::local(pointer), Rvalue::Ref(BorrowKind::Mutable, field), span);
        Place { local: pointer, projections: vec![Projection::Deref] }
    }

    /// Fits the patterns to fields of a tuple, a struct or a variant. `..` in
    /// the middle leaves out as many fields as needed.
    fn fit_fields(
        &mut self,
        pats: &[HirPattern],
        subject: &Subject,
        variant: Option<usize>,
        fail: BlockId,
        names: &mut Names,
        span: Span,
    ) {
        let count = match (&subject.ty, variant) {
            (TyKind::Tuple(parts), _) => parts.len(),
            (TyKind::Adt(id, _), Some(variant)) => {
                self.typeck.layouts.enums.get(id).and_then(|all| all.get(variant)).map_or(0, |fields| fields.len())
            }
            (TyKind::Adt(id, _), None) => self.typeck.layouts.structs.get(id).map_or(0, |fields| fields.len()),
            _ => 0,
        };
        let mut index = 0;
        for (position, pat) in pats.iter().enumerate() {
            if let HirPattern::Rest(_) = pat {
                index = count.saturating_sub(pats.len() - position - 1);
                continue;
            }
            self.fit_field(pat, subject, variant, index, fail, names, span);
            index += 1;
        }
    }

    fn fit_field(
        &mut self,
        pat: &HirPattern,
        subject: &Subject,
        variant: Option<usize>,
        index: usize,
        fail: BlockId,
        names: &mut Names,
        span: Span,
    ) {
        if let HirPattern::Wildcard(_) = pat {
            return;
        }
        let (place, ty) = match variant {
            Some(variant) => {
                let ty = self.variant_field_ty(&subject.ty, variant, index);
                (self.variant_field(&subject.place, &ty, index, span), ty)
            }
            None => {
                let mut place = subject.place.clone();
                place.projections.push(Projection::Field(index));
                (place, self.typeck.layouts.field_type(&subject.ty, index))
            }
        };
        self.fit(pat, Subject { place, ty, by_ref: subject.by_ref }, fail, names, span);
    }

    fn fit(&mut self, pat: &HirPattern, subject: Subject, fail: BlockId, names: &mut Names, span: Span) {
        match pat {
            HirPattern::Wildcard(_) | HirPattern::Rest(_) => {}
            HirPattern::Ident(id, name, _, sub, _) => {
                let definition = self.resolve.resolutions.get(id).copied();
                if sub.is_none() && self.fit_name(*name, definition, &subject, fail, span) {
                    return;
                }
                self.bind_name(definition, *name, &subject, subject.by_ref, names, span);
                if let Some(sub) = sub {
                    self.fit(sub, subject, fail, names, span);
                }
            }
            HirPattern::RefBinding(inner, mutability, _) => {
                if let HirPattern::Ident(id, name, ..) = &**inner {
                    let definition = self.resolve.resolutions.get(id).copied();
                    self.bind_name(definition, *name, &subject, Some(*mutability), names, span);
                }
            }
            HirPattern::Ref(inner, ..) => {
                let TyKind::Ref(ty, _) = subject.ty else { return };
                let mut place = subject.place;
                place.projections.push(Projection::Deref);
                self.fit(inner, Subject { place, ty: *ty, by_ref: None }, fail, names, span);
            }
            HirPattern::Or(alternatives, _) => {
                let end = self.push_block();
                for (index, alternative) in alternatives.iter().enumerate() {
                    let last = index + 1 == alternatives.len();
                    let next = if last { fail } else { self.push_block() };
                    self.fit(alternative, subject.clone(), next, names, span);
                    self.terminate(Terminator::Goto(end));
                    if !last {
                        self.current_block = next;
                    }
                }
                self.current_block = end;
            }
            HirPattern::Literal(literal, _) => self.fit_literal(literal, subject, fail, span),
            HirPattern::Range(from, to, inclusive, _) => {
                let subject = self.look_through(subject);
                let end = if *inclusive { BinOp::Le } else { BinOp::Lt };
                for (op, limit) in [(BinOp::Ge, from), (end, to)] {
                    if let Some(limit) = limit {
                        let limit = self.lower_expr(limit);
                        let fits = self.compare(op, Operand::Copy(subject.place.clone()), limit, span);
                        self.continue_if(fits, fail);
                    }
                }
            }
            HirPattern::Path(id, path) => {
                let subject = self.look_through(subject);
                let Some(name) = path.segments.last() else { return };
                let definition = self.resolve.resolutions.get(id).copied();
                if self.fit_name(name.ident, definition, &subject, fail, span) {
                    return;
                }
                if let Some(value) = self.named_constant(*id, definition.as_ref()) {
                    self.fit_value(value, &subject, fail, span);
                }
            }
            HirPattern::Tuple(pats, _) => {
                let subject = self.look_through(subject);
                self.fit_fields(pats, &subject, None, fail, names, span);
            }
            HirPattern::TupleStruct(path, pats, _) => {
                let subject = self.look_through(subject);
                let variant = path.segments.last().and_then(|name| self.variant_of(&subject.ty, name.ident));
                if let Some(variant) = variant {
                    self.fit_variant(&subject, variant, fail, span);
                }
                self.fit_fields(pats, &subject, variant, fail, names, span);
            }
            HirPattern::Struct(path, fields, ..) => {
                let subject = self.look_through(subject);
                let variant = path.segments.last().and_then(|name| self.variant_of(&subject.ty, name.ident));
                if let Some(variant) = variant {
                    self.fit_variant(&subject, variant, fail, span);
                }
                let known = self.field_names(&subject.ty, variant);
                for field in fields {
                    if let Some(index) = known.iter().position(|name| *name == field.name) {
                        self.fit_field(&field.pat, &subject, variant, index, fail, names, span);
                    }
                }
            }
            HirPattern::Slice(pats, _) => {
                let subject = self.look_through(subject);
                self.fit_elements(pats, subject, fail, names, span);
            }
        }
    }

    /// The names of the fields, in the order of the definition.
    pub(super) fn field_names(&self, ty: &TyKind, variant: Option<usize>) -> Vec<Symbol> {
        let TyKind::Adt(id, _) = ty else { return Vec::new() };
        match variant {
            Some(variant) => self.typeck.variant_field_names.get(&(*id, variant)).cloned().unwrap_or_default(),
            None => {
                let fields = self.typeck.struct_defs.get(id);
                fields.map(|fields| fields.iter().map(|(name, _)| *name).collect()).unwrap_or_default()
            }
        }
    }

    /// A single word can be a variant or a constant instead of a new name.
    fn fit_name(
        &mut self,
        name: Symbol,
        definition: Option<DefId>,
        subject: &Subject,
        fail: BlockId,
        span: Span,
    ) -> bool {
        if !self.interner.resolve(name).starts_with(|c: char| c.is_ascii_uppercase()) {
            return false;
        }
        let subject = self.look_through(subject.clone());
        if let Some(variant) = self.variant_of(&subject.ty, name) {
            self.fit_variant(&subject, variant, fail, span);
            return true;
        }
        let Some((value, ty)) = definition.and_then(|id| self.typeck.const_values.get(&id)) else { return false };
        let value = super::instance::constant(value, ty);
        self.fit_value(value, &subject, fail, span);
        true
    }

    fn fit_value(&mut self, value: Operand, subject: &Subject, fail: BlockId, span: Span) {
        let fits = self.compare(BinOp::Eq, Operand::Copy(subject.place.clone()), value, span);
        self.continue_if(fits, fail);
    }

    fn fit_literal(&mut self, literal: &Literal, subject: Subject, fail: BlockId, span: Span) {
        let text = match literal {
            Literal::String(text) => {
                let ty = TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                Some((ty, ConstValue::Str(text.clone())))
            }
            Literal::ByteString(bytes) => {
                let of = TyKind::Array(Box::new(TyKind::Uint(UintTy::U8)), bytes.len());
                let ty = TyKind::Ref(Box::new(of), Mutability::Immutable);
                Some((ty, ConstValue::Bytes(bytes.clone())))
            }
            _ => None,
        };
        let mut subject = self.look_through(subject);
        if let Some((ty, value)) = text {
            let local = self.alloc_temp(ty.clone(), span);
            let value = Operand::Constant(Constant { ty: ty.clone(), value });
            self.emit_assign(Place::local(local), Rvalue::Use(value), span);
            let TyKind::Ref(of, _) = ty else { return };
            let wanted = Place { local, projections: vec![Projection::Deref] };
            let fits = self.equal((&subject.place, &subject.ty), (&wanted, &of), span);
            self.continue_if(fits, fail);
            return;
        }
        let value = match literal {
            Literal::Int(value) => ConstValue::Int(*value as i128),
            Literal::Bool(value) => ConstValue::Bool(*value),
            Literal::Char(value) => ConstValue::Char(*value),
            Literal::Float(value) => ConstValue::Float(*value),
            _ => return,
        };
        if matches!(subject.ty, TyKind::Error | TyKind::Infer(_)) {
            subject.ty = TyKind::Int(IntTy::I64);
        }
        let value = Operand::Constant(Constant { ty: subject.ty.clone(), value });
        self.fit_value(value, &subject, fail, span);
    }

    fn fit_elements(&mut self, pats: &[HirPattern], subject: Subject, fail: BlockId, names: &mut Names, span: Span) {
        let (TyKind::Slice(elem) | TyKind::Array(elem, _)) = subject.ty.clone() else { return };
        // `..` and `name @ ..` stand for all elements that are left.
        let is_rest = |pat: &HirPattern| match pat {
            HirPattern::Rest(_) => true,
            HirPattern::Ident(_, _, _, Some(sub), _) => matches!(**sub, HirPattern::Rest(_)),
            _ => false,
        };
        let rest = pats.iter().position(is_rest);
        let fixed = pats.len() - rest.is_some() as usize;
        let Some((start, len)) = self.parts_of_place(subject.place, &subject.ty, span) else { return };
        if let TyKind::Slice(_) = subject.ty {
            let op = if rest.is_some() { BinOp::Ge } else { BinOp::Eq };
            let fits = self.compare(op, len.clone(), self.const_usize(fixed as u128), span);
            self.continue_if(fits, fail);
        }
        for (position, pat) in pats.iter().enumerate() {
            let after_rest = rest.is_some_and(|rest| position > rest);
            let index = if after_rest {
                let from_end = self.const_usize((pats.len() - position) as u128);
                self.lower_usize_binop(BinOp::Sub, len.clone(), from_end, span)
            } else {
                self.const_usize(position as u128)
            };
            let address = self.element_address(start.clone(), index, &elem, span);
            if rest == Some(position) {
                if let HirPattern::Ident(id, name, ..) = pat {
                    let left = self.lower_usize_binop(BinOp::Sub, len.clone(), self.const_usize(fixed as u128), span);
                    let ty = TyKind::Ref(
                        Box::new(TyKind::Slice(elem.clone())),
                        subject.by_ref.unwrap_or(Mutability::Immutable),
                    );
                    let part = Rvalue::Aggregate(AggregateKind::Tuple, vec![address, left]);
                    let definition = self.resolve.resolutions.get(id).copied();
                    self.set_name(definition, *name, ty, part, names, span);
                }
                continue;
            }
            let pointer = self.alloc_temp(TyKind::RawPtr(elem.clone(), Mutability::Mut), span);
            self.emit_assign(Place::local(pointer), Rvalue::Use(address), span);
            let place = Place { local: pointer, projections: vec![Projection::Deref] };
            self.fit(pat, Subject { place, ty: (*elem).clone(), by_ref: subject.by_ref }, fail, names, span);
        }
    }

    fn bind_name(
        &mut self,
        definition: Option<DefId>,
        name: Symbol,
        subject: &Subject,
        by_ref: Option<Mutability>,
        names: &mut Names,
        span: Span,
    ) {
        let place = subject.place.clone();
        let (ty, value) = match by_ref {
            Some(mutability) => {
                let ty = TyKind::Ref(Box::new(subject.ty.clone()), mutability);
                let address = self.address_of(place, ty.clone(), span);
                (ty, Rvalue::Use(address))
            }
            None => (subject.ty.clone(), Rvalue::Use(Operand::Copy(place))),
        };
        self.set_name(definition, name, ty, value, names, span);
    }

    fn set_name(
        &mut self,
        definition: Option<DefId>,
        name: Symbol,
        ty: TyKind,
        value: Rvalue,
        names: &mut Names,
        span: Span,
    ) {
        let local = match names.get(&name) {
            Some(local) => *local,
            None => {
                let local = self.alloc_local(ty, Some(name), span);
                names.insert(name, local);
                self.emit_stmt(Statement { kind: StatementKind::StorageLive(local), span });
                local
            }
        };
        if let Some(definition) = definition {
            self.var_map.insert(definition, local);
        }
        self.emit_assign(Place::local(local), value, span);
    }
}
