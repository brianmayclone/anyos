//! Values that are known while compiling: `const` items, associated constants
//! and the lengths of arrays.
//!
//! An expression without a known value gives `None`. The length of an array
//! must be known: otherwise the program is refused, because a guessed length
//! would let it overwrite memory or lose data without a word.
use super::*;
use crate::ast::UnOp;

/// A value and its type, if the expression names one.
type Typed = (ConstVal, Option<TyKind>);

/// Constants may refer to others that follow later in the source.
const ROUNDS: usize = 8;

/// Bits and sign of an integer type.
fn integer(ty: &TyKind) -> Option<(u32, bool)> {
    Some(match ty {
        TyKind::Int(kind) => (
            match kind {
                IntTy::I8 => 8,
                IntTy::I16 => 16,
                IntTy::I32 => 32,
                IntTy::I64 | IntTy::Isize => 64,
                IntTy::I128 => 128,
            },
            true,
        ),
        TyKind::Uint(kind) => (
            match kind {
                UintTy::U8 => 8,
                UintTy::U16 => 16,
                UintTy::U32 => 32,
                UintTy::U64 | UintTy::Usize => 64,
                UintTy::U128 => 128,
            },
            false,
        ),
        _ => return None,
    })
}

/// The value as this type stores it. `u128` keeps its bits in the `i128`.
fn fit(value: i128, ty: &TyKind) -> i128 {
    match integer(ty) {
        Some((128, _)) | None => value,
        Some((bits, true)) => value << (128 - bits) >> (128 - bits),
        Some((bits, false)) => value & ((1i128 << bits) - 1),
    }
}

fn size_of(ty: &TyKind) -> Option<i128> {
    match ty {
        TyKind::Bool => Some(1),
        TyKind::Char | TyKind::Float(FloatTy::F32) => Some(4),
        TyKind::Float(FloatTy::F64) => Some(8),
        TyKind::Unit => Some(0),
        TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => match inner.as_ref() {
            TyKind::Slice(_) | TyKind::Str | TyKind::DynTrait(_) => Some(16),
            TyKind::Param(_) | TyKind::Projection(..) | TyKind::Error => None,
            _ => Some(8),
        },
        TyKind::Array(inner, len) if TypeChecker::const_len_param_idx(*len).is_none() => {
            size_of(inner)?.checked_mul(*len as i128)
        }
        _ => integer(ty).map(|(bits, _)| bits as i128 / 8),
    }
}

/// Arithmetic that rustc would refuse has no value here either.
fn arithmetic(op: BinOp, l: i128, r: i128, ty: Option<&TyKind>) -> Option<ConstVal> {
    let wide = matches!(ty, Some(TyKind::Uint(UintTy::U128)));
    let (ul, ur) = (l as u128, r as u128);
    let less = if wide { ul < ur } else { l < r };
    let result = match op {
        BinOp::Add if wide => ul.checked_add(ur)? as i128,
        BinOp::Sub if wide => ul.checked_sub(ur)? as i128,
        BinOp::Mul if wide => ul.checked_mul(ur)? as i128,
        BinOp::Div if wide => ul.checked_div(ur)? as i128,
        BinOp::Rem if wide => ul.checked_rem(ur)? as i128,
        BinOp::Add => l.checked_add(r)?,
        BinOp::Sub => l.checked_sub(r)?,
        BinOp::Mul => l.checked_mul(r)?,
        BinOp::Div => l.checked_div(r)?,
        BinOp::Rem => l.checked_rem(r)?,
        BinOp::BitAnd => l & r,
        BinOp::BitOr => l | r,
        BinOp::BitXor => l ^ r,
        BinOp::Shl | BinOp::Shr => {
            let bits = ty.and_then(integer).map_or(128, |(bits, _)| bits);
            let by = u32::try_from(r).ok().filter(|by| *by < bits)?;
            let shifted = match op {
                BinOp::Shl => l << by,
                _ if wide => (ul >> by) as i128,
                _ => l >> by,
            };
            return Some(ConstVal::Int(ty.map_or(shifted, |ty| fit(shifted, ty))));
        }
        BinOp::Eq => return Some(ConstVal::Bool(l == r)),
        BinOp::Ne => return Some(ConstVal::Bool(l != r)),
        BinOp::Lt => return Some(ConstVal::Bool(less)),
        BinOp::Le => return Some(ConstVal::Bool(less || l == r)),
        BinOp::Gt => return Some(ConstVal::Bool(!less && l != r)),
        BinOp::Ge => return Some(ConstVal::Bool(!less)),
        BinOp::And | BinOp::Or => return None,
    };
    (ty.map_or(true, |ty| fit(result, ty) == result)).then_some(ConstVal::Int(result))
}

