//! Resolve pattern names in the current scope. Record new bindings so
//! closures can distinguish local variables from constants and variants.
use super::*;

impl<'a> Resolver<'a> {
    /// Define bindings introduced by a pattern
    pub(super) fn resolve_pattern_binding(&mut self, pat: &HirPattern) {
        match pat {
            HirPattern::Ident(hir_id, name, _, None, _)
                if self.interner.resolve(*name).starts_with(|c: char| c.is_ascii_uppercase())
                    && self.lookup(*name, Namespace::Value).is_some() =>
            {
                // A variant or a constant that already exists, not a new name
                if let Some(definition) = self.lookup(*name, Namespace::Value) {
                    self.resolutions.insert(*hir_id, definition);
                }
            }
            HirPattern::Ident(hir_id, name, _, sub, _) => {
                let did = self.alloc_synthetic_def_id();
                self.define(*name, Namespace::Value, did);
                self.resolutions.insert(*hir_id, did);
                self.variables.insert(did);
                if let Some(sub) = sub {
                    self.resolve_pattern_binding(sub);
                }
            }
            HirPattern::Tuple(pats, _) | HirPattern::Slice(pats, _) => {
                for p in pats {
                    self.resolve_pattern_binding(p);
                }
            }
            HirPattern::Struct(path, fields, _, _) => {
                self.resolve_path(path, Namespace::Type, HirId(u32::MAX));
                for fp in fields {
                    self.resolve_pattern_binding(&fp.pat);
                }
            }
            HirPattern::TupleStruct(path, pats, _) => {
                self.resolve_path(path, Namespace::Value, HirId(u32::MAX));
                for p in pats {
                    self.resolve_pattern_binding(p);
                }
            }
            HirPattern::Ref(p, _, _) | HirPattern::RefBinding(p, _, _) => {
                self.resolve_pattern_binding(p)
            }
            HirPattern::Or(pats, _) => {
                for p in pats {
                    self.resolve_pattern_binding(p);
                }
            }
            HirPattern::Path(id, path) => {
                self.resolve_path(path, Namespace::Value, *id);
            }
            HirPattern::Wildcard(_)
            | HirPattern::Rest(_)
            | HirPattern::Literal(_, _)
            | HirPattern::Range(_, _, _, _) => {}
        }
    }
}
