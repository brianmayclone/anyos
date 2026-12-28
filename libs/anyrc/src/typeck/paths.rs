//! What a path means as a type or a value.
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use super::{MAYBE_UNINIT_DEF_ID, ConstVal, FloatTy, IntTy, TyKind, TypeChecker, UintTy};

impl<'a> TypeChecker<'a> {
    pub(super) fn resolve_const_value_by_path(&self, path: &HirPath) -> Option<&(ConstVal, TyKind)> {
        if path.segments.is_empty() {
            return None;
        }

        if path.segments.len() == 1 {
            let name = path.segments[0].ident;
            if !self.current_module_path.is_empty() {
                let mut parts = self
                    .current_module_path
                    .iter()
                    .map(|sym| self.interner.resolve(*sym).to_string())
                    .collect::<Vec<_>>();
                parts.push(self.interner.resolve(name).to_string());
                let qualified = parts.join("::");
                if let Some(def_id) = self.qualified_const_names.get(&qualified) {
                    return self.const_values.get(def_id);
                }
            }
            let module_key = self.module_key_from_symbols(&self.current_module_path);
            if let Some(alias_target) = self.scoped_type_aliases.get(&(module_key, name)) {
                if let Some(value) = self.lookup_qualified_const_value(alias_target) {
                    return Some(value);
                }
            }
            if let Some(def_id) = self.const_name_to_def.get(&name) {
                return self.const_values.get(def_id);
            }
        }

        let path_str = path
            .segments
            .iter()
            .map(|seg| self.interner.resolve(seg.ident).to_string())
            .collect::<Vec<_>>()
            .join("::");
        self.resolve_qualified_const_value(&path_str)
    }

    fn resolve_qualified_const_value(&self, path: &str) -> Option<&(ConstVal, TyKind)> {
        if let Some(value) = self.lookup_qualified_const_value(path) {
            return Some(value);
        }

        let expanded = self.expanded_value_path(path);
        if expanded != path {
            return self.lookup_qualified_const_value(&expanded);
        }

        None
    }

    fn lookup_qualified_const_value(&self, path: &str) -> Option<&(ConstVal, TyKind)> {
        let normalized = path.strip_prefix("crate::").unwrap_or(path);
        self.qualified_const_names
            .get(path)
            .or_else(|| self.qualified_const_names.get(normalized))
            .or_else(|| {
                self.qualified_const_names
                    .get(&format!("crate::{}", normalized))
            })
            .and_then(|def_id| self.const_values.get(def_id))
    }

    fn expanded_value_path(&self, path: &str) -> String {
        let Some((first, rest)) = path.split_once("::") else {
            return path.to_string();
        };

        let module_key = self.module_key_from_symbols(&self.current_module_path);
        if let Some(first_sym) = self.interner.lookup(first) {
            if let Some(alias_target) = self
                .scoped_type_aliases
                .get(&(module_key.clone(), first_sym))
            {
                return format!("{}::{}", alias_target, rest);
            }
        }

        if let Some(alias_target) = self.module_aliases.get(&(module_key, first.to_string())) {
            return format!("{}::{}", alias_target, rest);
        }

        path.to_string()
    }