/// Methods of integers that constants use.
fn integer_method(name: &str, value: i128, args: &[i128], ty: &TyKind) -> Option<Typed> {
    let (bits, signed) = integer(ty)?;
    // The same bits without the sign.
    let raw = if bits == 128 { value as u128 } else { value as u128 & ((1u128 << bits) - 1) };
    let positive = !signed || value > 0;
    let own = |value: i128| Some((ConstVal::Int(value), Some(ty.clone())));
    let count = |value: u32| Some((ConstVal::Int(value as i128), Some(TyKind::Uint(UintTy::U32))));
    let checked = |op: BinOp, other: i128| match arithmetic(op, value, other, Some(ty))? {
        ConstVal::Int(result) => own(result),
        _ => None,
    };
    match (name, args) {
        ("ilog10", []) if positive => count(raw.checked_ilog10()?),
        ("ilog2", []) if positive => count(raw.checked_ilog2()?),
        ("count_ones", []) => count(raw.count_ones()),
        ("count_zeros", []) => count(bits - raw.count_ones()),
        ("leading_zeros", []) => count(raw.leading_zeros() - (128 - bits)),
        ("trailing_zeros", []) => count(raw.trailing_zeros().min(bits)),
        ("is_power_of_two", []) if !signed => Some((ConstVal::Bool(raw.is_power_of_two()), Some(TyKind::Bool))),
        ("next_power_of_two", []) if !signed => {
            let next = raw.checked_next_power_of_two()? as i128;
            (fit(next, ty) == next).then(|| own(next)).flatten()
        }
        ("div_ceil", [by]) if !signed => {
            let by = *by as u128;
            own(raw.checked_div(by)?.checked_add((raw % by != 0) as u128)? as i128)
        }
        ("pow", [times]) => {
            let mut result = 1i128;
            for _ in 0..u32::try_from(*times).ok().filter(|times| *times <= 128)? {
                let ConstVal::Int(next) = arithmetic(BinOp::Mul, result, value, Some(ty))? else {
                    return None;
                };
                result = next;
            }
            own(result)
        }
        ("wrapping_add", [other]) => own(fit(value.wrapping_add(*other), ty)),
        ("wrapping_sub", [other]) => own(fit(value.wrapping_sub(*other), ty)),
        ("wrapping_mul", [other]) => own(fit(value.wrapping_mul(*other), ty)),
        ("saturating_sub", [other]) if !signed => checked(BinOp::Sub, *other).or_else(|| own(0)),
        _ => None,
    }
}

impl<'a> TypeChecker<'a> {
    /// `MAX`, `MIN` and `BITS` of the integer types.
    fn integer_limit(ty: &TyKind, name: &str) -> Option<Typed> {
        let (bits, signed) = integer(ty)?;
        let value = match (name, signed) {
            ("BITS", _) => return Some((ConstVal::Int(bits as i128), Some(TyKind::Uint(UintTy::U32)))),
            ("MAX", true) => i128::MAX >> (128 - bits),
            ("MIN", true) => i128::MIN >> (128 - bits),
            ("MAX", false) => (u128::MAX >> (128 - bits)) as i128,
            ("MIN", false) => 0,
            _ => return None,
        };
        Some((ConstVal::Int(value), Some(ty.clone())))
    }

    /// Finds the values of all constants before types ask for them.
    pub(super) fn collect_all_const_values(&mut self, items: &[HirItem]) {
        for _ in 0..ROUNDS {
            let known = self.const_values.len() + self.assoc_const_values.len();
            self.collect_const_values(items);
            if self.const_values.len() + self.assoc_const_values.len() == known {
                break;
            }
        }
        // Types that were looked at too early are looked at again later.
        self.unknown_lengths.borrow_mut().clear();
    }

