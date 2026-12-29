//! Types and functions of the standard library that the compiler knows itself.
use crate::codegen::layout::Layouts;
use crate::ast::Mutability;
use crate::diagnostics::Span;
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use anyos_std::collections::HashMap;
use super::{
    FloatTy, InferKind, IntTy, SYNTH_PARSED_ARGS_DEF_ID, SYNTH_PROC_MACRO_DELIMITER_DEF_ID,
    SYNTH_PROC_MACRO_SPACING_DEF_ID, SYNTH_PROC_MACRO_TOKEN_TREE_DEF_ID, TyKind, TypeChecker,
    UintTy,
};

impl<'a> TypeChecker<'a> {
    pub(super) fn bootstrap_stdlib_shims(&mut self) {
        if let Some(sym) = self.interner.lookup("ParsedArgs") {
            self.type_name_to_def.insert(sym, SYNTH_PARSED_ARGS_DEF_ID);
        }

        let mut fields = Vec::new();
        if let Some(sym) = self.interner.lookup("positional") {
            fields.push((
                sym,
                TyKind::Array(
                    Box::new(TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable)),
                    32,
                ),
            ));
        }
        if let Some(sym) = self.interner.lookup("pos_count") {
            fields.push((sym, TyKind::Uint(UintTy::Usize)));
        }
        if !fields.is_empty() {
            self.struct_defs.insert(SYNTH_PARSED_ARGS_DEF_ID, fields);
        }