    pub(super) fn infer_path_type(&mut self, path: &HirPath, expr_id: HirId) -> TyKind {
        let path_str = path
            .segments
            .iter()
            .map(|seg| self.interner.resolve(seg.ident).to_string())
            .collect::<Vec<_>>()
            .join("::");
        if let Some(ty) = Self::primitive_assoc_const_type(&path_str) {
            return ty;
        }
        if let Some(ty) = self.intrinsic_enum_variant_type(&path_str) {
            return ty;
        }

        if let Some((owner, name, ty)) = self.generic_param_assoc_const_type(path) {
            self.param_consts.insert(expr_id, (owner, name));
            return ty;
        }
        if let [owner @ .., name] = path.segments.as_slice() {
            if !owner.is_empty() {
                let owner = self.path_segments_to_ty(owner);
                if let Some(ty) = self.note_assoc_const(expr_id, &owner, name.ident) {
                    return ty;
                }
            }
        }

        if let Some(&def_id) = self.resolve.resolutions.get(&expr_id) {
            // Intrinsic function from core/alloc, or primitive associated constant?
            if let Some(path_str) = self.resolve.intrinsic_fns.get(&def_id) {
                if let Some(ty) = Self::primitive_assoc_const_type(path_str) {
                    return ty;
                }
                if let Some(ty) = self.intrinsic_constructor_type(path_str) {
                    return ty;
                }
                if let Some(ty) = self.intrinsic_enum_variant_type(path_str) {
                    return ty;
                }
                if matches!(
                    path_str.as_str(),
                    "core::mem::size_of" | "std::mem::size_of"
                ) {
                    if let Some(last) = path.segments.last() {
                        return TyKind::FnDef(def_id, self.type_args_from_segment(last));
                    }
                }
                return TyKind::FnDef(def_id, vec![]);
            }
            // Enum variant resolved by the name resolver. Unit variants are
            // values of the enum type; tuple/struct variants remain callable
            // constructors and are handled by call/struct-literal paths.
            if let Some(&enum_def_id) = self.resolver_variant_to_enum.get(&def_id) {
                let variant_name = path.segments.last().map(|segment| segment.ident);
                let is_unit_variant = variant_name
                    .and_then(|name| {
                        self.enum_variant_fields
                            .get(&enum_def_id)
                            .and_then(|variants| {
                                variants.iter().find(|(variant, _)| *variant == name)
                            })
                    })
                    .is_some_and(|(_, fields)| fields.is_empty());
                if is_unit_variant {
                    let type_args = path
                        .segments
                        .get(path.segments.len().saturating_sub(2))
                        .map(|segment| self.type_args_from_segment(segment))
                        .unwrap_or_default();
                    return self.fresh_adt_ty(enum_def_id, type_args);
                }
                return TyKind::FnDef(def_id, vec![]);
            }
            // Function?
            if self.fn_sigs.contains_key(&def_id) {
                return TyKind::FnDef(def_id, vec![]);
            }
            // Local variable?
            if let Some(ty) = self.local_types.get(&def_id) {
                return ty.clone();
            }
            // Struct (unit struct used as value)?
            if self.struct_defs.contains_key(&def_id) {
                return self.fresh_adt_ty(def_id, vec![]);
            }
            if let Some(ty) = self.enum_variant_type_from_path(path) {
                return ty;
            }
            // Enum variant? The resolver assigned a synthetic DefId.
            // For a path like Color::Red, the resolver resolved to a variant DefId.
            // We need to find which enum this variant belongs to.
            // Look at the path: if 2 segments, first is enum name.
            if path.segments.len() == 2 {
                let enum_name = path.segments[0].ident;
                if let Some(&enum_def_id) = self.type_name_to_def.get(&enum_name) {
                    return TyKind::Adt(enum_def_id, vec![]);
                }
            }
            // Const item?
            if let Some((_, ty)) = self.const_values.get(&def_id) {
                return ty.clone();
            }
            // Static item?
            if let Some((_, ty, _, _)) = self.static_defs.get(&def_id) {
                return ty.clone();
            }
            return TyKind::Error;
        }
        TyKind::Error
    }

    fn generic_param_assoc_const_type(&self, path: &HirPath) -> Option<(TyKind, Symbol, TyKind)> {
        if path.segments.len() != 2 {
            return None;
        }
        let param = path.segments[0].ident;
        let assoc_name = path.segments[1].ident;
        let param_idx = *self.current_generic_params.get(&param)?;
        self.current_generic_bounds
            .get(&param_idx)?
            .iter()
            .find_map(|trait_def_id| {
                self.trait_assoc_consts
                    .get(trait_def_id)?
                    .iter()
                    .find_map(|(name, ty)| {
                        (*name == assoc_name)
                            .then(|| (TyKind::Param(param_idx), assoc_name, ty.clone()))
                    })
            })
    }

