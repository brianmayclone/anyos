//! Names and types that a pattern binds.
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use super::{InferKind, TyKind, TypeChecker};

impl<'a> TypeChecker<'a> {
    fn wrap_pattern_binding_ty(&self, ptr_ty: &TyKind, inner: TyKind) -> TyKind {
        match ptr_ty {
            TyKind::Ref(_, mutability) => TyKind::Ref(Box::new(inner), *mutability),
            TyKind::RawPtr(_, mutability) => TyKind::RawPtr(Box::new(inner), *mutability),
            _ => inner,
        }
    }

    fn referenced_pattern_field_ty(
        &self,
        ptr_ty: &TyKind,
        pat: &HirPattern,
        inner: TyKind,
    ) -> TyKind {
        if matches!(pat, HirPattern::RefBinding(_, _, _)) {
            inner
        } else {
            self.wrap_pattern_binding_ty(ptr_ty, inner)
        }
    }

    fn check_variant_owner(&mut self, pat: &HirPattern, ty: &TyKind) {
        let (id, span) = match pat {
            HirPattern::Ident(id, _, _, None, span) | HirPattern::TupleStruct(id, _, _, span) => (*id, *span),
            HirPattern::Path(id, path) => (*id, path.span),
            _ => return,
        };
        let Some(def) = self.resolve.resolutions.get(&id) else { return };
        let Some(&owner) = self.resolve.variant_to_enum.get(def) else { return };
        // Check the enum identity without constraining a still unknown borrow.
        let mut subject = ty.clone();
        while let TyKind::Ref(inner, _) = subject {
            subject = self.shallow_resolve(*inner);
        }
        if let TyKind::Adt(subject_id, _) = &subject {
            if *subject_id != owner {
                let variant_ty = self.fresh_adt_ty(owner, vec![]);
                self.unify(&subject, &variant_ty, span);
            }
        }
    }

