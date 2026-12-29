//! First pass: what the crate and its modules declare.
use crate::hir::*;
use crate::intern::Symbol;
use crate::prelude::*;
use super::{AssocTypeImpl, TyKind, TypeChecker, UNKNOWN_FN};

impl<'a> TypeChecker<'a> {
    pub(super) fn collect_qualified_type_names(&mut self, items: &[HirItem], prefix: &mut Vec<Symbol>) {
        for item in items {
            match &item.kind {
                HirItemKind::Struct(s) => self.register_qualified_type(prefix, s.name, s.def_id),
                HirItemKind::Enum(e) => self.register_qualified_type(prefix, e.name, e.def_id),
                HirItemKind::Trait(t) => self.register_qualified_type(prefix, t.name, t.def_id),
                HirItemKind::Mod(m) => {
                    self.register_qualified_type(prefix, m.name, m.def_id);
                    if let Some(sub_items) = &m.items {
                        prefix.push(m.name);
                        self.collect_qualified_type_names(sub_items, prefix);
                        prefix.pop();
                    }
                }
                _ => {}
            }
        }

        for item in items {
            if let HirItemKind::Use(u) = &item.kind {
                self.collect_module_alias(prefix, u);
                self.collect_scoped_type_alias(prefix, u);
            }
        }
    }

    pub(super) fn collect_scoped_type_aliases_recursive(
        &mut self,
        items: &[HirItem],
        prefix: &mut Vec<Symbol>,
    ) {
        for item in items {
            if let HirItemKind::Use(u) = &item.kind {
                self.collect_module_alias(prefix, u);
                self.collect_scoped_type_alias(prefix, u);
            }
        }

        for item in items {
            if let HirItemKind::Mod(m) = &item.kind {
                if let Some(sub_items) = &m.items {
                    prefix.push(m.name);
                    self.collect_scoped_type_aliases_recursive(sub_items, prefix);
                    prefix.pop();
                }
            }
        }
    }

    fn register_qualified_type(&mut self, prefix: &[Symbol], name: Symbol, def_id: DefId) {
        let mut parts = prefix
            .iter()
            .map(|sym| self.interner.resolve(*sym).to_string())
            .collect::<Vec<_>>();
        parts.push(self.interner.resolve(name).to_string());
        let path = parts.join("::");
        self.qualified_type_names.insert(path.clone(), def_id);
        self.qualified_type_names
            .insert(format!("crate::{}", path), def_id);
    }

    fn register_simple_type_name(&mut self, name: Symbol, def_id: DefId) {
        self.type_name_to_def.entry(name).or_insert(def_id);
    }

    pub(super) fn collect_qualified_const_names(&mut self, items: &[HirItem], prefix: &mut Vec<Symbol>) {
        for item in items {
            match &item.kind {
                HirItemKind::Const(c) => {
                    let mut parts = prefix
                        .iter()
                        .map(|sym| self.interner.resolve(*sym).to_string())
                        .collect::<Vec<_>>();
                    parts.push(self.interner.resolve(c.name).to_string());
                    let path = parts.join("::");
                    self.qualified_const_names.insert(path.clone(), c.def_id);
                    self.qualified_const_names
                        .insert(format!("crate::{}", path), c.def_id);
                    if prefix.is_empty() {
                        self.const_name_to_def.insert(c.name, c.def_id);
                    }
                }
                HirItemKind::Mod(m) => {
                    if let Some(sub_items) = &m.items {
                        prefix.push(m.name);
                        self.collect_qualified_const_names(sub_items, prefix);
                        prefix.pop();
                    }
                }
                _ => {}
            }
        }
    }

    fn qualified_name_for_current_module(&self, name: Symbol) -> String {
        let mut parts = self
            .current_module_path
            .iter()
            .map(|sym| self.interner.resolve(*sym).to_string())
            .collect::<Vec<_>>();
        parts.push(self.interner.resolve(name).to_string());
        parts.join("::")
    }

