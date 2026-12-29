//! Shared lowering for explicit casts and resolved conversion calls.
use super::MirBuilder;
use crate::hir::HirExpr;
use crate::mir::{Operand, Place, Rvalue};

impl<'a> MirBuilder<'a> {
    pub(super) fn lower_cast(&mut self, expr: &HirExpr, inner: &HirExpr) -> Operand {
        let op = self.lower_expr(inner);
        let ty = self.get_expr_ty(expr);
        let tmp = self.alloc_temp(ty.clone(), expr.span);
        self.emit_assign(Place::local(tmp), Rvalue::Cast(op, ty), expr.span);
        Operand::Copy(Place::local(tmp))
    }
}
