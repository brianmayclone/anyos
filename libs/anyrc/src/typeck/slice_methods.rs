//! Methods of slices and arrays that need no function of the library.
use super::*;

impl<'a> TypeChecker<'a> {
    /// The type of `slice.name(args)`, or None if it is another method. The
    /// arguments are already checked.
    pub(super) fn slice_method_ty(&mut self, of: &TyKind, name: &str, args: &[HirExpr]) -> Option<TyKind> {
        let (TyKind::Slice(elem) | TyKind::Array(elem, _)) = of else { return None };
        let mutability = match name {
            "get_unchecked_mut" | "as_mut_ptr" => Mutability::Mut,
            _ => Mutability::Immutable,
        };
        match (name, args) {
            ("as_ptr" | "as_mut_ptr", []) => Some(TyKind::RawPtr(elem.clone(), mutability)),
            ("as_slice", []) => {
                Some(TyKind::Ref(Box::new(TyKind::Slice(elem.clone())), mutability))
            }
            ("get_unchecked" | "get_unchecked_mut", [index]) => {
                let mut index = index;
                while let HirExprKind::Paren(inner) = &index.kind {
                    index = inner;
                }
                if matches!(index.kind, HirExprKind::Range(..)) {
                    return Some(TyKind::Ref(Box::new(TyKind::Slice(elem.clone())), mutability));
                }
                let ty = self.get_expr_ty_cached(index);
                self.unify(&TyKind::Uint(UintTy::Usize), &ty, index.span);
                Some(TyKind::Ref(elem.clone(), mutability))
            }
            _ => None,
        }
    }

    /// Checks a call of a function that is only known by its address.
    pub(super) fn check_pointer_call(&mut self, params: &[TyKind], ret: TyKind, args: &[HirExpr], span: Span) -> TyKind {
        if params.len() != args.len() {
            let text = format!("wrong number of arguments: expected {}, found {}", params.len(), args.len());
            self.error(span, &text);
        }
        for (index, arg) in args.iter().enumerate() {
            match params.get(index) {
                Some(param) => {
                    let ty = self.check_expr_with_expected(arg, param);
                    self.unify(param, &ty, arg.span);
                }
                None => {
                    self.check_expr(arg);
                }
            }
        }
        ret
    }
}