    pub(super) fn module_key_from_symbols(&self, prefix: &[Symbol]) -> String {
        prefix
            .iter()
            .map(|sym| self.interner.resolve(*sym).to_string())
            .collect::<Vec<_>>()
            .join("::")
    }

    fn module_has_local_type(&self, module_key: &str, name: Symbol) -> bool {
        let name_str = self.interner.resolve(name);
        let path = if module_key.is_empty() {
            name_str.to_string()
        } else {
            format!("{}::{}", module_key, name_str)
        };
        self.qualified_type_names.contains_key(&path)
            || self
                .qualified_type_names
                .contains_key(&format!("crate::{}", path))
    }

    fn normalize_crate_path(&self, path: &[Symbol]) -> String {
        path.iter()
            .filter_map(|sym| {
                let part = self.interner.resolve(*sym);
                if part == "crate" {
                    None
                } else {
                    Some(part.to_string())
                }
            })
            .collect::<Vec<_>>()
            .join("::")
    }

    fn normalize_use_target(&self, module_prefix: &[Symbol], path: &[Symbol]) -> String {
        let mut parts = Vec::new();
        let mut idx = 0;
        let mut rooted = false;
        if let Some(first) = path.first() {
            match self.interner.resolve(*first) {
                "crate" => {
                    rooted = true;
                    idx = 1;
                }
                "self" => {
                    parts.extend(
                        module_prefix
                            .iter()
                            .map(|sym| self.interner.resolve(*sym).to_string()),
                    );
                    rooted = true;
                    idx = 1;
                }
                "super" => {
                    parts.extend(
                        module_prefix
                            .iter()
                            .take(module_prefix.len().saturating_sub(1))
                            .map(|sym| self.interner.resolve(*sym).to_string()),
                    );
                    rooted = true;
                    idx = 1;
                }
                _ => {}
            }
        }
        parts.extend(
            path[idx..]
                .iter()
                .map(|sym| self.interner.resolve(*sym).to_string()),
        );
        let target = self.expand_scoped_alias_target(&parts.join("::"));
        if !rooted && !module_prefix.is_empty() && !Self::is_compiler_known_external_path(&target) {
            let mut relative_parts = module_prefix
                .iter()
                .map(|sym| self.interner.resolve(*sym).to_string())
                .collect::<Vec<_>>();
            relative_parts.extend(
                path.iter()
                    .map(|sym| self.interner.resolve(*sym).to_string()),
            );
            let relative = self.expand_scoped_alias_target(&relative_parts.join("::"));
            if self.qualified_or_module_path_exists(&relative) {
                return relative;
            }
        }
        target
    }