    pub(super) fn infer_qualified_path_type(&mut self, qpath: &HirQualifiedPath, expr_id: HirId) -> TyKind {
        if let Some(name) = qpath.path.segments.last() {
            let owner = self.hir_ty_to_ty(&qpath.self_ty);
            if let Some(ty) = self.note_assoc_const(expr_id, &owner, name.ident) {
                return ty;
            }
        }
        if qpath.trait_path.is_none() {
            if let HirTy::Path(self_path) = qpath.self_ty.as_ref() {
                if let (Some(base), Some(assoc)) =
                    (self_path.segments.last(), qpath.path.segments.last())
                {
                    let path_str = format!(
                        "{}::{}",
                        self.interner.resolve(base.ident),
                        self.interner.resolve(assoc.ident)
                    );
                    if let Some(ty) = Self::primitive_assoc_const_type(&path_str) {
                        return ty;
                    }
                    if let Some(ty) = self.intrinsic_enum_variant_type(&path_str) {
                        return ty;
                    }
                }
            }
        }

        if let Some(&def_id) = self.resolve.resolutions.get(&expr_id) {
            if let Some(path_str) = self.resolve.intrinsic_fns.get(&def_id) {
                if let Some(ty) = Self::primitive_assoc_const_type(path_str) {
                    return ty;
                }
                if let Some(ty) = self.intrinsic_constructor_type(path_str) {
                    return ty;
                }
                return TyKind::FnDef(def_id, vec![]);
            }
            if self.fn_sigs.contains_key(&def_id) {
                return TyKind::FnDef(def_id, vec![]);
            }
            if let Some((_, ty)) = self.const_values.get(&def_id) {
                return ty.clone();
            }
            if let Some((_, ty, _, _)) = self.static_defs.get(&def_id) {
                return ty.clone();
            }
        }

        if qpath.path.segments.is_empty() {
            return TyKind::Error;
        }
        self.qualified_path_to_ty(qpath)
    }

    fn trait_def_from_path(&self, path: &HirPath) -> Option<DefId> {
        self.resolve_trait_bound_def(path)
    }

    fn qualified_path_to_ty(&self, qpath: &HirQualifiedPath) -> TyKind {
        let Some(assoc_segment) = qpath.path.segments.last() else {
            return TyKind::Error;
        };
        let self_ty = self.hir_ty_to_ty(&qpath.self_ty);
        let trait_def_id = qpath
            .trait_path
            .as_ref()
            .and_then(|path| self.trait_def_from_path(path));

        self.resolve_generic_assoc_binding(TyKind::Projection(
            Box::new(self_ty),
            trait_def_id,
            assoc_segment.ident,
        ))
    }

    fn projection_for_param_assoc(&self, param_idx: u32, assoc_name: Symbol) -> TyKind {
        let trait_def_id = self
            .current_generic_bounds
            .get(&param_idx)
            .and_then(|bounds| {
                bounds.iter().copied().find(|trait_def_id| {
                    self.trait_assoc_types
                        .get(trait_def_id)
                        .is_some_and(|names| names.contains(&assoc_name))
                })
            });
        self.resolve_generic_assoc_binding(TyKind::Projection(
            Box::new(TyKind::Param(param_idx)),
            trait_def_id,
            assoc_name,
        ))
    }

    pub(super) fn resolve_qualified_type_path(&self, path: &str) -> Option<DefId> {
        if !path.contains("::") {
            if let Some(sym) = self.interner.lookup(path) {
                if let Some(target) = self.scoped_type_aliases.get(&(String::new(), sym)) {
                    if target != path {
                        if let Some(def_id) = self.resolve_qualified_type_path(target) {
                            return Some(def_id);
                        }
                    }
                }
            }
        }

        if let Some((first, rest)) = path.split_once("::") {
            let module_key = self.module_key_from_symbols(&self.current_module_path);
            if let Some(first_sym) = self.interner.lookup(first) {
                if let Some(alias_target) = self
                    .scoped_type_aliases
                    .get(&(module_key.clone(), first_sym))
                {
                    let expanded = format!("{}::{}", alias_target, rest);
                    if Self::is_extern_type_path(&expanded) {
                        if let Some(def_id) = self.lookup_intrinsic_def_by_path(&expanded) {
                            return Some(def_id);
                        }
                    }
                    if let Some(def_id) = self
                        .qualified_type_names
                        .get(&expanded)
                        .or_else(|| {
                            self.qualified_type_names
                                .get(&format!("crate::{}", expanded))
                        })
                        .copied()
                    {
                        return Some(def_id);
                    }
                }
            }
            if let Some(alias_target) = self
                .module_aliases
                .get(&(module_key.clone(), first.to_string()))
            {
                let expanded = format!("{}::{}", alias_target, rest);
                if Self::is_extern_type_path(&expanded) {
                    if let Some(def_id) = self.lookup_intrinsic_def_by_path(&expanded) {
                        return Some(def_id);
                    }
                }
                if let Some(def_id) = self
                    .qualified_type_names
                    .get(&expanded)
                    .or_else(|| {
                        self.qualified_type_names
                            .get(&format!("crate::{}", expanded))
                    })
                    .copied()
                {
                    return Some(def_id);
                }
            }
        }

        self.qualified_type_names
            .get(path)
            .copied()
            .or_else(|| self.resolve_reexported_qualified_type_path(path))
    }