    fn collect_const_values(&mut self, items: &[HirItem]) {
        for item in items {
            match &item.kind {
                HirItemKind::Fn(f) => {
                    self.computing_fns.insert(f.def_id);
                }
                HirItemKind::Const(c) if !self.const_values.contains_key(&c.def_id) => {
                    if let Some(value) = c.value.as_ref().and_then(|value| self.eval_const_expr(value)) {
                        let ty = self.hir_ty_to_ty(&c.ty);
                        self.const_values.insert(c.def_id, (value, ty));
                    }
                }
                HirItemKind::Impl(ib) => self.collect_assoc_const_values(ib),
                HirItemKind::Mod(m) => {
                    if let Some(sub_items) = &m.items {
                        self.current_module_path.push(m.name);
                        self.collect_const_values(sub_items);
                        self.current_module_path.pop();
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_assoc_const_values(&mut self, ib: &HirImplBlock) {
        for item in &ib.items {
            // Id::new(5) is taken for a wrapper around the 5.
            if let HirItemKind::Fn(f) = &item.kind {
                if self.interner.resolve(f.name) != "new" {
                    self.computing_fns.insert(f.def_id);
                }
            }
        }
        if !ib.items.iter().any(|item| matches!(item.kind, HirItemKind::Const(_))) {
            return;
        }
        let (generics, const_generics, bounds, bindings, _) = self.push_generic_scope(&ib.generics.params);
        let self_ty = self.hir_ty_to_ty(&ib.self_ty);
        let outer = self.current_self_ty.replace(self_ty.clone());
        for item in &ib.items {
            let HirItemKind::Const(c) = &item.kind else {
                continue;
            };
            let key = (self_ty.clone(), c.name);
            if self.assoc_const_values.contains_key(&key) {
                continue;
            }
            if let Some(value) = c.value.as_ref().and_then(|value| self.eval_const_expr(value)) {
                let ty = self.hir_ty_to_ty(&c.ty);
                self.const_values.insert(c.def_id, (value.clone(), ty.clone()));
                self.assoc_const_values.insert(key, (value, ty));
            }
        }
        self.current_self_ty = outer;
        self.pop_generic_scope(generics, const_generics, bounds, bindings);
    }

    pub(super) fn eval_const_expr(&self, expr: &HirExpr) -> Option<ConstVal> {
        self.eval_typed(expr).map(|(value, _)| value)
    }

    /// Initial storage for a scalar or an inline byte array, including
    /// a single-field tuple struct whose first field starts at offset zero.
    pub(super) fn static_bytes(&mut self, ty: &TyKind, expr: &HirExpr) -> Vec<u8> {
        fn ungroup(mut e: &HirExpr) -> &HirExpr {
            while let HirExprKind::Paren(inner) = &e.kind {
                e = inner;
            }
            e
        }
        let expr = ungroup(expr);
        let (field, init) = match (ty, &expr.kind) {
            (TyKind::Adt(id, _), HirExprKind::Call(callee, args)) => {
                match (
                    self.struct_defs.get(id).map(|v| v.as_slice()),
                    &ungroup(callee).kind,
                    args.as_slice(),
                ) {
                    (Some([(_, field)]), HirExprKind::Path(path), [arg])
                        if path.segments.last().is_some_and(|segment| {
                            self.type_name_to_def.get(&segment.ident) == Some(id)
                        }) => (field, ungroup(arg)),
                    _ => (ty, expr),
                }
            }
            _ => (ty, expr),
        };
        if let (TyKind::Array(elem, len), HirExprKind::Deref(inner)) = (field, &init.kind) {
            if let (TyKind::Uint(UintTy::U8), HirExprKind::Lit(Literal::ByteString(bytes))) =
                (elem.as_ref(), &ungroup(inner).kind)
            {
                if bytes.len() != *len {
                    self.error(init.span, "byte string length does not match static array");
                    return Vec::new();
                }
                let mut data = bytes.clone();
                // Each static starts at a word boundary in the data section.
                data.resize((bytes.len().max(1) + 7) & !7, 0);
                return data;
            }
        }
        let value = match self.eval_const_expr(expr).unwrap_or(ConstVal::Int(0)) {
            ConstVal::Int(v) => v as i64,
            ConstVal::Bool(v) => v as i64,
            ConstVal::Char(v) => v as i64,
        };
        value.to_le_bytes().to_vec()
    }

    fn eval_integer(&self, expr: &HirExpr) -> Option<i128> {
        match self.eval_const_expr(expr)? {
            ConstVal::Int(value) => Some(value),
            _ => None,
        }
    }

    fn eval_typed(&self, expr: &HirExpr) -> Option<Typed> {
        match &expr.kind {
            HirExprKind::Lit(Literal::Int(v)) => Some((ConstVal::Int(*v as i128), None)),
            HirExprKind::Lit(Literal::Bool(v)) => Some((ConstVal::Bool(*v), None)),
            HirExprKind::Lit(Literal::Char(v)) => Some((ConstVal::Char(*v), None)),
            HirExprKind::Paren(inner) => self.eval_typed(inner),
            HirExprKind::Block(block) => match block.stmts.as_slice() {
                [HirStmt::Expr(value)] => self.eval_typed(value),
                _ => None,
            },
            HirExprKind::If(condition, then, Some(other)) => {
                let ConstVal::Bool(holds) = self.eval_const_expr(condition)? else {
                    return None;
                };
                match (holds, then.stmts.as_slice()) {
                    (false, _) => self.eval_typed(other),
                    (true, [HirStmt::Expr(value)]) => self.eval_typed(value),
                    _ => None,
                }
            }
            HirExprKind::Cast(inner, ty) => {
                let ty = self.hir_ty_to_ty(ty);
                integer(&ty)?;
                let value = match self.eval_const_expr(inner)? {
                    ConstVal::Int(value) => value,
                    ConstVal::Bool(value) => value as i128,
                    ConstVal::Char(value) => value as i128,
                };
                Some((ConstVal::Int(fit(value, &ty)), Some(ty)))
            }
            HirExprKind::Unary(op, inner) => {
                let (value, ty) = self.eval_typed(inner)?;
                let value = match (op, value) {
                    (UnOp::Not, ConstVal::Bool(value)) => ConstVal::Bool(!value),
                    (UnOp::Not, ConstVal::Int(value)) => ConstVal::Int(!value),
                    (UnOp::Neg, ConstVal::Int(value)) => ConstVal::Int(value.wrapping_neg()),
                    _ => return None,
                };
                Some(match (value, ty) {
                    (ConstVal::Int(value), Some(ty)) => (ConstVal::Int(fit(value, &ty)), Some(ty)),
                    other => other,
                })
            }
            HirExprKind::Binary(op, lhs, rhs) => self.eval_binary(*op, lhs, rhs),
            HirExprKind::MethodCall(receiver, name, _, args) => {
                let name = self.interner.resolve(*name);
                if let ("len", HirExprKind::Lit(literal)) = (name, &receiver.kind) {
                    let len = match literal {
                        Literal::String(text) => text.len(),
                        Literal::ByteString(bytes) => bytes.len(),
                        _ => return None,
                    };
                    return Some((ConstVal::Int(len as i128), Some(TyKind::Uint(UintTy::Usize))));
                }
                let (value, ty) = self.eval_typed(receiver)?;
                let ConstVal::Int(value) = value else {
                    return None;
                };
                let args: Option<Vec<i128>> = args.iter().map(|arg| self.eval_integer(arg)).collect();
                integer_method(name, value, &args?, &ty.unwrap_or(TyKind::Int(IntTy::I32)))
            }
            HirExprKind::Call(callee, args) => self.eval_call(callee, args),
            HirExprKind::Path(path) => self.eval_path(expr.id, path),
            HirExprKind::QualifiedPath(path) => {
                let name = path.path.segments.last()?.ident;
                self.assoc_const(&self.hir_ty_to_ty(&path.self_ty), name)
                    .or_else(|| self.resolved_const(expr.id))
            }
            _ => None,
        }
    }

    fn eval_binary(&self, op: BinOp, lhs: &HirExpr, rhs: &HirExpr) -> Option<Typed> {
        let (l, left_ty) = self.eval_typed(lhs)?;
        if let (BinOp::And, ConstVal::Bool(false)) | (BinOp::Or, ConstVal::Bool(true)) = (op, &l) {
            return Some((l, left_ty));
        }
        let (r, right_ty) = self.eval_typed(rhs)?;
        // Values of const parameters are not known here.
        if [&left_ty, &right_ty].iter().any(|ty| matches!(ty, Some(TyKind::Param(_)))) {
            return None;
        }
        let ty = match op {
            BinOp::Shl | BinOp::Shr => left_ty,
            _ => left_ty.or(right_ty),
        };
        let value = match (l, r) {
            (ConstVal::Int(l), ConstVal::Int(r)) => {
                arithmetic(op, l, r, ty.as_ref())?
            }
            (ConstVal::Bool(l), ConstVal::Bool(r)) => ConstVal::Bool(match op {
                BinOp::And | BinOp::BitAnd => l & r,
                BinOp::Or | BinOp::BitOr => l | r,
                BinOp::BitXor | BinOp::Ne => l ^ r,
                BinOp::Eq => l == r,
                _ => return None,
            }),
            _ => return None,
        };
        let ty = if matches!(value, ConstVal::Bool(_)) { Some(TyKind::Bool) } else { ty };
        Some((value, ty))
    }

    fn eval_call(&self, callee: &HirExpr, args: &[HirExpr]) -> Option<Typed> {
        let def_id = self.resolve.resolutions.get(&callee.id);
        let intrinsic = def_id.and_then(|def_id| self.resolve.intrinsic_fns.get(def_id));
        if let (Some(path), HirExprKind::Path(written), []) = (intrinsic, &callee.kind, args) {
            if matches!(path.as_str(), "core::mem::size_of" | "std::mem::size_of") {
                let types = self.type_args_from_segment(written.segments.last()?);
                let size = size_of(types.first()?)?;
                return Some((ConstVal::Int(size), Some(TyKind::Uint(UintTy::Usize))));
            }
        }
        // What functions of this program return is not worked out here.
        if def_id.is_some_and(|def_id| self.computing_fns.contains(def_id)) {
            return None;
        }
        // AtomicU32::new(5) and wrappers such as Id(5) hold the inner value.
        match args {
            [inner] => self.eval_typed(inner).map(|(value, _)| (value, None)),
            _ => None,
        }
    }

    fn eval_path(&self, id: HirId, path: &HirPath) -> Option<Typed> {
        if let [segment] = path.segments.as_slice() {
            if let Some(idx) = self.current_const_generic_params.get(&segment.ident) {
                return Some((ConstVal::Int(Self::const_param_len(*idx) as i128), Some(TyKind::Param(*idx))));
            }
        }
        if let [owner @ .., name] = path.segments.as_slice() {
            if !owner.is_empty() {
                if let Some(found) = self.assoc_const(&self.path_segments_to_ty(owner), name.ident) {
                    return Some(found);
                }
            }
        }
        self.resolved_const(id).or_else(|| {
            let (value, ty) = self.resolve_const_value_by_path(path)?;
            Some(Self::stored(value, ty))
        })
    }

    fn resolved_const(&self, id: HirId) -> Option<Typed> {
        let (value, ty) = self.const_values.get(self.resolve.resolutions.get(&id)?)?;
        Some(Self::stored(value, ty))
    }

    fn stored(value: &ConstVal, ty: &TyKind) -> Typed {
        let value = match value {
            ConstVal::Int(value) => ConstVal::Int(fit(*value, ty)),
            other => other.clone(),
        };
        (value, Some(ty.clone()))
    }

    /// `Type::NAME`, written by the program or built into the language.
    pub(super) fn assoc_const(&self, owner: &TyKind, name: Symbol) -> Option<Typed> {
        match self.assoc_const_values.get(&(owner.clone(), name)) {
            Some((value, ty)) => Some(Self::stored(value, ty)),
            None => Self::integer_limit(owner, self.interner.resolve(name)),
        }
    }

    /// Keeps the constant that this expression names, and gives its type.
    pub(super) fn note_assoc_const(&mut self, id: HirId, owner: &TyKind, name: Symbol) -> Option<TyKind> {
        let (value, ty) = self.assoc_const(owner, name)?;
        let ty = ty?;
        self.path_consts.insert(id, (value, ty.clone()));
        Some(ty)
    }

    /// The length of an array, or `None` if it cannot be worked out.
    pub(super) fn eval_len(&self, expr: &HirExpr) -> Option<usize> {
        self.eval_integer(expr).and_then(|value| usize::try_from(value).ok())
    }

    /// As `eval_len`, but an unknown length becomes an error of the program.
    pub(super) fn array_len(&self, expr: &HirExpr) -> usize {
        self.eval_len(expr).unwrap_or_else(|| {
            let mut unknown = self.unknown_lengths.borrow_mut();
            if !unknown.contains(&expr.span) {
                unknown.push(expr.span);
            }
            0
        })
    }

    pub(super) fn report_unknown_lengths(&mut self) {
        for span in self.unknown_lengths.take() {
            let msg = "the length of this array cannot be worked out while compiling";
            self.errors.push(Diagnostic::new(Level::Error, msg, span));
        }
    }
}