        // Bootstrap layout for compiler-known alloc types until anyrc can
        // consume the real alloc crate metadata for them. These are layout
        // facts, not method implementations: methods still have to come from
        // normal codegen or real intrinsics.
        for type_name in ["String", "Vec", "VecDeque"] {
            let Some(type_sym) = self.interner.lookup(type_name) else {
                continue;
            };
            let Some(def_id) = self.type_name_to_def.get(&type_sym).copied() else {
                continue;
            };
            if type_name != "VecDeque" && self.struct_defs.contains_key(&def_id) {
                continue;
            }
            self.struct_defs.insert(
                def_id,
                vec![
                    (
                        type_sym,
                        TyKind::RawPtr(Box::new(TyKind::Uint(UintTy::U8)), Mutability::Mut),
                    ),
                    (type_sym, TyKind::Uint(UintTy::Usize)),
                    (type_sym, TyKind::Uint(UintTy::Usize)),
                ],
            );
        }
        for (type_name, full_path) in [
            ("VecDeque", "alloc::collections::VecDeque"),
            ("VecDeque", "std::collections::VecDeque"),
        ] {
            let Some(type_sym) = self.interner.lookup(type_name) else {
                continue;
            };
            let Some(def_id) = self.lookup_intrinsic_def_by_path(full_path) else {
                continue;
            };
            self.struct_defs.insert(
                def_id,
                vec![
                    (
                        type_sym,
                        TyKind::RawPtr(Box::new(TyKind::Uint(UintTy::U8)), Mutability::Mut),
                    ),
                    (type_sym, TyKind::Uint(UintTy::Usize)),
                    (type_sym, TyKind::Uint(UintTy::Usize)),
                ],
            );
        }
    }

    fn parsed_args_ty(&self) -> TyKind {
        TyKind::Adt(SYNTH_PARSED_ARGS_DEF_ID, vec![])
    }

    fn token_tree_ty(&self) -> TyKind {
        if let Some(sym) = self.interner.lookup("TokenTree") {
            if let Some(def_id) = self.resolve_scoped_type_name(sym) {
                return TyKind::Adt(def_id, vec![]);
            }
            if let Some(&def_id) = self.type_name_to_def.get(&sym) {
                return TyKind::Adt(def_id, vec![]);
            }
        }
        TyKind::Adt(
            self.lookup_intrinsic_def_by_path("proc_macro::TokenTree")
                .unwrap_or(SYNTH_PROC_MACRO_TOKEN_TREE_DEF_ID),
            vec![],
        )
    }

    pub(super) fn variant_field_names(&self) -> HashMap<(DefId, usize), Vec<Symbol>> {
        let mut names = HashMap::new();
        for ((id, variant), fields) in &self.enum_variant_named_fields {
            let known = self.enum_variant_fields.get(id);
            let number = known.and_then(|all| all.iter().position(|(name, _)| name == variant));
            if let Some(number) = number {
                names.insert((*id, number), fields.iter().map(|(name, _)| *name).collect());
            }
        }
        names
    }

    /// The fields of all types that are known.
    pub(super) fn layouts(&self) -> Layouts {
        let mut layouts = Layouts::new();
        for (id, fields) in &self.struct_defs {
            layouts.structs.insert(*id, fields.iter().map(|(_, ty)| ty.clone()).collect());
        }
        // These two are not defined anywhere in the program.
        for (name, id) in &self.type_name_to_def {
            let first = || vec![TyKind::Param(0)];
            let variants = match self.interner.resolve(*name) {
                "Option" => vec![Vec::new(), first()],
                "Result" => vec![first(), vec![TyKind::Param(1)]],
                _ => continue,
            };
            layouts.enums.insert(*id, variants);
        }
        for (id, variants) in &self.enum_variant_fields {
            layouts.enums.insert(*id, variants.iter().map(|(_, fields)| fields.clone()).collect());
        }
        layouts
    }

    pub(super) fn option_of(&self, inner: TyKind) -> Option<TyKind> {
        let sym = self.interner.lookup("Option")?;
        let def_id = *self.type_name_to_def.get(&sym)?;
        Some(TyKind::Adt(def_id, vec![inner]))
    }

    pub(super) fn result_of(&self, ok_ty: TyKind) -> Option<TyKind> {
        let sym = self.interner.lookup("Result")?;
        let def_id = *self.type_name_to_def.get(&sym)?;
        Some(TyKind::Adt(def_id, vec![ok_ty, TyKind::Error]))
    }

    pub(super) fn result_of2(&self, ok_ty: TyKind, err_ty: TyKind) -> Option<TyKind> {
        let sym = self.interner.lookup("Result")?;
        let def_id = *self.type_name_to_def.get(&sym)?;
        Some(TyKind::Adt(def_id, vec![ok_ty, err_ty]))
    }

    pub(super) fn iterable_elem_ty(&mut self, loop_id: HirId, iter: &HirExpr, iter_ty: TyKind) -> TyKind {
        let iter_ty = self.shallow_resolve(iter_ty);
        // Only a by-value iterator can use &mut iter_local directly in MIR.
        let direct_call = matches!(iter_ty, TyKind::Adt(..)).then_some(loop_id);
        let resolved = match iter_ty {
            TyKind::Ref(inner, mutability) => match self.shallow_resolve(*inner) {
                TyKind::Array(elem, _) | TyKind::Slice(elem) => {
                    return TyKind::Ref(elem, mutability);
                }
                TyKind::Adt(def_id, substs)
                    if self.is_hash_map_def(def_id) && substs.len() == 2 =>
                {
                    return TyKind::Tuple(vec![
                        TyKind::Ref(Box::new(substs[0].clone()), mutability),
                        TyKind::Ref(Box::new(substs[1].clone()), mutability),
                    ]);
                }
                TyKind::Adt(def_id, substs)
                    if self.is_hash_set_def(def_id) && substs.len() == 1 =>
                {
                    return TyKind::Ref(Box::new(substs[0].clone()), mutability);
                }
                TyKind::Adt(def_id, substs)
                    if self.is_btree_set_def(def_id) && substs.len() == 1 =>
                {
                    return TyKind::Ref(Box::new(substs[0].clone()), mutability);
                }
                TyKind::Adt(def_id, substs)
                    if self.is_btree_map_def(def_id) && substs.len() == 2 =>
                {
                    return TyKind::Tuple(vec![
                        TyKind::Ref(Box::new(substs[0].clone()), mutability),
                        TyKind::Ref(Box::new(substs[1].clone()), mutability),
                    ]);
                }
                TyKind::Adt(def_id, substs) if self.is_vec_def(def_id) && substs.len() == 1 => {
                    return TyKind::Ref(Box::new(substs[0].clone()), mutability);
                }
                TyKind::Adt(def_id, substs) if self.is_vec_def(def_id) && substs.is_empty() => {
                    return TyKind::Ref(Box::new(self.fresh_infer(InferKind::General)), mutability);
                }
                TyKind::Adt(def_id, substs)
                    if self.is_punctuated_def(def_id) && !substs.is_empty() =>
                {
                    return TyKind::Ref(Box::new(substs[0].clone()), mutability);
                }
                other => {
                    let ref_ty = TyKind::Ref(Box::new(other.clone()), mutability);
                    if let Some(item_ty) =
                        self.lookup_assoc_type_impl(&ref_ty, "IntoIterator", "Item")
                    {
                        return item_ty;
                    }
                    other
                }
            },
            TyKind::RawPtr(inner, _) => self.shallow_resolve(*inner),
            other => other,
        };
        match resolved {
            TyKind::Array(elem, _) | TyKind::Slice(elem) => *elem,
            TyKind::Str => TyKind::Uint(UintTy::U8),
            TyKind::Adt(def_id, substs) if self.is_vec_def(def_id) && substs.len() == 1 => {
                substs[0].clone()
            }
            TyKind::Adt(def_id, substs) if self.is_into_iter_def(def_id) && substs.len() == 1 => {
                substs[0].clone()
            }
            TyKind::Adt(def_id, substs) if self.is_vec_def(def_id) && substs.is_empty() => {
                self.fresh_infer(InferKind::General)
            }
            TyKind::Adt(def_id, substs) if self.is_punctuated_def(def_id) && !substs.is_empty() => {
                substs[0].clone()
            }
            TyKind::Adt(def_id, substs) if self.is_hash_map_def(def_id) && substs.len() == 2 => {
                TyKind::Tuple(vec![substs[0].clone(), substs[1].clone()])
            }
            TyKind::Adt(def_id, substs) if self.is_hash_set_def(def_id) && substs.len() == 1 => {
                substs[0].clone()
            }
            TyKind::Adt(def_id, substs) if self.is_btree_set_def(def_id) && substs.len() == 1 => {
                substs[0].clone()
            }
            TyKind::Adt(def_id, substs) if self.is_btree_map_def(def_id) && substs.len() == 2 => {
                TyKind::Tuple(vec![substs[0].clone(), substs[1].clone()])
            }
            TyKind::Adt(def_id, _) if self.is_token_stream_def(def_id) => self.token_tree_ty(),
            other @ TyKind::Adt(def_id, _) => self
                .lookup_assoc_type_impl(&other, "IntoIterator", "Item")
                .or_else(|| self.lookup_assoc_type_impl(&other, "Iterator", "Item"))
                .or_else(|| self.iterator_item_from_next_method(direct_call, &other, def_id))
                .unwrap_or(other),
            other => {
                if let HirExprKind::MethodCall(recv, method_name, _, _) = &iter.kind {
                    let recv_ty = self.get_expr_ty_cached(recv);
                    let recv_resolved = match self.shallow_resolve(recv_ty) {
                        TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                            self.shallow_resolve(*inner)
                        }
                        other => other,
                    };
                    let method_str = self.interner.resolve(*method_name);
                    let recv_is_string_like = matches!(recv_resolved, TyKind::Str)
                        || matches!(recv_resolved, TyKind::Adt(def_id, _) if self.is_string_def(def_id));
                    if recv_is_string_like {
                        match method_str {
                            "bytes" => return TyKind::Uint(UintTy::U8),
                            "split" | "split_whitespace" | "split_ascii_whitespace" | "lines" => {
                                return TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable);
                            }
                            _ => {}
                        }
                    }
                }
                other
            }
        }
    }

    pub(super) fn check_builtin_call(
        &mut self,
        path: &HirPath,
        callee: &HirExpr,
        args: &[HirExpr],
    ) -> Option<TyKind> {
        match self.path_to_string(path).as_str() {
            "core::cmp::min" | "core::cmp::max" | "cmp::min" | "cmp::max"
                if args.len() == 2 =>
            {
                let lhs_ty = self.check_expr(&args[0]);
                let rhs_ty = self.check_expr(&args[1]);
                self.unify(&lhs_ty, &rhs_ty, args[1].span);
                return Some(lhs_ty);
            }
            "core::ptr::read_volatile" | "std::ptr::read_volatile" => {
                self.check_expr(callee);
                return Some(self.volatile_read_type(callee, args));
            }
            "core::str::from_utf8" if args.len() == 1 => {
                let arg_ty = self.check_expr(&args[0]);
                let expected = TyKind::Ref(
                    Box::new(TyKind::Slice(Box::new(TyKind::Uint(UintTy::U8)))),
                    Mutability::Immutable,
                );
                self.unify(&expected, &arg_ty, args[0].span);
                if let Some(result_ty) = self.result_of(TyKind::Ref(
                    Box::new(TyKind::Str),
                    Mutability::Immutable,
                )) {
                    return Some(result_ty);
                }
                return Some(self.fresh_infer(InferKind::General));
            }
            _ => None
        }
    }

    fn volatile_read_type(&mut self, callee: &HirExpr, args: &[HirExpr]) -> TyKind {
        let [arg] = args else {
            self.error(callee.span, "read_volatile requires one pointer");
            return TyKind::Error;
        };
        let arg_ty = self.check_expr(arg);
        let element = match self.shallow_resolve(arg_ty) {
            TyKind::RawPtr(inner, _) | TyKind::Ref(inner, _) => *inner,
            other if Self::is_deferred_ty(&other) => self.fresh_infer(InferKind::General),
            _ => {
                self.error(arg.span, "read_volatile requires a pointer");
                return TyKind::Error;
            }
        };
        if let HirExprKind::Path(path) = &callee.kind {
            if let Some(segment) = path.segments.last() {
                let types = self.type_args_from_segment(segment);
                match types.as_slice() {
                    [] => {}
                    [expected] => self.unify(expected, &element, callee.span),
                    _ => self.error(callee.span, "read_volatile expects one type argument"),
                }
            }
        }
        element
    }

    pub(super) fn vec_repeat_type(&mut self, args: &[TyKind], span: Span) -> TyKind {
        let [item, count] = args else {
            self.error(span, "vector repetition requires a value and a length");
            return TyKind::Error;
        };
        self.unify(&TyKind::Uint(UintTy::Usize), count, span);
        let item = self.shallow_resolve(item.clone());
        self.vector_repetitions.push((item.clone(), span));
        let Some(vec_id) = self.lookup_intrinsic_def_by_path("Vec") else {
            return TyKind::Error;
        };
        TyKind::Adt(vec_id, vec![item])
    }

    // A later type annotation may still determine an integer literal's width.
    // The emitter copies one register, so only allow exact machine stores
    // of values that need neither a clone call nor a destructor.
    pub(super) fn check_vector_repetitions(&mut self) {
        for (item, span) in core::mem::take(&mut self.vector_repetitions) {
            let item = self.resolve_ty_full(item);
            let elem = match &item {
                TyKind::Array(elem, 1..=8) => elem.as_ref(),
                _ => &item,
            };
            if !matches!(elem, TyKind::Int(_) | TyKind::Uint(_) | TyKind::Char | TyKind::Bool)
                || !matches!(Layouts::default().exact_size(&item), 1 | 2 | 4 | 8)
            {
                self.error(span, "unsupported element type for vector repetition");
            }
        }
    }

    pub(super) fn intrinsic_call_return_type(&mut self, path_str: &str) -> Option<TyKind> {
        if let Some(ty) = Self::primitive_from_bytes_return_type(path_str) {
            return Some(ty);
        }
        match path_str {
            "anyos_std::process::args" | "args" => {
                Some(TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable))
            }
            "anyos_std::args::parse" => Some(self.parsed_args_ty()),
            "__anyrc_println" => Some(TyKind::Unit),
            "__anyrc_format" => {
                if let Some(sym) = self.interner.lookup("String") {
                    if let Some(&def_id) = self.type_name_to_def.get(&sym) {
                        return Some(TyKind::Adt(def_id, vec![]));
                    }
                }
                Some(self.fresh_infer(InferKind::General))
            }
            "__anyrc_format_args" => {
                if let Some(def_id) = self.lookup_intrinsic_def_by_path("Arguments") {
                    return Some(TyKind::Adt(def_id, vec![]));
                }
                Some(self.fresh_infer(InferKind::General))
            }
            "u8::from" => Some(TyKind::Uint(UintTy::U8)),
            "u16::from" => Some(TyKind::Uint(UintTy::U16)),
            "u32::from" => Some(TyKind::Uint(UintTy::U32)),
            "u64::from" => Some(TyKind::Uint(UintTy::U64)),
            "u128::from" => Some(TyKind::Uint(UintTy::U128)),
            "usize::from" => Some(TyKind::Uint(UintTy::Usize)),
            "i8::from" => Some(TyKind::Int(IntTy::I8)),
            "i16::from" => Some(TyKind::Int(IntTy::I16)),
            "i32::from" => Some(TyKind::Int(IntTy::I32)),
            "i64::from" => Some(TyKind::Int(IntTy::I64)),
            "i128::from" => Some(TyKind::Int(IntTy::I128)),
            "isize::from" => Some(TyKind::Int(IntTy::Isize)),
            "u8::from_le" | "u8::from_be" | "u8::to_le" | "u8::to_be" => {
                Some(TyKind::Uint(UintTy::U8))
            }
            "u16::from_le" | "u16::from_be" | "u16::to_le" | "u16::to_be" => {
                Some(TyKind::Uint(UintTy::U16))
            }
            "u32::from_le" | "u32::from_be" | "u32::to_le" | "u32::to_be" => {
                Some(TyKind::Uint(UintTy::U32))
            }
            "u64::from_le" | "u64::from_be" | "u64::to_le" | "u64::to_be" => {
                Some(TyKind::Uint(UintTy::U64))
            }
            "u128::from_le" | "u128::from_be" | "u128::to_le" | "u128::to_be" => {
                Some(TyKind::Uint(UintTy::U128))
            }
            "usize::from_le" | "usize::from_be" | "usize::to_le" | "usize::to_be" => {
                Some(TyKind::Uint(UintTy::Usize))
            }
            "i8::from_le" | "i8::from_be" | "i8::to_le" | "i8::to_be" => {
                Some(TyKind::Int(IntTy::I8))
            }
            "i16::from_le" | "i16::from_be" | "i16::to_le" | "i16::to_be" => {
                Some(TyKind::Int(IntTy::I16))
            }
            "i32::from_le" | "i32::from_be" | "i32::to_le" | "i32::to_be" => {
                Some(TyKind::Int(IntTy::I32))
            }
            "i64::from_le" | "i64::from_be" | "i64::to_le" | "i64::to_be" => {
                Some(TyKind::Int(IntTy::I64))
            }
            "i128::from_le" | "i128::from_be" | "i128::to_le" | "i128::to_be" => {
                Some(TyKind::Int(IntTy::I128))
            }
            "isize::from_le" | "isize::from_be" | "isize::to_le" | "isize::to_be" => {
                Some(TyKind::Int(IntTy::Isize))
            }
            "u8::try_from" => self.result_of(TyKind::Uint(UintTy::U8)),
            "u16::try_from" => self.result_of(TyKind::Uint(UintTy::U16)),
            "u32::try_from" => self.result_of(TyKind::Uint(UintTy::U32)),
            "u64::try_from" => self.result_of(TyKind::Uint(UintTy::U64)),
            "u128::try_from" => self.result_of(TyKind::Uint(UintTy::U128)),
            "usize::try_from" => self.result_of(TyKind::Uint(UintTy::Usize)),
            "i8::try_from" => self.result_of(TyKind::Int(IntTy::I8)),
            "i16::try_from" => self.result_of(TyKind::Int(IntTy::I16)),
            "i32::try_from" => self.result_of(TyKind::Int(IntTy::I32)),
            "i64::try_from" => self.result_of(TyKind::Int(IntTy::I64)),
            "i128::try_from" => self.result_of(TyKind::Int(IntTy::I128)),
            "isize::try_from" => self.result_of(TyKind::Int(IntTy::Isize)),
            "u8::min" | "u8::max" => Some(TyKind::Uint(UintTy::U8)),
            "u16::min" | "u16::max" => Some(TyKind::Uint(UintTy::U16)),
            "u32::min" | "u32::max" => Some(TyKind::Uint(UintTy::U32)),
            "u64::min" | "u64::max" => Some(TyKind::Uint(UintTy::U64)),
            "u128::min" | "u128::max" => Some(TyKind::Uint(UintTy::U128)),
            "usize::min" | "usize::max" => Some(TyKind::Uint(UintTy::Usize)),
            "i8::min" | "i8::max" => Some(TyKind::Int(IntTy::I8)),
            "i16::min" | "i16::max" => Some(TyKind::Int(IntTy::I16)),
            "i32::min" | "i32::max" => Some(TyKind::Int(IntTy::I32)),
            "i64::min" | "i64::max" => Some(TyKind::Int(IntTy::I64)),
            "i128::min" | "i128::max" => Some(TyKind::Int(IntTy::I128)),
            "isize::min" | "isize::max" => Some(TyKind::Int(IntTy::Isize)),
            "core::mem::align_of" | "mem::align_of" | "core::mem::size_of" | "mem::size_of" => {
                Some(TyKind::Uint(UintTy::Usize))
            }
            "core::any::type_name" | "any::type_name" => {
                Some(TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable))
            }
            "str::to_string" => self.string_ty(),
            "str::trim" => Some(TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable)),
            "core::hint::unreachable_unchecked" | "hint::unreachable_unchecked" => {
                Some(TyKind::Never)
            }
            "u8::from_le_bytes" => Some(TyKind::Uint(UintTy::U8)),
            "u16::from_le_bytes" => Some(TyKind::Uint(UintTy::U16)),
            "u32::from_le_bytes" => Some(TyKind::Uint(UintTy::U32)),
            "u64::from_le_bytes" => Some(TyKind::Uint(UintTy::U64)),
            "u128::from_le_bytes" => Some(TyKind::Uint(UintTy::U128)),
            "usize::from_le_bytes" => Some(TyKind::Uint(UintTy::Usize)),
            "i8::from_le_bytes" => Some(TyKind::Int(IntTy::I8)),
            "i16::from_le_bytes" => Some(TyKind::Int(IntTy::I16)),
            "i32::from_le_bytes" => Some(TyKind::Int(IntTy::I32)),
            "i64::from_le_bytes" => Some(TyKind::Int(IntTy::I64)),
            "i128::from_le_bytes" => Some(TyKind::Int(IntTy::I128)),
            "isize::from_le_bytes" => Some(TyKind::Int(IntTy::Isize)),
            "f32::from_bits" => Some(TyKind::Float(FloatTy::F32)),
            "f64::from_bits" => Some(TyKind::Float(FloatTy::F64)),
            "char::from_u32" => self.option_of(TyKind::Char),
            "char::is_whitespace" => Some(TyKind::Bool),
            "u8::from_str_radix" => self.result_of(TyKind::Uint(UintTy::U8)),
            "u16::from_str_radix" => self.result_of(TyKind::Uint(UintTy::U16)),
            "u32::from_str_radix" => self.result_of(TyKind::Uint(UintTy::U32)),
            "u64::from_str_radix" => self.result_of(TyKind::Uint(UintTy::U64)),
            "u128::from_str_radix" => self.result_of(TyKind::Uint(UintTy::U128)),
            "usize::from_str_radix" => self.result_of(TyKind::Uint(UintTy::Usize)),
            "i8::from_str_radix" => self.result_of(TyKind::Int(IntTy::I8)),
            "i16::from_str_radix" => self.result_of(TyKind::Int(IntTy::I16)),
            "i32::from_str_radix" => self.result_of(TyKind::Int(IntTy::I32)),
            "i64::from_str_radix" => self.result_of(TyKind::Int(IntTy::I64)),
            "i128::from_str_radix" => self.result_of(TyKind::Int(IntTy::I128)),
            "isize::from_str_radix" => self.result_of(TyKind::Int(IntTy::Isize)),
            _ => self.intrinsic_constructor_type(path_str),
        }
    }

    pub(super) fn primitive_from_bytes_return_type(path_str: &str) -> Option<TyKind> {
        let (owner, method) = path_str.split_once("::")?;
        if !matches!(method, "from_le_bytes" | "from_be_bytes" | "from_ne_bytes") {
            return None;
        }
        match owner {
            "u8" => Some(TyKind::Uint(UintTy::U8)),
            "u16" => Some(TyKind::Uint(UintTy::U16)),
            "u32" => Some(TyKind::Uint(UintTy::U32)),
            "u64" => Some(TyKind::Uint(UintTy::U64)),
            "u128" => Some(TyKind::Uint(UintTy::U128)),
            "usize" => Some(TyKind::Uint(UintTy::Usize)),
            "i8" => Some(TyKind::Int(IntTy::I8)),
            "i16" => Some(TyKind::Int(IntTy::I16)),
            "i32" => Some(TyKind::Int(IntTy::I32)),
            "i64" => Some(TyKind::Int(IntTy::I64)),
            "i128" => Some(TyKind::Int(IntTy::I128)),
            "isize" => Some(TyKind::Int(IntTy::Isize)),
            _ => None,
        }
    }

    pub(super) fn is_extern_type_path(path: &str) -> bool {
        matches!(
            path.split("::").next(),
            Some(
                "core"
                    | "alloc"
                    | "std"
                    | "anyos_std"
                    | "proc_macro"
                    | "proc_macro2"
                    | "quote"
                    | "syn"
                    | "serde"
                    | "dynlink",
            )
        )
    }

    pub(super) fn lookup_intrinsic_def_by_path(&self, full_path: &str) -> Option<DefId> {
        self.resolve
            .intrinsic_fns
            .iter()
            .find_map(|(&def_id, path)| {
                if path == full_path {
                    Some(def_id)
                } else {
                    None
                }
            })
    }

    pub(super) fn def_ids_share_intrinsic_path(&self, a: DefId, b: DefId) -> bool {
        let Some(a_path) = self.resolve.intrinsic_fns.get(&a) else {
            return false;
        };
        self.resolve
            .intrinsic_fns
            .get(&b)
            .is_some_and(|b_path| a_path == b_path)
    }

    pub(super) fn trait_defs_refer_to_same_nominal_trait(&self, a: DefId, b: DefId) -> bool {
        if a == b || self.def_ids_share_intrinsic_path(a, b) {
            return true;
        }
        let Some(a_name) = self.trait_names.get(&a) else {
            return false;
        };
        self.trait_names
            .get(&b)
            .is_some_and(|b_name| a_name == b_name)
    }

    pub(super) fn intrinsic_enum_variant_type(&self, path_str: &str) -> Option<TyKind> {
        let (parent_path, variant_name) = path_str.rsplit_once("::")?;
        match parent_path {
            "Ordering" => {
                if matches!(
                    variant_name,
                    "Relaxed" | "Release" | "Acquire" | "AcqRel" | "SeqCst"
                ) {
                    Some(self.atomic_ordering_ty())
                } else if matches!(variant_name, "Less" | "Equal" | "Greater") {
                    Some(self.comparison_ordering_ty())
                } else {
                    None
                }
            }
            "core::cmp::Ordering" if matches!(variant_name, "Less" | "Equal" | "Greater") => {
                Some(self.comparison_ordering_ty())
            }
            "core::sync::atomic::Ordering" => {
                if matches!(
                    variant_name,
                    "Relaxed" | "Release" | "Acquire" | "AcqRel" | "SeqCst"
                ) {
                    Some(self.atomic_ordering_ty())
                } else {
                    None
                }
            }
            "std::sync::atomic::Ordering" => {
                if matches!(
                    variant_name,
                    "Relaxed" | "Release" | "Acquire" | "AcqRel" | "SeqCst"
                ) {
                    Some(self.atomic_ordering_ty())
                } else {
                    None
                }
            }
            "proc_macro::TokenTree" | "proc_macro2::TokenTree"
                if matches!(variant_name, "Group" | "Punct" | "Ident" | "Literal") =>
            {
                Some(TyKind::Adt(
                    self.lookup_intrinsic_def_by_path(parent_path)
                        .unwrap_or(SYNTH_PROC_MACRO_TOKEN_TREE_DEF_ID),
                    vec![],
                ))
            }
            "proc_macro::Spacing" | "proc_macro2::Spacing"
                if matches!(variant_name, "Joint" | "Alone") =>
            {
                Some(TyKind::Adt(
                    self.lookup_intrinsic_def_by_path(parent_path)
                        .unwrap_or(SYNTH_PROC_MACRO_SPACING_DEF_ID),
                    vec![],
                ))
            }
            "proc_macro::Delimiter" | "proc_macro2::Delimiter"
                if matches!(variant_name, "Parenthesis" | "Bracket" | "Brace" | "None") =>
            {
                Some(TyKind::Adt(
                    self.lookup_intrinsic_def_by_path(parent_path)
                        .unwrap_or(SYNTH_PROC_MACRO_DELIMITER_DEF_ID),
                    vec![],
                ))
            }
            _ => None,
        }
    }

    pub(super) fn intrinsic_constructor_type(&mut self, path_str: &str) -> Option<TyKind> {
        match path_str {
            "Option::Some"
            | "Option::None"
            | "core::option::Option::Some"
            | "core::option::Option::None" => {
                let sym = self.interner.lookup("Option")?;
                let def_id = *self.type_name_to_def.get(&sym)?;
                Some(TyKind::Adt(
                    def_id,
                    vec![self.fresh_infer(InferKind::General)],
                ))
            }
            "Result::Ok"
            | "Result::Err"
            | "core::result::Result::Ok"
            | "core::result::Result::Err" => {
                let sym = self.interner.lookup("Result")?;
                let def_id = *self.type_name_to_def.get(&sym)?;
                Some(TyKind::Adt(
                    def_id,
                    vec![
                        self.fresh_infer(InferKind::General),
                        self.fresh_infer(InferKind::General),
                    ],
                ))
            }
            "NonZeroUsize::new" | "core::num::NonZeroUsize::new" => {
                let sym = self.interner.lookup("NonZeroUsize")?;
                let nonzero_def_id = *self.type_name_to_def.get(&sym)?;
                self.option_of(TyKind::Adt(nonzero_def_id, vec![]))
            }
            "VecDeque::new"
            | "VecDeque::with_capacity"
            | "alloc::collections::VecDeque::new"
            | "alloc::collections::VecDeque::with_capacity"
            | "std::collections::VecDeque::new"
            | "std::collections::VecDeque::with_capacity" => {
                let def_id = self
                    .interner
                    .lookup("VecDeque")
                    .and_then(|sym| self.type_name_to_def.get(&sym).copied())
                    .or_else(|| self.lookup_intrinsic_def_by_path("alloc::collections::VecDeque"))
                    .or_else(|| self.lookup_intrinsic_def_by_path("std::collections::VecDeque"))
                    .or_else(|| self.resolve_qualified_type_path("alloc::collections::VecDeque"))
                    .or_else(|| self.resolve_qualified_type_path("std::collections::VecDeque"))?;
                Some(TyKind::Adt(
                    def_id,
                    vec![self.fresh_infer(InferKind::General)],
                ))
            }
            _ => None,
        }
    }

    /// Check if a path string like "u32::MAX" is a primitive associated constant.
    /// Returns the type if so.
    pub(super) fn primitive_assoc_const_type(path: &str) -> Option<TyKind> {
        match path {
            "u8::MAX" | "u8::MIN" => Some(TyKind::Uint(UintTy::U8)),
            "u16::MAX" | "u16::MIN" => Some(TyKind::Uint(UintTy::U16)),
            "u32::MAX" | "u32::MIN" => Some(TyKind::Uint(UintTy::U32)),
            "u64::MAX" | "u64::MIN" => Some(TyKind::Uint(UintTy::U64)),
            "u128::MAX" | "u128::MIN" => Some(TyKind::Uint(UintTy::U128)),
            "usize::MAX" | "usize::MIN" => Some(TyKind::Uint(UintTy::Usize)),
            "i8::MAX" | "i8::MIN" => Some(TyKind::Int(IntTy::I8)),
            "i16::MAX" | "i16::MIN" => Some(TyKind::Int(IntTy::I16)),
            "i32::MAX" | "i32::MIN" => Some(TyKind::Int(IntTy::I32)),
            "i64::MAX" | "i64::MIN" => Some(TyKind::Int(IntTy::I64)),
            "i128::MAX" | "i128::MIN" => Some(TyKind::Int(IntTy::I128)),
            "isize::MAX" | "isize::MIN" => Some(TyKind::Int(IntTy::Isize)),
            "f32::MAX" | "f32::MIN" | "f32::MIN_POSITIVE" | "f32::INFINITY"
            | "f32::NEG_INFINITY" | "f32::NAN" | "f32::EPSILON" => {
                Some(TyKind::Float(FloatTy::F32))
            }
            "f64::MAX" | "f64::MIN" | "f64::MIN_POSITIVE" | "f64::INFINITY"
            | "f64::NEG_INFINITY" | "f64::NAN" | "f64::EPSILON" => {
                Some(TyKind::Float(FloatTy::F64))
            }
            "core::f64::consts::E"
            | "core::f64::consts::FRAC_1_PI"
            | "core::f64::consts::FRAC_1_SQRT_2"
            | "core::f64::consts::FRAC_2_PI"
            | "core::f64::consts::FRAC_2_SQRT_PI"
            | "core::f64::consts::FRAC_PI_2"
            | "core::f64::consts::FRAC_PI_3"
            | "core::f64::consts::FRAC_PI_4"
            | "core::f64::consts::FRAC_PI_6"
            | "core::f64::consts::FRAC_PI_8"
            | "core::f64::consts::LN_2"
            | "core::f64::consts::LN_10"
            | "core::f64::consts::LOG2_10"
            | "core::f64::consts::LOG2_E"
            | "core::f64::consts::LOG10_2"
            | "core::f64::consts::LOG10_E"
            | "core::f64::consts::PI"
            | "core::f64::consts::SQRT_2" => Some(TyKind::Float(FloatTy::F64)),
            "core::f32::consts::E"
            | "core::f32::consts::FRAC_1_PI"
            | "core::f32::consts::FRAC_1_SQRT_2"
            | "core::f32::consts::FRAC_2_PI"
            | "core::f32::consts::FRAC_2_SQRT_PI"
            | "core::f32::consts::FRAC_PI_2"
            | "core::f32::consts::FRAC_PI_3"
            | "core::f32::consts::FRAC_PI_4"
            | "core::f32::consts::FRAC_PI_6"
            | "core::f32::consts::FRAC_PI_8"
            | "core::f32::consts::LN_2"
            | "core::f32::consts::LN_10"
            | "core::f32::consts::LOG2_10"
            | "core::f32::consts::LOG2_E"
            | "core::f32::consts::LOG10_2"
            | "core::f32::consts::LOG10_E"
            | "core::f32::consts::PI"
            | "core::f32::consts::SQRT_2" => Some(TyKind::Float(FloatTy::F32)),
            "anyos_std::fs::O_READ"
            | "anyos_std::fs::O_WRITE"
            | "anyos_std::fs::O_CREATE"
            | "anyos_std::fs::O_TRUNC"
            | "anyos_std::fs::O_APPEND"
            | "anyos_std::fs::O_SYNC" => Some(TyKind::Uint(UintTy::U32)),
            _ => None,
        }
    }

    pub(super) fn is_vec_def(&self, def_id: DefId) -> bool {
        self.interner
            .lookup("Vec")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
            || self.local_type_name_is(def_id, "Vec")
            || self.is_known_type_path(def_id, "Vec")
    }

    pub(super) fn is_vec_deque_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "VecDeque") || self.is_known_type_path(def_id, "VecDeque")
    }

    pub(super) fn is_range_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "Range") || self.is_known_type_path(def_id, "Range")
    }

    fn is_into_iter_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "IntoIter") || self.is_known_type_path(def_id, "IntoIter")
    }

    pub(super) fn vec_into_iter_ty(&self, elem_ty: TyKind) -> Option<TyKind> {
        self.interner
            .lookup("IntoIter")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            .or_else(|| {
                self.qualified_type_names
                    .iter()
                    .find_map(|(path, candidate)| {
                        (path == "alloc::vec::IntoIter"
                            || path == "std::vec::IntoIter"
                            || path.ends_with("::vec::IntoIter")
                            || path.ends_with("::IntoIter"))
                        .then_some(*candidate)
                    })
            })
            .map(|def_id| TyKind::Adt(def_id, vec![elem_ty]))
    }

    fn is_hash_map_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "HashMap") || self.is_known_type_path(def_id, "HashMap")
    }

    fn is_hash_set_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "HashSet") || self.is_known_type_path(def_id, "HashSet")
    }

    pub(super) fn is_btree_map_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "BTreeMap") || self.is_known_type_path(def_id, "BTreeMap")
    }

    pub(super) fn is_btree_set_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "BTreeSet") || self.is_known_type_path(def_id, "BTreeSet")
    }

    fn is_punctuated_def(&self, def_id: DefId) -> bool {
        self.local_type_name_is(def_id, "Punctuated")
            || self.is_known_type_path(def_id, "Punctuated")
            || self.qualified_type_names.iter().any(|(path, candidate)| {
                *candidate == def_id
                    && (path == "Punctuated"
                        || path == "crate::Punctuated"
                        || path.ends_with("::Punctuated"))
            })
    }

    pub(super) fn is_string_def(&self, def_id: DefId) -> bool {
        self.interner
            .lookup("String")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
            || self.local_type_name_is(def_id, "String")
            || self.is_known_type_path(def_id, "String")
    }

    pub(super) fn string_ty(&self) -> Option<TyKind> {
        self.interner
            .lookup("String")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            .map(|def_id| TyKind::Adt(def_id, vec![]))
    }

    pub(super) fn is_known_type_path(&self, def_id: DefId, name: &str) -> bool {
        self.resolve
            .intrinsic_fns
            .get(&def_id)
            .is_some_and(|path| path == name || path.ends_with(&format!("::{name}")))
            || self.qualified_type_names.iter().any(|(path, candidate)| {
                *candidate == def_id && (path == name || path.ends_with(&format!("::{name}")))
            })
    }

    fn local_type_name_is(&self, def_id: DefId, name: &str) -> bool {
        self.type_name_to_def
            .iter()
            .any(|(sym, candidate)| *candidate == def_id && self.interner.resolve(*sym) == name)
    }

    pub(super) fn is_result_def(&self, def_id: DefId) -> bool {
        self.interner
            .lookup("Result")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
            || self.local_type_name_is(def_id, "Result")
            || self.is_known_type_path(def_id, "Result")
    }

    pub(super) fn is_option_def(&self, def_id: DefId) -> bool {
        self.interner
            .lookup("Option")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
            || self.local_type_name_is(def_id, "Option")
            || self.is_known_type_path(def_id, "Option")
    }

    pub(super) fn is_box_def(&self, def_id: DefId) -> bool {
        self.interner
            .lookup("Box")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
            || self.local_type_name_is(def_id, "Box")
            || self.is_known_type_path(def_id, "Box")
    }

    pub(super) fn is_nonzero_usize_def(&self, def_id: DefId) -> bool {
        self.interner
            .lookup("NonZeroUsize")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
            || self
                .resolve
                .intrinsic_fns
                .get(&def_id)
                .is_some_and(|path| path.ends_with("NonZeroUsize"))
    }

    fn is_token_stream_def(&self, def_id: DefId) -> bool {
        self.qualified_type_names.iter().any(|(path, candidate)| {
            *candidate == def_id
                && (path == "TokenStream"
                    || path == "crate::TokenStream"
                    || path == "proc_macro::TokenStream"
                    || path == "proc_macro2::TokenStream"
                    || path.ends_with("::TokenStream"))
        }) || self
            .interner
            .lookup("TokenStream")
            .and_then(|sym| self.type_name_to_def.get(&sym).copied())
            == Some(def_id)
    }

    pub(super) fn option_inner_ty(&self, ty: &TyKind) -> Option<TyKind> {
        match ty {
            TyKind::Adt(def_id, substs) if self.is_option_def(*def_id) && substs.len() == 1 => {
                Some(substs[0].clone())
            }
            _ => None,
        }
    }

    pub(super) fn iter_item_ty(&self, ty: &TyKind) -> Option<TyKind> {
        match ty {
            TyKind::Slice(elem) | TyKind::Array(elem, _) => Some(elem.as_ref().clone()),
            TyKind::Adt(def_id, substs) if self.is_vec_def(*def_id) && substs.len() == 1 => {
                Some(substs[0].clone())
            }
            TyKind::Adt(def_id, substs) if self.is_into_iter_def(*def_id) && substs.len() == 1 => {
                Some(substs[0].clone())
            }
            TyKind::Projection(self_ty, Some(trait_def_id), assoc_name)
                if self.trait_def_name_is(*trait_def_id, "IntoIterator")
                    && self.symbol_name_is(*assoc_name, "IntoIter") =>
            {
                let TyKind::Param(param_idx) = self.shallow_resolve(self_ty.as_ref().clone())
                else {
                    return None;
                };
                let item_sym = self.interner.lookup("Item")?;
                self.current_generic_assoc_bindings
                    .get(&(param_idx, *trait_def_id, item_sym))
                    .cloned()
                    .or_else(|| {
                        Some(TyKind::Projection(
                            Box::new(TyKind::Param(param_idx)),
                            Some(*trait_def_id),
                            item_sym,
                        ))
                    })
            }
            _ => None,
        }
    }

    pub(super) fn symbol_name_is(&self, sym: Symbol, expected: &str) -> bool {
        self.interner.resolve(sym) == expected
    }

    pub(super) fn trait_def_name_is(&self, trait_def_id: DefId, expected: &str) -> bool {
        self.trait_names
            .get(&trait_def_id)
            .is_some_and(|name| self.symbol_name_is(*name, expected))
            || self
                .resolve
                .intrinsic_fns
                .get(&trait_def_id)
                .is_some_and(|path| path.rsplit("::").next() == Some(expected))
    }

    pub(super) fn callable_output_ty(&self, ty: &TyKind) -> Option<TyKind> {
        match self.shallow_resolve(ty.clone()) {
            TyKind::FnDef(def_id, _) => self
                .fn_sigs
                .get(&def_id)
                .map(|(_, ret)| ret.clone())
                .or_else(|| self.intrinsic_fn_value_output_ty(def_id)),
            TyKind::FnPtr(_, ret) => Some(*ret),
            TyKind::Adt(def_id, substs) if self.enum_variant_fields.contains_key(&def_id) => {
                Some(TyKind::Adt(def_id, substs))
            }
            _ => None,
        }
    }

    pub(super) fn callable_map_output_ty(
        &mut self,
        input_ty: &TyKind,
        callable_ty: &TyKind,
        span: Span,
    ) -> Option<TyKind> {
        match self.shallow_resolve(callable_ty.clone()) {
            TyKind::FnDef(def_id, _) => {
                let (params, ret) = self.fn_sigs.get(&def_id).cloned().or_else(|| {
                    self.intrinsic_fn_value_output_ty(def_id)
                        .map(|ret| (vec![input_ty.clone()], ret))
                })?;
                if let Some(param) = params.first() {
                    self.unify(input_ty, param, span);
                }
                Some(ret)
            }
            TyKind::FnPtr(params, ret) => {
                if let Some(param) = params.first() {
                    self.unify(input_ty, param, span);
                }
                Some(*ret)
            }
            _ => None,
        }
    }

    fn intrinsic_fn_value_output_ty(&self, def_id: DefId) -> Option<TyKind> {
        match self.resolve.intrinsic_fns.get(&def_id)?.as_str() {
            "str::trim" | "core::str::trim" | "std::str::trim" => {
                Some(TyKind::Ref(Box::new(TyKind::Str), Mutability::Immutable))
            }
            "str::to_string" | "core::str::to_string" | "std::str::to_string" => self.string_ty(),
            _ => None,
        }
    }

    pub(super) fn primitive_byte_width(&self, ty: &TyKind) -> Option<usize> {
        match ty {
            TyKind::Uint(UintTy::U8) | TyKind::Int(IntTy::I8) => Some(1),
            TyKind::Uint(UintTy::U16) | TyKind::Int(IntTy::I16) => Some(2),
            TyKind::Uint(UintTy::U32) | TyKind::Int(IntTy::I32) => Some(4),
            TyKind::Uint(UintTy::U64) | TyKind::Int(IntTy::I64) => Some(8),
            TyKind::Uint(UintTy::U128) | TyKind::Int(IntTy::I128) => Some(16),
            TyKind::Uint(UintTy::Usize) | TyKind::Int(IntTy::Isize) => Some(8),
            _ => None,
        }
    }

    pub(super) fn is_integer_ty(ty: &TyKind) -> bool {
        matches!(ty, TyKind::Uint(_) | TyKind::Int(_))
    }
}