    fn resolve_reexported_qualified_type_path(&self, path: &str) -> Option<DefId> {
        let (module_path, local_name) = path.rsplit_once("::")?;
        let local_sym = self.interner.lookup(local_name)?;
        let normalized_module = if module_path == "crate" {
            ""
        } else {
            module_path.strip_prefix("crate::").unwrap_or(module_path)
        };
        let alias_target = self
            .scoped_type_aliases
            .get(&(normalized_module.to_string(), local_sym))?;
        self.qualified_type_names
            .get(alias_target)
            .or_else(|| {
                self.qualified_type_names
                    .get(&format!("crate::{}", alias_target))
            })
            .copied()
    }

    pub(super) fn resolve_scoped_type_name(&self, name: Symbol) -> Option<DefId> {
        let name_str = self.interner.resolve(name);
        let module_key = self.module_key_from_symbols(&self.current_module_path);
        if let Some(target) = self.scoped_type_aliases.get(&(module_key, name)) {
            if let Some(def_id) = self.resolve_qualified_type_path(target) {
                return Some(def_id);
            }
        }
        if self.current_module_path.is_empty() {
            return self
                .qualified_type_names
                .get(name_str)
                .copied()
                .or_else(|| {
                    self.qualified_type_names
                        .get(&format!("crate::{}", name_str))
                        .copied()
                })
                .or_else(|| self.type_name_to_def.get(&name).copied());
        }

        let mut parts = self
            .current_module_path
            .iter()
            .map(|sym| self.interner.resolve(*sym).to_string())
            .collect::<Vec<_>>();
        parts.push(name_str.to_string());
        let path = parts.join("::");
        self.resolve_qualified_type_path(&path)
            .or_else(|| self.type_name_to_def.get(&name).copied())
    }

    fn resolve_scoped_type_alias(&self, name: Symbol) -> Option<TyKind> {
        let name_str = self.interner.resolve(name);
        if !self.current_module_path.is_empty() {
            let mut parts = self
                .current_module_path
                .iter()
                .map(|sym| self.interner.resolve(*sym).to_string())
                .collect::<Vec<_>>();
            parts.push(name_str.to_string());
            let path = parts.join("::");
            if let Some(ty) = self.qualified_type_aliases.get(&path) {
                return Some(ty.clone());
            }
        }
        self.type_aliases.get(&name).cloned()
    }

    pub(super) fn resolve_qualified_type_alias(&self, path: &str) -> Option<TyKind> {
        if let Some((first, rest)) = path.split_once("::") {
            let module_key = self.module_key_from_symbols(&self.current_module_path);
            if let Some(first_sym) = self.interner.lookup(first) {
                if let Some(alias_target) = self
                    .scoped_type_aliases
                    .get(&(module_key.clone(), first_sym))
                {
                    let expanded = format!("{}::{}", alias_target, rest);
                    if let Some(ty) = self.qualified_type_aliases.get(&expanded) {
                        return Some(ty.clone());
                    }
                }
            }
            if let Some(alias_target) = self
                .module_aliases
                .get(&(module_key.clone(), first.to_string()))
            {
                let expanded = format!("{}::{}", alias_target, rest);
                if let Some(ty) = self.qualified_type_aliases.get(&expanded) {
                    return Some(ty.clone());
                }
            }
        }
        self.qualified_type_aliases
            .get(path)
            .or_else(|| {
                self.qualified_type_aliases
                    .get(path.strip_prefix("crate::").unwrap_or(path))
            })
            .cloned()
    }

    pub(super) fn expanded_type_path(&self, path: &str) -> String {
        let Some((first, rest)) = path.split_once("::") else {
            return path.to_string();
        };

        let module_key = self.module_key_from_symbols(&self.current_module_path);
        if let Some(first_sym) = self.interner.lookup(first) {
            if let Some(alias_target) = self
                .scoped_type_aliases
                .get(&(module_key.clone(), first_sym))
            {
                return format!("{}::{}", alias_target, rest);
            }
        }

        if let Some(alias_target) = self.module_aliases.get(&(module_key, first.to_string())) {
            return format!("{}::{}", alias_target, rest);
        }

        path.to_string()
    }

