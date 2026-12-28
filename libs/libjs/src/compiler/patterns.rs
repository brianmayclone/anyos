//! Destructuring.
use super::*;

impl Compiler {
    /// Re-entering a block needs fresh bindings before evaluating its
    /// initializers. An escaped closure must keep the previous iteration's
    /// cells even if the compiler later reuses the same physical slots.
    pub(super) fn reset_block_bindings(&mut self, pattern: &Pattern) {
        if self.scope().scope_depth == 0 {
            return;
        }
        let mut names = Vec::new();
        Self::collect_pattern_names(pattern, &mut names);
        for name in names {
            if let Some(slot) = self
                .scope()
                .resolve_local_at_current_depth(&name)
                .filter(|&slot| !self.scope().locals[slot as usize].reset_at_entry)
            {
                self.emit(Op::ResetLocal(slot));
            }
        }
    }

    pub(super) fn compile_array_destructure(&mut self, elements: &[Option<Pattern>]) {
        // Stack: [..., iterable]
        // Convert to iterator using GetIterator (calls Symbol.iterator).
        self.emit(Op::GetIterator);
        // Stack: [..., iterator]
        let has_rest = matches!(elements.last(), Some(Some(Pattern::Rest(_))));
        let done_slot = self
            .scope_mut()
            .add_local(String::from("__dstr_iter_done__"));
        self.emit(Op::LoadFalse);
        self.emit(Op::StoreLocal(done_slot));
        self.emit(Op::Pop);

        for elem in elements.iter() {
            match elem {
                None => {
                    // Elision: [,] — advance iterator without binding
                    self.emit(Op::IterNext); // [..., iter, value, has_more]
                    self.emit(Op::Dup); // [..., iter, value, has_more, has_more]
                    self.emit(Op::Not); // [..., iter, value, has_more, done]
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop); // [..., iter, value, has_more]
                    self.emit(Op::Pop); // [..., iter, value]
                    self.emit(Op::Pop); // [..., iter]
                }
                Some(Pattern::Rest(inner)) => {
                    self.emit(Op::IterCollectRest);
                    self.emit(Op::LoadTrue);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.compile_pattern_binding(inner);
                }
                Some(pat) => {
                    // Normal element: get next value from iterator
                    self.emit(Op::IterNext); // [..., iter, value, has_more]
                    self.emit(Op::Dup); // [..., iter, value, has_more, has_more]
                    self.emit(Op::Not); // [..., iter, value, has_more, done]
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop); // [..., iter, value, has_more]
                    self.emit(Op::Pop); // [..., iter, value]  (drop has_more flag)
                    self.compile_pattern_binding(pat);
                    // Stack: [..., iter]
                }
            }
        }
        if !has_rest {
            self.emit(Op::LoadLocal(done_slot));
            let skip_close = self.emit(Op::JumpIfTrue(0));
            self.emit(Op::IteratorClose);
            self.patch_jump(skip_close);
        }
        self.emit(Op::Pop); // pop the iterator
    }

    /// Stack: [source] -> [value]. A computed key goes to `slot` as well when
    /// a rest element has to leave it out later.
    pub(super) fn compile_pattern_property_read(&mut self, prop: &ObjPatProp, slot: Option<u16>) {
        if let Some(key_expr) = &prop.computed {
            self.compile_computed_property_read(key_expr, slot);
        } else {
            self.compile_public_property_read(&prop.key);
        }
    }

    pub(super) fn compile_computed_property_read(&mut self, key: &Expr, slot: Option<u16>) {
        self.compile_expr(key);
        if let Some(slot) = slot {
            self.emit(Op::ToPropertyKey);
            self.emit(Op::StoreLocal(slot));
        }
        self.emit(Op::GetProp);
    }

    pub(super) fn compile_public_property_read(&mut self, name: &str) {
        let key = self.add_const(Constant::String(name.into()));
        // The named opcode reserves #names for class-private access.
        // Destructuring always reads a public key.
        if name.starts_with('#') {
            self.emit(Op::LoadConst(key));
            self.emit(Op::GetProp);
        } else {
            self.emit(Op::GetPropNamed(key));
        }
    }

    /// Stack: [source] -> [source, object with everything but `taken`].
    pub(super) fn compile_object_rest(&mut self, taken: &[TakenKey]) {
        self.emit(Op::Dup);
        for key in taken {
            match key {
                TakenKey::Name(name) => {
                    let key = self.add_const(Constant::String(name.as_str().into()));
                    self.emit(Op::LoadConst(key));
                }
                TakenKey::Slot(slot) => {
                    self.emit(Op::LoadLocal(*slot));
                }
            }
        }
        self.emit(Op::ObjectRest(taken.len() as u16));
    }

    /// The keys an object pattern reads, if a rest element follows them.
    pub(super) fn pattern_taken_keys(&mut self, props: &[ObjPatProp]) -> Vec<TakenKey> {
        if !props.iter().any(|prop| matches!(prop.value, Pattern::Rest(_))) {
            return Vec::new();
        }
        props
            .iter()
            .filter(|prop| !matches!(prop.value, Pattern::Rest(_)))
            .map(|prop| match prop.computed {
                Some(_) => TakenKey::Slot(self.scope_mut().add_local(String::from("__dstr_key__"))),
                None => TakenKey::Name(prop.key.clone()),
            })
            .collect()
    }

    /// Assign to the targets of an object pattern: `({a, [b]: c = 1, ...d} = source)`.
    /// The source stays on the stack.
    pub(super) fn compile_object_assign_pattern(&mut self, props: &[ObjProp]) {
        self.emit(Op::Dup);
        self.emit(Op::RequireObjectCoercible);
        self.emit(Op::Pop);
        let is_rest = |prop: &ObjProp| matches!(&prop.key, PropKey::Ident(k) | PropKey::String(k) if k == "...");
        let rest = props.iter().find(|prop| is_rest(prop));
        let mut taken = Vec::new();
        for prop in props.iter().filter(|prop| !is_rest(prop)) {
            self.emit(Op::Dup);
            match &prop.key {
                PropKey::Computed(key) => {
                    let slot = rest.map(|_| self.scope_mut().add_local(String::from("__dstr_key__")));
                    self.compile_computed_property_read(key, slot);
                    taken.extend(slot.map(TakenKey::Slot));
                }
                PropKey::Ident(name) | PropKey::String(name) => {
                    self.compile_public_property_read(name);
                    taken.push(TakenKey::Name(name.clone()));
                }
                PropKey::Number(number) => {
                    let name = crate::JsValue::Number(*number).to_js_string();
                    self.compile_public_property_read(&name);
                    taken.push(TakenKey::Name(name.into()));
                }
            }
            let Expr::Assign { op: AssignOp::Assign, left, right: default } = &prop.value else {
                self.compile_assign_target(&prop.value);
                continue;
            };
            self.emit(Op::Dup);
            self.emit(Op::LoadUndefined);
            self.emit(Op::StrictEq);
            let skip = self.emit(Op::JumpIfFalse(0));
            self.emit(Op::Pop);
            if let Some(name) = Self::assign_target_inferred_name(left) {
                self.compile_expr_with_name(default, &name);
            } else {
                self.compile_expr(default);
            }
            self.patch_jump(skip);
            self.compile_assign_target(left);
        }
        if let Some(rest) = rest {
            self.compile_object_rest(&taken);
            self.compile_assign_target(&rest.value);
        }
    }

    pub(super) fn compile_object_destructure(&mut self, props: &[ObjPatProp]) {
        // RequireObjectCoercible: null and undefined have no properties.
        self.emit(Op::Dup);
        self.emit(Op::RequireObjectCoercible);
        self.emit(Op::Pop);
        let taken = self.pattern_taken_keys(props);
        let read = props.iter().filter(|prop| !matches!(prop.value, Pattern::Rest(_)));
        for (index, prop) in read.enumerate() {
            let slot = taken.get(index).and_then(TakenKey::slot);
            self.emit(Op::Dup);
            self.compile_pattern_property_read(prop, slot);
            self.compile_pattern_binding(&prop.value);
        }
        let rest = props.iter().find_map(|prop| match &prop.value {
            Pattern::Rest(inner) => Some(inner),
            _ => None,
        });
        if let Some(inner) = rest {
            self.compile_object_rest(&taken);
            self.compile_pattern_binding(inner);
        }
        self.emit(Op::Pop);
    }

    pub(super) fn compile_pattern_binding(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Ident(name) => {
                let name_clone = name.clone();
                self.bind_ident(&name_clone);
            }
            Pattern::Assign(inner, default) => {
                // If value is undefined, use default
                let idx = self.emit(Op::Dup);
                let _ = idx;
                self.emit(Op::LoadUndefined);
                self.emit(Op::StrictEq);
                let skip = self.emit(Op::JumpIfFalse(0));
                self.emit(Op::Pop); // pop undefined
                                    // ES2023 §14.1.20: infer function name from binding identifier
                if let Pattern::Ident(ref name) = **inner {
                    self.compile_expr_with_name(default, name);
                } else {
                    self.compile_expr(default);
                }
                self.patch_jump(skip);
                self.compile_pattern_binding(inner);
            }
            Pattern::Array(elems) => {
                self.compile_array_destructure(elems);
            }
            Pattern::Object(props) => {
                self.compile_object_destructure(props);
            }
            Pattern::Rest(inner) => {
                // A bare rest pattern (e.g. as a function parameter) — just bind the value.
                self.compile_pattern_binding(inner);
            }
        }
    }

    pub(super) fn compile_pattern_binding_existing(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Ident(name) => {
                if let Some(slot) = self.scope().resolve_local(name) {
                    self.emit(Op::InitLocal(slot));
                    self.emit(Op::Pop);
                } else {
                    self.bind_ident(name);
                }
            }
            Pattern::Assign(inner, default) => {
                self.emit(Op::Dup);
                self.emit(Op::LoadUndefined);
                self.emit(Op::StrictEq);
                let skip = self.emit(Op::JumpIfFalse(0));
                self.emit(Op::Pop);
                if let Pattern::Ident(ref name) = **inner {
                    self.compile_expr_with_name(default, name);
                } else {
                    self.compile_expr(default);
                }
                self.patch_jump(skip);
                self.compile_pattern_binding_existing(inner);
            }
            Pattern::Array(elems) => self.compile_array_destructure_into_existing(elems),
            Pattern::Object(props) => self.compile_object_destructure_into_existing(props),
            Pattern::Rest(inner) => self.compile_pattern_binding_existing(inner),
        }
    }

    pub(super) fn compile_array_destructure_into_existing(&mut self, elements: &[Option<Pattern>]) {
        self.emit(Op::GetIterator);
        let has_rest = matches!(elements.last(), Some(Some(Pattern::Rest(_))));
        let done_slot = self
            .scope_mut()
            .add_local(String::from("__dstr_iter_done_existing__"));
        self.emit(Op::LoadFalse);
        self.emit(Op::StoreLocal(done_slot));
        self.emit(Op::Pop);
        for elem in elements.iter() {
            match elem {
                None => {
                    self.emit(Op::IterNext);
                    self.emit(Op::Dup);
                    self.emit(Op::Not);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.emit(Op::Pop);
                    self.emit(Op::Pop);
                }
                Some(Pattern::Rest(inner)) => {
                    self.emit(Op::IterCollectRest);
                    self.emit(Op::LoadTrue);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.compile_pattern_binding_existing(inner);
                }
                Some(Pattern::Assign(inner, default)) => {
                    self.emit(Op::IterNext);
                    self.emit(Op::Dup);
                    self.emit(Op::Not);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.emit(Op::Pop);
                    self.emit(Op::Dup);
                    self.emit(Op::LoadUndefined);
                    self.emit(Op::StrictEq);
                    let skip = self.emit(Op::JumpIfFalse(0));
                    self.emit(Op::Pop);
                    if let Pattern::Ident(ref name) = **inner {
                        self.compile_expr_with_name(default, name);
                    } else {
                        self.compile_expr(default);
                    }
                    self.patch_jump(skip);
                    self.compile_pattern_binding_existing(inner);
                }
                Some(pat) => {
                    self.emit(Op::IterNext);
                    self.emit(Op::Dup);
                    self.emit(Op::Not);
                    self.emit(Op::StoreLocal(done_slot));
                    self.emit(Op::Pop);
                    self.emit(Op::Pop);
                    self.compile_pattern_binding_existing(pat);
                }
            }
        }
        if !has_rest {
            self.emit(Op::LoadLocal(done_slot));
            let skip_close = self.emit(Op::JumpIfTrue(0));
            self.emit(Op::IteratorClose);
            self.patch_jump(skip_close);
        }
        self.emit(Op::Pop);
    }

    pub(super) fn compile_object_destructure_into_existing(&mut self, props: &[ObjPatProp]) {
        // RequireObjectCoercible: null and undefined have no properties.
        self.emit(Op::Dup);
        self.emit(Op::RequireObjectCoercible);
        self.emit(Op::Pop);
        let taken = self.pattern_taken_keys(props);
        let read = props.iter().filter(|prop| !matches!(prop.value, Pattern::Rest(_)));
        for (index, prop) in read.enumerate() {
            let slot = taken.get(index).and_then(TakenKey::slot);
            self.emit(Op::Dup);
            self.compile_pattern_property_read(prop, slot);
            self.compile_pattern_binding_existing(&prop.value);
        }
        let rest = props.iter().find_map(|prop| match &prop.value {
            Pattern::Rest(inner) => Some(inner),
            _ => None,
        });
        if let Some(inner) = rest {
            self.compile_object_rest(&taken);
            self.compile_pattern_binding_existing(inner);
        }
        self.emit(Op::Pop);
    }

    pub(super) fn assign_target_inferred_name(target: &Expr) -> Option<String> {
        match target {
            Expr::Ident(name) => Some(name.clone()),
            _ => None,
        }
    }

    /// Collect all binding names from a parameter pattern.
    pub(super) fn collect_param_names(pat: &Pattern) -> Vec<String> {
        let mut names = Vec::new();
        Self::collect_names_inner(pat, &mut names);
        names
    }

    pub(super) fn collect_names_inner(pat: &Pattern, out: &mut Vec<String>) {
        match pat {
            Pattern::Ident(n) => out.push(n.clone()),
            Pattern::Array(elems) => {
                for e in elems.iter().flatten() {
                    Self::collect_names_inner(e, out);
                }
            }
            Pattern::Object(props) => {
                for prop in props {
                    Self::collect_names_inner(&prop.value, out);
                }
            }
            Pattern::Assign(inner, _) => Self::collect_names_inner(inner, out),
            Pattern::Rest(inner) => Self::collect_names_inner(inner, out),
        }
    }
}