    fn qualified_or_module_path_exists(&self, path: &str) -> bool {
        self.qualified_type_names.contains_key(path)
            || self
                .qualified_type_names
                .contains_key(&format!("crate::{}", path))
            || self.qualified_type_names.keys().any(|known| {
                known
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with("::"))
            })
            || self.qualified_type_names.keys().any(|known| {
                known
                    .strip_prefix("crate::")
                    .and_then(|known| known.strip_prefix(path))
                    .is_some_and(|rest| rest.starts_with("::"))
            })
    }

    fn expand_scoped_alias_target(&self, target: &str) -> String {
        let parts = target.split("::").collect::<Vec<_>>();
        for idx in 0..parts.len() {
            let module_key = parts[..idx].join("::");
            let Some(name) = self.interner.lookup(parts[idx]) else {
                continue;
            };
            if let Some(alias_target) = self.scoped_type_aliases.get(&(module_key, name)) {
                let rest = parts[idx + 1..].join("::");
                if rest.is_empty() {
                    return alias_target.clone();
                }
                return format!("{}::{}", alias_target, rest);
            }
        }
        target.to_string()
    }

    fn is_compiler_known_external_path(path: &str) -> bool {
        matches!(path, "core" | "std" | "alloc")
    }

    fn extern_glob_names(path: &str) -> &'static [&'static str] {
        match path {
            "core" | "std" => &[
                "borrow",
                "boxed",
                "cell",
                "cmp",
                "collections",
                "error",
                "f32",
                "f64",
                "ffi",
                "fmt",
                "hash",
                "io",
                "iter",
                "marker",
                "mem",
                "net",
                "num",
                "ops",
                "path",
                "rc",
                "result",
                "str",
                "string",
                "sync",
                "time",
                "vec",
            ],
            "alloc" => &[
                "borrow",
                "boxed",
                "collections",
                "ffi",
                "rc",
                "string",
                "sync",
                "vec",
            ],
            _ => &[],
        }
    }

    fn collect_scoped_type_alias(&mut self, module_prefix: &[Symbol], use_tree: &HirUseTree) {
        match &use_tree.kind {
            HirUseTreeKind::Simple(alias) => {
                let trailing_self = use_tree
                    .path
                    .last()
                    .map(|sym| self.interner.resolve(*sym) == "self")
                    .unwrap_or(false);
                let full_path: Vec<Symbol> = if trailing_self && use_tree.path.len() >= 2 {
                    use_tree.path[..use_tree.path.len() - 1].to_vec()
                } else {
                    use_tree.path.clone()
                };
                let local_name = alias.unwrap_or_else(|| {
                    if trailing_self && use_tree.path.len() >= 2 {
                        use_tree.path[use_tree.path.len() - 2]
                    } else {
                        *use_tree.path.last().unwrap()
                    }
                });
                let target = self.normalize_use_target(module_prefix, &full_path);
                if target.is_empty() {
                    return;
                }
                let module_key = self.module_key_from_symbols(module_prefix);
                self.scoped_type_aliases
                    .insert((module_key, local_name), target);
            }
            HirUseTreeKind::Nested(trees) => {
                for sub in trees {
                    let mut path = use_tree.path.clone();
                    path.extend_from_slice(&sub.path);
                    let combined = HirUseTree {
                        id: sub.id,
                        vis: sub.vis,
                        path,
                        kind: sub.kind.clone(),
                        span: sub.span,
                    };
                    self.collect_scoped_type_alias(module_prefix, &combined);
                }
            }
            HirUseTreeKind::Glob => {
                let target = self.normalize_use_target(module_prefix, &use_tree.path);
                if target.is_empty() {
                    return;
                }
                let module_key = self.module_key_from_symbols(module_prefix);
                if Self::is_compiler_known_external_path(&target) {
                    for name in Self::extern_glob_names(&target) {
                        if let Some(sym) = self.interner.lookup(name) {
                            self.scoped_type_aliases
                                .insert((module_key.clone(), sym), format!("{}::{}", target, name));
                        }
                    }
                    return;
                }
                let aliases = self
                    .scoped_type_aliases
                    .iter()
                    .filter_map(|((source_module, name), alias_target)| {
                        (source_module == &target).then_some((*name, alias_target.clone()))
                    })
                    .collect::<Vec<_>>();
                for (name, alias_target) in aliases {
                    if self.module_has_local_type(&module_key, name) {
                        continue;
                    }
                    self.scoped_type_aliases
                        .insert((module_key.clone(), name), alias_target);
                }
            }
        }
    }

    fn collect_module_alias(&mut self, module_prefix: &[Symbol], use_tree: &HirUseTree) {
        match &use_tree.kind {
            HirUseTreeKind::Simple(alias) => {
                let trailing_self = use_tree
                    .path
                    .last()
                    .map(|sym| self.interner.resolve(*sym) == "self")
                    .unwrap_or(false);
                let full_path: Vec<Symbol> = if trailing_self && use_tree.path.len() >= 2 {
                    use_tree.path[..use_tree.path.len() - 1].to_vec()
                } else {
                    use_tree.path.clone()
                };
                let local_name = alias.unwrap_or_else(|| {
                    if trailing_self && use_tree.path.len() >= 2 {
                        use_tree.path[use_tree.path.len() - 2]
                    } else {
                        *use_tree.path.last().unwrap()
                    }
                });
                if full_path.is_empty() {
                    return;
                }
                let local = self.interner.resolve(local_name).to_string();
                let target = self.normalize_use_target(module_prefix, &full_path);
                if !target.is_empty() {
                    let module_key = self.module_key_from_symbols(module_prefix);
                    self.module_aliases.insert((module_key, local), target);
                }
            }
            HirUseTreeKind::Nested(trees) => {
                for sub in trees {
                    let mut path = use_tree.path.clone();
                    path.extend_from_slice(&sub.path);
                    let combined = HirUseTree {
                        id: sub.id,
                        vis: sub.vis,
                        path,
                        kind: sub.kind.clone(),
                        span: sub.span,
                    };
                    self.collect_module_alias(module_prefix, &combined);
                }
            }
            HirUseTreeKind::Glob => {}
        }
    }

    /// Module aliases must be available to signatures even when their
    /// defining module follows the caller, as imported interfaces do.
    pub(super) fn collect_module_type_aliases(&mut self, items: &[HirItem]) {
        for item in items {
            match &item.kind {
                HirItemKind::TypeAlias(_) => self.collect_item(item),
                HirItemKind::Mod(module) => {
                    if let Some(children) = &module.items {
                        self.current_module_path.push(module.name);
                        self.collect_module_type_aliases(children);
                        self.current_module_path.pop();
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_item_recursive(&mut self, items: &[HirItem]) {
        for item in items {
            self.collect_item(item);
        }
    }

    pub(super) fn collect_item(&mut self, item: &HirItem) {
        match &item.kind {
            HirItemKind::Mod(m) => {
                if let Some(sub_items) = &m.items {
                    self.current_module_path.push(m.name);
                    self.collect_item_recursive(sub_items);
                    self.current_module_path.pop();
                }
                return;
            }
            HirItemKind::Fn(f) => {
                let (
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                    added_generics,
                ) = self.push_generic_scope(&f.generics.params);
                if added_generics > 0 {
                    self.generic_fn_defs.insert(f.def_id, added_generics);
                    let indices = f
                        .generics
                        .params
                        .iter()
                        .filter_map(|gp| match gp {
                            HirGenericParam::Type(name, _, _, _) => {
                                self.current_generic_params.get(name).copied()
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    self.generic_fn_param_indices.insert(f.def_id, indices);
                }
                let const_indices = f
                    .generics
                    .params
                    .iter()
                    .filter_map(|gp| match gp {
                        HirGenericParam::Const(name, _, _) => {
                            self.current_const_generic_params.get(name).copied()
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if !const_indices.is_empty() {
                    self.generic_fn_const_param_indices
                        .insert(f.def_id, const_indices);
                }

                let params: Vec<TyKind> =
                    f.params.iter().map(|p| self.hir_ty_to_ty(&p.ty)).collect();
                let ret = f
                    .ret_ty
                    .as_ref()
                    .map(|t| self.hir_ty_to_ty(t))
                    .unwrap_or(TyKind::Unit);
                if !f.is_unsafe && f.abi.is_none() && f.generics.params.is_empty()
                    && self.current_self_ty.is_none()
                {
                    self.plain_rust_fns.insert(f.def_id);
                }
                self.fn_sigs.insert(f.def_id, (params, ret));
                if !self.current_fn_bounds.is_empty() {
                    let bounds = self.current_fn_bounds.iter().map(|(index, bound)| (*index, bound.clone()));
                    let bounds = bounds.collect();
                    self.fn_bounds.insert(f.def_id, bounds);
                }
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            HirItemKind::Struct(s) => {
                let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
                    self.push_generic_scope(&s.generics.params);
                let saved_self_ty = self.current_self_ty.clone();
                let self_substs = s
                    .generics
                    .params
                    .iter()
                    .filter_map(|param| {
                        if let HirGenericParam::Type(name, _, _, _) = param {
                            self.current_generic_params
                                .get(name)
                                .copied()
                                .map(TyKind::Param)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                let adt_generic_count = self_substs.len();
                self.current_self_ty = Some(TyKind::Adt(s.def_id, self_substs));
                let fields: Vec<(Symbol, TyKind)> = s
                    .fields
                    .iter()
                    .map(|f| (f.name, self.hir_ty_to_ty(&f.ty)))
                    .collect();
                self.struct_defs.insert(s.def_id, fields);
                self.register_simple_type_name(s.name, s.def_id);
                self.adt_generic_counts.insert(s.def_id, adt_generic_count);
                if s.derives_copy {
                    self.copy_types.insert(s.def_id);
                }
                self.current_self_ty = saved_self_ty;
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            HirItemKind::Enum(e) => {
                let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
                    self.push_generic_scope(&e.generics.params);
                let saved_self_ty = self.current_self_ty.clone();
                let self_substs = e
                    .generics
                    .params
                    .iter()
                    .filter_map(|param| {
                        if let HirGenericParam::Type(name, _, _, _) = param {
                            self.current_generic_params
                                .get(name)
                                .copied()
                                .map(TyKind::Param)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                let adt_generic_count = self_substs.len();
                self.current_self_ty = Some(TyKind::Adt(e.def_id, self_substs));
                self.register_simple_type_name(e.name, e.def_id);
                self.adt_generic_counts.insert(e.def_id, adt_generic_count);
                if e.derives_copy {
                    self.copy_types.insert(e.def_id);
                }
                // Collect variant field types
                let mut variants = Vec::new();
                for v in &e.variants {
                    let field_tys = match &v.fields {
                        HirVariantFields::Unit => vec![],
                        HirVariantFields::Tuple(tys) => {
                            tys.iter().map(|t| self.hir_ty_to_ty(t)).collect()
                        }
                        HirVariantFields::Struct(fields) => {
                            let named_fields = fields
                                .iter()
                                .map(|f| (f.name, self.hir_ty_to_ty(&f.ty)))
                                .collect::<Vec<_>>();
                            let field_tys = named_fields.iter().map(|(_, ty)| ty.clone()).collect();
                            self.enum_variant_named_fields
                                .insert((e.def_id, v.name), named_fields);
                            field_tys
                        }
                    };
                    variants.push((v.name, field_tys));
                }
                self.enum_variant_fields.insert(e.def_id, variants);
                self.current_self_ty = saved_self_ty;
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            HirItemKind::TypeAlias(ta) => {
                if self.type_alias_def_tys.contains_key(&ta.def_id) {
                    return;
                }
                let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
                    self.push_generic_scope(&ta.generics.params);
                if let Some(ty) = &ta.ty {
                    let alias_ty = self.hir_ty_to_ty(ty);
                    let qualified_name = self.qualified_name_for_current_module(ta.name);
                    self.qualified_type_aliases
                        .insert(qualified_name, alias_ty.clone());
                    self.type_alias_def_tys.insert(ta.def_id, alias_ty.clone());
                    if self.current_module_path.is_empty() {
                        self.type_aliases.insert(ta.name, alias_ty);
                    }
                }
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            HirItemKind::Impl(ib) => {
                let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
                    self.push_generic_scope(&ib.generics.params);
                let saved_self_ty = self.current_self_ty.clone();
                self.current_self_ty = Some(self.hir_ty_to_ty(&ib.self_ty));
                let saved_assoc_types = core::mem::take(&mut self.current_impl_assoc_types);
                for sub in &ib.items {
                    if let HirItemKind::TypeAlias(HirTypeAlias { name, ty: Some(ty), .. }) = &sub.kind {
                        let ty = self.hir_ty_to_ty(ty);
                        self.current_impl_assoc_types.insert(*name, ty);
                    }
                }
                for sub in &ib.items {
                    if let HirItemKind::Fn(f) = &sub.kind {
                        self.impl_self_ty_by_method.insert(
                            f.def_id,
                            self.current_self_ty.clone().unwrap_or(TyKind::Error),
                        );
                    }
                }
                if let Some(TyKind::Adt(self_def_id, _)) = self
                    .current_self_ty
                    .clone()
                    .map(|ty| self.shallow_resolve(ty))
                {
                    for sub in &ib.items {
                        if let HirItemKind::Fn(f) = &sub.kind {
                            self.impl_methods_by_type
                                .entry(self_def_id)
                                .or_default()
                                .push((f.name, f.def_id));
                        }
                    }
                }
                if let Some(trait_ref) = &ib.trait_ref {
                    self.collect_index_impl(ib, trait_ref);
                    self.collect_deref_impl(ib, trait_ref);
                    self.collect_operator_impl(ib, trait_ref);
                    self.collect_from_impl(trait_ref);
                    self.collect_partial_eq_impl(trait_ref);
                }
                // Register Self as an alias for the impl'd type
                if let HirTy::Path(p) = &ib.self_ty {
                    if !p.segments.is_empty() {
                        let self_ty_name = p.segments[0].ident;
                        if let Some(TyKind::Adt(def_id, _)) = self
                            .current_self_ty
                            .clone()
                            .map(|ty| self.shallow_resolve(ty))
                        {
                            if let Some(self_sym) = self.interner.lookup("Self") {
                                self.type_name_to_def.insert(self_sym, def_id);
                            }
                        }
                        // If this is a trait impl, record the mapping
                        if let Some(trait_ref) = &ib.trait_ref {
                            if let Some(trait_def_id) = self.resolve_trait_bound_def(trait_ref) {
                                if trait_ref
                                    .segments
                                    .last()
                                    .is_some_and(|seg| self.interner.resolve(seg.ident) == "Copy")
                                {
                                    if let Some(TyKind::Adt(def_id, _)) = self
                                        .current_self_ty
                                        .clone()
                                        .map(|ty| self.shallow_resolve(ty))
                                    {
                                        self.copy_types.insert(def_id);
                                    }
                                }
                                let mut impl_methods = Vec::new();
                                for sub in &ib.items {
                                    match &sub.kind {
                                        HirItemKind::Fn(f) => {
                                            impl_methods.push((f.name, f.def_id));
                                        }
                                        HirItemKind::TypeAlias(ta) => {
                                            // Associated type: `type Item = Foo;`
                                            if let Some(ref ty) = ta.ty {
                                                let resolved_ty = self.hir_ty_to_ty(ty);
                                                self.assoc_types
                                                    .insert((trait_def_id, ta.name), resolved_ty);
                                                if let Some(self_ty) = self.current_self_ty.clone()
                                                {
                                                    self.assoc_type_impls.push(AssocTypeImpl {
                                                        trait_def_id,
                                                        trait_name: trait_ref
                                                            .segments
                                                            .last()
                                                            .map(|seg| seg.ident)
                                                            .unwrap_or(trait_ref.segments[0].ident),
                                                        self_ty,
                                                        assoc_name: ta.name,
                                                        assoc_ty: self.hir_ty_to_ty(ty),
                                                    });
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                self.trait_impls
                                    .insert((self_ty_name, trait_def_id), impl_methods);
                            }
                            // `==` finds the comparison that the program wrote,
                            // although the trait itself is not part of it.
                            if self.resolve_trait_bound_def(trait_ref).is_none() {
                                let methods = ib.items.iter().filter_map(|item| match &item.kind {
                                    HirItemKind::Fn(f) => Some((f.name, f.def_id)),
                                    _ => None,
                                });
                                self.trait_impls.entry((self_ty_name, UNKNOWN_FN)).or_default().extend(methods);
                            }
                            if self.resolve_trait_bound_def(trait_ref).is_none() {
                                let trait_name = trait_ref
                                    .segments
                                    .last()
                                    .map(|seg| seg.ident)
                                    .unwrap_or(trait_ref.segments[0].ident);
                                for sub in &ib.items {
                                    if let HirItemKind::TypeAlias(ta) = &sub.kind {
                                        if let (Some(self_ty), Some(ty)) =
                                            (self.current_self_ty.clone(), ta.ty.as_ref())
                                        {
                                            self.assoc_type_impls.push(AssocTypeImpl {
                                                trait_def_id: DefId(u32::MAX),
                                                trait_name,
                                                self_ty,
                                                assoc_name: ta.name,
                                                assoc_ty: self.hir_ty_to_ty(ty),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                for sub in &ib.items {
                    if !matches!(sub.kind, HirItemKind::TypeAlias(_)) {
                        self.collect_item(sub);
                    }
                }
                self.current_impl_assoc_types = saved_assoc_types;
                self.current_self_ty = saved_self_ty;
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            HirItemKind::Const(c) => {
                let ty = self.hir_ty_to_ty(&c.ty);
                if let Some(val_expr) = &c.value {
                    if let Some(cv) = self.eval_const_expr(val_expr) {
                        self.const_values.insert(c.def_id, (cv, ty.clone()));
                    }
                }
                let qualified_name = self.qualified_name_for_current_module(c.name);
                self.qualified_const_names
                    .insert(qualified_name.clone(), c.def_id);
                self.qualified_const_names
                    .insert(format!("crate::{}", qualified_name), c.def_id);
                if self.current_module_path.is_empty() {
                    self.const_name_to_def.insert(c.name, c.def_id);
                }
                // Register type so paths can resolve
                self.local_types.insert(c.def_id, ty);
            }
            HirItemKind::Static(s) => {
                let ty = self.hir_ty_to_ty(&s.ty);
                if let Some(val_expr) = &s.value {
                    let bytes = self.static_bytes(&ty, val_expr);
                    self.static_defs
                        .insert(s.def_id, (s.name, ty.clone(), bytes, s.is_mut));
                }
                self.local_types.insert(s.def_id, ty);
            }
            HirItemKind::ExternBlock(eb) => {
                for sub in &eb.items {
                    self.collect_item(sub);
                }
            }
            HirItemKind::Trait(t) => {
                let (old_generics, old_const_generics, old_bounds, old_assoc_bindings, _) =
                    self.push_generic_scope(&t.generics.params);
                let saved_self_ty = self.current_self_ty.clone();
                self.current_self_ty = Some(TyKind::Adt(t.def_id, vec![]));
                // Register trait name so `dyn Trait` can resolve it
                self.register_simple_type_name(t.name, t.def_id);
                self.trait_names.insert(t.def_id, t.name);
                if let Some(self_sym) = self.interner.lookup("Self") {
                    self.type_name_to_def.insert(self_sym, t.def_id);
                }
                // Register trait method signatures and ordering
                let mut methods = Vec::new();
                let mut assoc_type_names = Vec::new();
                let mut assoc_consts = Vec::new();
                for sub in &t.items {
                    match &sub.kind {
                        HirItemKind::Fn(f) => {
                            methods.push((f.name, f.def_id));
                            // Track whether this method has a default body
                            self.trait_default_methods
                                .insert(f.def_id, f.body.is_some());
                        }
                        HirItemKind::TypeAlias(ta) => assoc_type_names.push(ta.name),
                        HirItemKind::Const(c) => {
                            assoc_consts.push((c.name, self.hir_ty_to_ty(&c.ty)));
                        }
                        _ => {}
                    }
                    self.collect_item(sub);
                }
                self.trait_methods.insert(t.def_id, methods);
                self.trait_assoc_types.insert(t.def_id, assoc_type_names);
                self.trait_assoc_consts.insert(t.def_id, assoc_consts);
                self.current_self_ty = saved_self_ty;
                self.pop_generic_scope(
                    old_generics,
                    old_const_generics,
                    old_bounds,
                    old_assoc_bindings,
                );
            }
            _ => {}
        }
    }
}