    pub(super) fn path_segments_to_ty(&self, segments: &[HirPathSegment]) -> TyKind {
        if segments.is_empty() {
            return TyKind::Error;
        }
        let last_segment = &segments[segments.len() - 1];
        let full_path = if segments.len() >= 2 {
            Some(
                segments
                    .iter()
                    .map(|seg| self.interner.resolve(seg.ident))
                    .collect::<Vec<_>>()
                    .join("::"),
            )
        } else {
            None
        };

        if segments.len() >= 2 {
            let first_sym = segments[0].ident;
            let assoc_name = segments[1].ident;
            let first_str = self.interner.resolve(first_sym);

            if first_str == "Self" {
                if let Some(concrete_ty) = self.current_impl_assoc_types.get(&assoc_name) {
                    return concrete_ty.clone();
                }

                let self_ty = self.current_self_ty.clone().unwrap_or(TyKind::Error);
                let trait_def_id = match self_ty {
                    TyKind::Adt(def_id, _) if self.trait_assoc_types.contains_key(&def_id) => {
                        Some(def_id)
                    }
                    _ => None,
                };
                return self.resolve_generic_assoc_binding(TyKind::Projection(
                    Box::new(self_ty), trait_def_id, assoc_name,
                ));
            }

            if let Some(&param_idx) = self.current_generic_params.get(&first_sym) {
                return self.projection_for_param_assoc(param_idx, assoc_name);
            }
        }

        if let Some(full_path) = &full_path {
            match full_path.as_str() {
                "core::cmp::Ordering" => return self.comparison_ordering_ty(),
                "core::sync::atomic::Ordering" => return self.atomic_ordering_ty(),
                _ => {}
            }
        }

        let name = self.interner.resolve(last_segment.ident);
        match name {
            "i8" => TyKind::Int(IntTy::I8),
            "i16" => TyKind::Int(IntTy::I16),
            "i32" => TyKind::Int(IntTy::I32),
            "i64" => TyKind::Int(IntTy::I64),
            "i128" => TyKind::Int(IntTy::I128),
            "isize" => TyKind::Int(IntTy::Isize),
            "u8" => TyKind::Uint(UintTy::U8),
            "u16" => TyKind::Uint(UintTy::U16),
            "u32" => TyKind::Uint(UintTy::U32),
            "u64" => TyKind::Uint(UintTy::U64),
            "u128" => TyKind::Uint(UintTy::U128),
            "usize" => TyKind::Uint(UintTy::Usize),
            "f32" => TyKind::Float(FloatTy::F32),
            "f64" => TyKind::Float(FloatTy::F64),
            "bool" => TyKind::Bool,
            "char" => TyKind::Char,
            "str" => TyKind::Str,
            "Self" => self.current_self_ty.clone().unwrap_or(TyKind::Error),
            _ => {
                let sym = last_segment.ident;
                if let Some(&idx) = self.current_generic_params.get(&sym) {
                    return TyKind::Param(idx);
                }
                let owner = match &full_path {
                    Some(path) => Some(self.expanded_type_path(path)),
                    None => {
                        let module = self.module_key_from_symbols(&self.current_module_path);
                        self.scoped_type_aliases.get(&(module, sym)).cloned()
                    }
                };
                if matches!(
                    owner.as_deref(),
                    Some("core::mem::MaybeUninit" | "std::mem::MaybeUninit")
                ) {
                    return TyKind::Adt(
                        MAYBE_UNINIT_DEF_ID,
                        self.type_args_from_segment(last_segment),
                    );
                }
                if let Some(full_path) = &full_path {
                    if let Some(iter_ty) = self.std_slice_iter_ty(full_path, last_segment) {
                        return iter_ty;
                    }
                    if let Some(alias_ty) = self.resolve_qualified_type_alias(full_path) {
                        let type_args = self.type_args_from_segment(last_segment);
                        return self.substitute_params(&alias_ty, &type_args);
                    }
                }
                if let Some(full_path) = &full_path {
                    if Self::is_extern_type_path(full_path) {
                        if let Some(def_id) = self.lookup_intrinsic_def_by_path(full_path) {
                            let type_args = self.type_args_from_segment(last_segment);
                            return TyKind::Adt(def_id, type_args);
                        }
                    }
                }
                if let Some(full_path) = &full_path {
                    if let Some(def_id) = self.resolve_qualified_type_path(full_path) {
                        let type_args = self.type_args_from_segment(last_segment);
                        return TyKind::Adt(def_id, type_args);
                    }
                }
                if let Some(alias_ty) = self.resolve_scoped_type_alias(sym) {
                    let type_args = self.type_args_from_segment(last_segment);
                    self.substitute_params(&alias_ty, &type_args)
                } else if let Some(def_id) = self.resolve_scoped_type_name(sym) {
                    let type_args = self.type_args_from_segment(last_segment);
                    TyKind::Adt(def_id, type_args)
                } else {
                    if let Some(full_path) = &full_path {
                        if let Some(def_id) = self.lookup_intrinsic_def_by_path(full_path) {
                            return TyKind::Adt(def_id, self.type_args_from_segment(last_segment));
                        }
                    }
                    if let Some(def_id) = self.lookup_intrinsic_def_by_path(name) {
                        return TyKind::Adt(def_id, self.type_args_from_segment(last_segment));
                    }
                    TyKind::Error
                }
            }
        }
    }

