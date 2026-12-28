//! Check the references crossed by a mutable reborrow before the new
//! reference can be saved in another binding. A reference stored in the
//! destination is not itself dereferenced by borrowing the destination.
use super::*;

impl<'a> TypeChecker<'a> {
    pub(super) fn check_mutable_reborrow(&mut self, destination: &HirExpr) {
        let mut place = destination;
        loop {
            let (base, autoderef) = match &place.kind {
                HirExprKind::Paren(inner) => {
                    place = inner;
                    continue;
                }
                HirExprKind::Deref(base) => (base, false),
                HirExprKind::Index(base, _) | HirExprKind::Field(base, _) => (base, true),
                _ => return,
            };
            let mut ty = self.resolve_ty_full(self.get_expr_ty_cached(base));
            while let TyKind::Ref(inner, access) | TyKind::RawPtr(inner, access) = ty {
                if access == Mutability::Immutable {
                    self.error(destination.span, "cannot borrow through a shared reference as mutable");
                    return;
                }
                if !autoderef {
                    break;
                }
                ty = *inner;
            }
            place = base;
        }
    }

    /// Indexing and dereferencing lose the reference type in the result.
    /// Follow the place back to the borrow or binding that provides storage.
    pub(super) fn check_writable_receiver(&mut self, receiver: &HirExpr) {
        let mut place = receiver;
        let mut indirect = false;
        loop {
            let mut ty = self.resolve_ty_full(self.get_expr_ty_cached(place));
            while let TyKind::Ref(inner, access) | TyKind::RawPtr(inner, access) = ty {
                if access == Mutability::Immutable {
                    self.error(receiver.span, "cannot write through a shared reference");
                    return;
                }
                indirect = true;
                ty = *inner;
            }
            match &place.kind {
                HirExprKind::Paren(base)
                | HirExprKind::Deref(base)
                | HirExprKind::Index(base, _)
                | HirExprKind::Field(base, _) => place = base,
                HirExprKind::Ref(base, Mutability::Mut) => {
                    // A fresh borrow requires writable storage of its own.
                    indirect = false;
                    place = base;
                }
                HirExprKind::Path(_) if !indirect => {
                    if let Some(id) = self.resolve.resolutions.get(&place.id) {
                        if self.immutable_bindings.contains(id)
                            || self.static_defs.get(id).is_some_and(|s| !s.3)
                        {
                            self.error(receiver.span, "cannot write to an immutable binding");
                        }
                    }
                    return;
                }
                _ => return,
            }
        }
    }
}