    pub(super) fn bind_pattern(&mut self, pat: &HirPattern, ty: TyKind) {
        let resolved_ty = self.shallow_resolve(ty.clone());
        self.check_variant_owner(pat, &resolved_ty);
        match pat {
            HirPattern::Ident(hir_id, _, mutability, sub, _) => {
                if let Some(&def_id) = self.resolve.resolutions.get(hir_id) {
                    if self.resolve.variant_to_enum.contains_key(&def_id) {
                        return;
                    }
                    if *mutability == crate::ast::Mutability::Immutable {
                        self.immutable_bindings.insert(def_id);
                    }
                    self.local_types.insert(def_id, ty.clone());
                }
                if let Some(sub) = sub {
                    self.bind_pattern(sub, ty);
                }
            }
            HirPattern::Tuple(pats, _) => match &resolved_ty {
                TyKind::Tuple(tys) => {
                    for (p, t) in pats.iter().zip(tys.iter()) {
                        self.bind_pattern(p, t.clone());
                    }
                }
                TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                    if let TyKind::Tuple(tys) = self.shallow_resolve(inner.as_ref().clone()) {
                        for (p, t) in pats.iter().zip(tys.iter()) {
                            let wrapped =
                                self.referenced_pattern_field_ty(&resolved_ty, p, t.clone());
                            self.bind_pattern(p, wrapped);
                        }
                    }
                }
                _ => {}
            },
            HirPattern::Slice(pats, span) => {
                let rests = pats.iter().filter(|p| p.slice_rest().is_some()).count();
                if rests > 1 {
                    self.error(*span, "a slice pattern can have only one rest");
                    return;
                }
                let mut sequence = resolved_ty.clone();
                let mut by_ref = None;
                while let TyKind::Ref(inner, access) = sequence {
                    by_ref = Some(access.through(by_ref));
                    sequence = self.shallow_resolve(*inner);
                }
                let mut binding_ty = resolved_ty;
                match &mut binding_ty {
                    TyKind::Ref(_, access) => *access = by_ref.unwrap_or(*access),
                    TyKind::RawPtr(inner, _) => sequence = self.shallow_resolve((**inner).clone()),
                    _ => {}
                }
                let elem = match sequence {
                    TyKind::Array(elem, len) => {
                        let fixed = pats.len() - rests;
                        if Self::const_len_param_idx(len).is_none()
                            && (len < fixed || (rests == 0 && len != fixed))
                        {
                            let need = if rests == 0 { "exactly" } else { "at least" };
                            let unit = if fixed == 1 { "element" } else { "elements" };
                            self.error(*span, &format!(
                                "array pattern requires {need} {fixed} {unit}, found {len}"
                            ));
                            return;
                        }
                        *elem
                    }
                    TyKind::Slice(elem) => *elem,
                    other if Self::is_deferred_ty(&other) => self.fresh_infer(InferKind::General),
                    _ => return,
                };
                for p in pats {
                    if matches!(p, HirPattern::Rest(_)) {
                        continue;
                    }
                    let (p, ty) = if let Some((binding, explicit)) = p.slice_rest() {
                        let access = explicit.or(by_ref).unwrap_or(crate::ast::Mutability::Immutable);
                        let slice = TyKind::Slice(Box::new(elem.clone()));
                        (binding, TyKind::Ref(Box::new(slice), access))
                    } else {
                        (p, self.referenced_pattern_field_ty(&binding_ty, p, elem.clone()))
                    };
                    self.bind_pattern(p, ty);
                }
            }
            HirPattern::Wildcard(_) | HirPattern::Rest(_) => {}
            HirPattern::Ref(inner, _, _) => {
                if let TyKind::Ref(inner_ty, _) = resolved_ty {
                    self.bind_pattern(inner, *inner_ty);
                }
            }
            HirPattern::RefBinding(inner, mutability, _) => {
                self.bind_pattern(inner, TyKind::Ref(Box::new(ty), *mutability));
            }
            HirPattern::Struct(path, fields, _, _) => match &resolved_ty {
                TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                    if let Some(field_tys) = self.pattern_fields(path, inner.as_ref()) {
                        for field in fields {
                            if let Some((_, field_ty)) =
                                field_tys.iter().find(|(name, _)| *name == field.name)
                            {
                                let wrapped = self.referenced_pattern_field_ty(
                                    &resolved_ty,
                                    &field.pat,
                                    field_ty.clone(),
                                );
                                self.bind_pattern(&field.pat, wrapped);
                            }
                        }
                    }
                }
                _ => {
                    if let Some(field_tys) = self.pattern_fields(path, &ty) {
                        for field in fields {
                            if let Some((_, field_ty)) =
                                field_tys.iter().find(|(name, _)| *name == field.name)
                            {
                                self.bind_pattern(&field.pat, field_ty.clone());
                            }
                        }
                    }
                }
            },
            HirPattern::TupleStruct(id, path, pats, _) => match &resolved_ty {
                TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _) => {
                    if let Some(field_tys) = self.pattern_variant_tys(*id, path, inner.as_ref()) {
                        for (pat, field_ty) in pats
                            .iter()
                            .filter(|p| !matches!(p, HirPattern::Rest(_)))
                            .zip(field_tys.iter())
                        {
                            let wrapped = self.referenced_pattern_field_ty(
                                &resolved_ty,
                                pat,
                                field_ty.clone(),
                            );
                            self.bind_pattern(pat, wrapped);
                        }
                    }
                }
                _ => {
                    if let Some(field_tys) = self.pattern_variant_tys(*id, path, &ty) {
                        for (pat, field_ty) in pats
                            .iter()
                            .filter(|p| !matches!(p, HirPattern::Rest(_)))
                            .zip(field_tys.iter())
                        {
                            self.bind_pattern(pat, field_ty.clone());
                        }
                    }
                }
            },
            HirPattern::Or(pats, _) => {
                for pat in pats {
                    self.bind_pattern(pat, ty.clone());
                }
            }
            _ => {}
        }
    }

    fn pattern_fields(&self, path: &HirPath, ty: &TyKind) -> Option<Vec<(Symbol, TyKind)>> {
        let resolved = self.shallow_resolve(ty.clone());
        let TyKind::Adt(def_id, substs) = resolved else {
            return None;
        };

        if let Some(fields) = self.struct_defs.get(&def_id) {
            return Some(
                fields
                    .iter()
                    .map(|(name, field_ty)| (*name, self.substitute_params(field_ty, &substs)))
                    .collect(),
            );
        }

        let variant_name = path.segments.last()?.ident;
        if let Some(fields) = self.enum_variant_named_fields.get(&(def_id, variant_name)) {
            return Some(
                fields
                    .iter()
                    .map(|(name, field_ty)| (*name, self.substitute_params(field_ty, &substs)))
                    .collect(),
            );
        }

        let variants = self.enum_variant_fields.get(&def_id)?;
        let field_tys = variants
            .iter()
            .find(|(name, _)| *name == variant_name)?
            .1
            .iter()
            .enumerate()
            .map(|(idx, field_ty)| {
                let field_name = self
                    .interner
                    .lookup(&idx.to_string())
                    .unwrap_or(Symbol::from_raw(0));
                (field_name, self.substitute_params(field_ty, &substs))
            })
            .collect();
        Some(field_tys)
    }

    fn pattern_variant_tys(&self, id: HirId, path: &HirPath, ty: &TyKind) -> Option<Vec<TyKind>> {
        let resolved = self.shallow_resolve(ty.clone());
        let TyKind::Adt(def_id, substs) = resolved else {
            return None;
        };
        let variant_name = self.resolve.variant_name(id, path)?;
        let variant_str = self.interner.resolve(variant_name);

        if self.is_result_def(def_id) {
            return match (variant_str, substs.as_slice()) {
                ("Ok", [ok_ty, _]) => Some(vec![ok_ty.clone()]),
                ("Err", [_, err_ty]) => Some(vec![err_ty.clone()]),
                _ => None,
            };
        }

        if self.is_option_def(def_id) {
            return match (variant_str, substs.as_slice()) {
                ("Some", [inner_ty]) => Some(vec![inner_ty.clone()]),
                ("None", _) => Some(vec![]),
                _ => None,
            };
        }

        let variants = self.enum_variant_fields.get(&def_id)?;
        let field_tys = variants
            .iter()
            .find(|(name, _)| *name == variant_name)?
            .1
            .iter()
            .map(|field_ty| self.substitute_params(field_ty, &substs))
            .collect();
        Some(field_tys)
    }
}
