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
}
