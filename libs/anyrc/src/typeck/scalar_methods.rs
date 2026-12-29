//! Primitive method fallback after ordinary method lookup.
use super::{InferKind, TyKind, TypeChecker, UintTy};
use crate::hir::{HirExpr, HirExprKind};
use crate::prelude::*;

impl<'a> TypeChecker<'a> {
    pub(super) fn check_scalar_method(
        &mut self,
        expr: &HirExpr,
        base_ty: &TyKind,
        inner_ty: &TyKind,
        expected: Option<&TyKind>,
    ) -> TyKind {
        let HirExprKind::MethodCall(_, name, type_args, args) = &expr.kind else {
            unreachable!()
        };
        let method_str = self.interner.resolve(*name);
        if method_str == "into" && args.is_empty() && type_args.is_empty() {
            if let Some(target) = expected.map(|ty| self.shallow_resolve(ty.clone())) {
                if self.can_convert_unsigned(base_ty, &target) {
                    self.primitive_conversions.insert(expr.id);
                    return target;
                }
            }
        }

        // Do not lower an unresolved integer, character or boolean
        // method to a unit constant after exhausting trait lookup.
        let scalar = match inner_ty {
            TyKind::Int(n) => Some(format!("{n:?}").to_ascii_lowercase()),
            TyKind::Uint(n) => Some(format!("{n:?}").to_ascii_lowercase()),
            TyKind::Char => Some(String::from("char")),
            TyKind::Bool => Some(String::from("bool")),
            _ => None,
        };
        if let Some(name) = scalar {
            let msg = format!("no method named `{method_str}` for type `{name}`");
            self.error(expr.span, &msg);
            return TyKind::Error;
        }
        self.fresh_infer(InferKind::General)
    }

    /// Only fixed-width unsigned targets that fit in a register. Pointer-sized
    /// integers have different From implementations even on a 64-bit target.
    fn can_convert_unsigned(&self, source: &TyKind, target: &TyKind) -> bool {
        let width = |ty: &TyKind| match ty {
            TyKind::Uint(UintTy::U8 | UintTy::U16 | UintTy::U32 | UintTy::U64) => {
                self.primitive_byte_width(ty)
            }
            _ => None,
        };
        let Some(bytes) = width(target) else {
            return false;
        };
        matches!(source, TyKind::Bool) || width(source).is_some_and(|size| size <= bytes)
    }
}