    pub(super) fn type_args_from_segment(&self, segment: &HirPathSegment) -> Vec<TyKind> {
        segment
            .args
            .as_ref()
            .map(|args| {
                args.args
                    .iter()
                    .filter_map(|arg| match arg {
                        HirGenericArg::Type(ty) => Some(self.hir_ty_to_ty(ty)),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn enum_variant_type_from_path(&self, path: &HirPath) -> Option<TyKind> {
        if path.segments.len() < 2 {
            return None;
        }
        let variant_name = path.segments.last()?.ident;
        let parent_ty = self.path_segments_to_ty(&path.segments[..path.segments.len() - 1]);
        let resolved_parent = self.shallow_resolve(parent_ty);
        let TyKind::Adt(enum_def_id, substs) = resolved_parent else {
            return None;
        };
        let variants = self.enum_variant_fields.get(&enum_def_id)?;
        if variants.iter().any(|(name, _)| *name == variant_name) {
            Some(TyKind::Adt(enum_def_id, substs))
        } else {
            None
        }
    }

    pub(super) fn hir_ty_to_ty(&self, ty: &HirTy) -> TyKind {
        match ty {
            HirTy::Path(path) => self.path_segments_to_ty(&path.segments),
            HirTy::QualifiedPath(qpath) => self.qualified_path_to_ty(qpath),
            HirTy::Reference(_, inner, mutability, _) => {
                TyKind::Ref(Box::new(self.hir_ty_to_ty(inner)), *mutability)
            }
            HirTy::RawPtr(inner, mutability, _) => {
                TyKind::RawPtr(Box::new(self.hir_ty_to_ty(inner)), *mutability)
            }
            HirTy::Tuple(tys, _) => {
                let inner: Vec<TyKind> = tys.iter().map(|t| self.hir_ty_to_ty(t)).collect();
                if inner.is_empty() {
                    TyKind::Unit
                } else {
                    TyKind::Tuple(inner)
                }
            }
            HirTy::Array(inner, len_expr, _) => {
                let n = self.array_len(len_expr);
                TyKind::Array(Box::new(self.hir_ty_to_ty(inner)), n)
            }
            HirTy::Slice(inner, _) => TyKind::Slice(Box::new(self.hir_ty_to_ty(inner))),
            HirTy::FnPtr(params, ret, _) => {
                let ptys: Vec<TyKind> = params.iter().map(|t| self.hir_ty_to_ty(t)).collect();
                let rty = ret
                    .as_ref()
                    .map(|t| self.hir_ty_to_ty(t))
                    .unwrap_or(TyKind::Unit);
                TyKind::FnPtr(ptys, Box::new(rty))
            }
            HirTy::DynTrait(bounds, _) => {
                for bound in bounds {
                    if bound.path.segments.is_empty() {
                        continue;
                    }
                    let sym = bound.path.segments[0].ident;
                    if let Some(&def_id) = self.type_name_to_def.get(&sym) {
                        return TyKind::DynTrait(def_id);
                    }
                }
                TyKind::Error
            }
            HirTy::MacroCall(_, _) => TyKind::Error,
            HirTy::Never(_) => TyKind::Never,
            HirTy::Infer(_) => TyKind::Error,
        }
    }
}
