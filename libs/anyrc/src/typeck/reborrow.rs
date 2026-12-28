//! Check write access when taking a mutable reference or calling a mutating
//! method. Borrowing a slot does not dereference the value stored in it.
use super::*;

impl<'a> TypeChecker<'a> {
    pub(super) fn check_mutable_reborrow(&mut self, place: &HirExpr) {
        self.check_access(place, false);
    }

    pub(super) fn check_writable_receiver(&mut self, place: &HirExpr) {
        self.check_access(place, true);
    }

    fn check_access(&mut self, destination: &HirExpr, receiver: bool) {
        let mut place = destination;
        let mut indirect = false;
        // A method receiver and the base of a field/index can autoderef.
        // An explicit * crosses exactly one reference.
        let mut derefs = if receiver { usize::MAX } else { 0 };
        loop {
            let mut ty = self.resolve_ty_full(self.get_expr_ty_cached(place));
            while derefs > 0 {
                let (TyKind::Ref(inner, access) | TyKind::RawPtr(inner, access)) = ty else {
                    break;
                };
                if access == Mutability::Immutable {
                    let message = if receiver {
                        "cannot write through a shared reference"
                    } else {
                        "cannot borrow through a shared reference as mutable"
                    };
                    self.error(destination.span, message);
                    return;
                }
                indirect = true;
                ty = *inner;
                derefs -= 1;
            }
            (place, derefs) = match &place.kind {
                HirExprKind::Paren(inner) => (inner, 0),
                HirExprKind::Deref(base) => (base, 1),
                HirExprKind::Index(base, _) | HirExprKind::Field(base, _) => (base, usize::MAX),
                HirExprKind::Path(_) if !indirect => {
                    if let Some(id) = self.resolve.resolutions.get(&place.id) {
                        if self.immutable_bindings.contains(id)
                            || self.static_defs.get(id).is_some_and(|s| !s.3)
                        {
                            self.error(destination.span, "cannot write to an immutable binding");
                        }
                    }
                    return;
                }
                // A fresh &mut was already checked when its expression was typed.
                _ => return,
            };
        }
    }
}
