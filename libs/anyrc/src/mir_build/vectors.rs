use super::*;

// Indexing a Vec uses the allocation behind its first field.
impl MirBuilder<'_> {
    pub(super) fn is_vec_repeat(&self, callee: &HirExpr) -> bool {
        self.resolve.resolutions.get(&callee.id)
            .and_then(|id| self.resolve.intrinsic_fns.get(id))
            .is_some_and(|name| name == "__anyrc_vec_repeat")
    }

    pub(super) fn vec_element(&mut self, place: Place, index: Local, elem: &TyKind, span: Span) -> Place {
        let field = |n| {
            let mut field = place.clone();
            field.projections.push(Projection::Field(n));
            Operand::Copy(field)
        };
        let ptr = self.alloc_temp(TyKind::RawPtr(Box::new(elem.clone()), crate::ast::Mutability::Mut), span);
        let target = self.push_block();
        let symbol = self.interner.intern("__anyrc_vec_index");
        let stride = self.const_usize(self.estimate_ty_size(elem).max(1) as u128);
        self.terminate(Terminator::Call {
            func: Operand::Constant(Constant { ty: TyKind::Unit, value: ConstValue::MethodRef(symbol) }),
            args: vec![field(0), field(1), Operand::Copy(Place::local(index)), stride],
            dest: Place::local(ptr),
            target,
        });
        self.switch_to_block(target);
        Place { local: ptr, projections: vec![Projection::Deref] }
    }
}
