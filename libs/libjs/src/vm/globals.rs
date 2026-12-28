//! Global names, the window behind them and names inside `with`.
use super::*;

impl Vm {
    pub fn set_global(&mut self, name: &str, value: JsValue) {
        self.window_may_change(name);
        let mut globals = self.globals.borrow_mut();
        // Interface objects are not enumerable (WebIDL §3.7.3).
        let interface = matches!(value, JsValue::Function(_))
            && name.starts_with(|c: char| c.is_ascii_uppercase())
            && !globals.properties.contains_key(name);
        if interface {
            globals.set_hidden(String::from(name), value);
        } else {
            globals.set(String::from(name), value);
        }
    }

    #[inline]
    pub(super) fn window_may_change(&mut self, name: &str) {
        if name == "window" {
            self.window = JsValue::Undefined;
        }
    }

    /// The browser's global object, which holds its interfaces.
    pub(super) fn browser_global(&self) -> JsValue {
        let globals = self.globals.borrow();
        let window = globals.properties.get("window").or_else(|| globals.properties.get(HIDDEN_WINDOW));
        window.map_or(JsValue::Undefined, |property| property.value.clone())
    }

    /// Workers have the global object of a browser, but no name `window`.
    /// Natives still find it with [`Vm::get_global`].
    pub fn hide_window(&mut self) {
        self.window = JsValue::Undefined;
        let window = self.browser_global();
        if let JsValue::Object(object) = &window {
            object.borrow_mut().properties.remove("window");
            object.borrow_mut().invalidate_shape();
        }
        let mut globals = self.globals.borrow_mut();
        globals.properties.remove("window");
        globals.set_hidden(String::from(HIDDEN_WINDOW), window);
        globals.invalidate_shape();
    }

    pub fn get_global(&mut self, name: &str) -> JsValue {
        if self.globals.borrow().has(name) {
            return self.globals.borrow().get(name);
        }
        if name == "window" {
            return self.browser_global();
        }
        self.browser_window_global_get(name)
            .unwrap_or(JsValue::Undefined)
    }

    /// Fast path for repeated global reads at one bytecode site.
    ///
    /// Modern JS bundles hit global names constantly.  Without this, every
    /// `LoadGlobal` pays at least one `BTreeMap` lookup and often a full
    /// prototype walk.  The existing per-op IC table is safe to reuse here:
    /// global writes that add/delete names bump the global object's shape, and
    /// value-only writes are observed because the cache re-reads the holder.
    pub(super) fn try_load_global_ic(&mut self, frame_idx: usize, ip: usize, name: &str) -> Option<JsValue> {
        if Self::is_private_name(name) {
            return None;
        }
        if let Some(value) = self.frames[frame_idx].chunk.inline_caches.borrow().get(ip)
            .and_then(|cache| ic_get_prop_named(cache, &self.globals, name))
        {
            return Some(value);
        }

        let (val, holder_opt) = lookup_property_with_holder(&self.globals, name);
        if let Some(holder) = holder_opt {
            self.update_global_ic(frame_idx, ip, &holder);
            return Some(val);
        }

        // Browser globals often live on `window` rather than directly on the
        // VM global object.  Cache those too, guarded by the global object's
        // shape so a later direct global declaration shadows correctly.
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = window {
            let (val, holder_opt) = lookup_property_with_holder(&window_obj, name);
            if let Some(holder) = holder_opt {
                self.update_global_ic(frame_idx, ip, &holder);
                return Some(val);
            }
        }

        None
    }

    pub(super) fn update_global_ic(&self, frame_idx: usize, ip: usize, holder: &Rc<RefCell<JsObject>>) {
        let recv_shape = self.globals.borrow().shape();
        let holder_shape = holder.borrow().shape();
        let ic_table = self.frames[frame_idx].chunk.inline_caches.clone();
        let mut slots = ic_table.borrow_mut();
        if slots.is_empty() {
            slots.resize(self.frames[frame_idx].chunk.code.len(), crate::bytecode::PropCache::empty());
        }
        if let Some(slot) = slots.get_mut(ip) {
            slot.recv_shape = recv_shape;
            slot.holder_shape = holder_shape;
            slot.holder = Some(Rc::downgrade(holder));
        }
    }

    pub(super) fn browser_window_global_has(&self, name: &str) -> bool {
        if matches!(name, "window" | "self" | "globalThis") || Self::is_vm_intrinsic_global(name) {
            return false;
        }
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = window {
            return window_obj.borrow().has(name);
        }
        false
    }

    /// The window and the engine both hold the global variables. Remove what
    /// was deleted from the window here as well.
    pub(crate) fn forget_global(&mut self, object: &JsValue, name: &str, deleted: bool) {
        let (true, JsValue::Object(object)) = (deleted, object) else { return };
        if Self::is_vm_intrinsic_global(name) || matches!(name, "window" | "self" | "globalThis" | "document") {
            return;
        }
        if matches!(self.browser_global(), JsValue::Object(window) if Rc::ptr_eq(&window, object)) {
            self.globals.borrow_mut().delete(name);
        }
    }

    pub(super) fn browser_window_global_get(&mut self, name: &str) -> Option<JsValue> {
        if matches!(name, "window" | "self" | "globalThis") || Self::is_vm_intrinsic_global(name) {
            return None;
        }
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = &window {
            if window_obj.borrow().has(name) {
                return Some(self.get_property_invoking_getter(&window, name));
            }
        }
        None
    }

    pub(super) fn find_named_global(&mut self, name: &str) -> Option<JsValue> {
        self.named_global.and_then(|find| find(self, name))
    }

    /// Plain data on the browser's global object, without a `with` scope.
    /// Everything else takes the complete lookup.
    #[inline]
    pub(super) fn window_global(&self, frame_idx: usize, name_idx: u32) -> Option<JsValue> {
        let frame = &self.frames[frame_idx];
        if !frame.with_scopes.is_empty() {
            return None;
        }
        let Constant::String(name) = &frame.chunk.constants[name_idx as usize] else {
            return None;
        };
        Self::window_data(&self.globals, name)
    }

    #[inline]
    pub(crate) fn window_data(globals: &Rc<RefCell<JsObject>>, name: &JsStr) -> Option<JsValue> {
        let globals = globals.borrow();
        let window = globals.properties.get("window").or_else(|| globals.properties.get(HIDDEN_WINDOW))?;
        let JsValue::Object(window) = &window.value else {
            return None;
        };
        let window = window.borrow();
        let property = window.properties.get_key(name)?;
        if property.is_accessor()
            || matches!(name.as_str(), "window" | "self" | "globalThis")
            || Self::is_vm_intrinsic_global(name)
        {
            return None;
        }
        Some(property.value.clone())
    }

    pub(super) fn is_vm_intrinsic_global(name: &str) -> bool {
        name.starts_with("__") && matches!(name, "__import__" | "__dynamic_import__" | "__import_from__"
            | "__import_meta__" | "__import_wait__" | "__reexport__" | "__exports__")
    }

    /// Whether a setter took the value, so that nothing else may keep it.
    pub(super) fn browser_window_global_set(&mut self, name: &str, value: &JsValue) -> bool {
        if matches!(name, "window" | "self" | "globalThis") {
            return false;
        }
        let window = self.browser_global();
        if let JsValue::Object(window_obj) = &window {
            let setter = window_obj.borrow().properties.get(name).and_then(|p| p.setter().cloned());
            if let Some(setter) = setter {
                let outer = core::mem::replace(&mut self.current_property_name, String::from(name).into());
                self.call_value(&setter, &[value.clone()], window.clone());
                self.current_property_name = outer;
                return true;
            }
            window_obj
                .borrow_mut()
                .set(String::from(name), value.clone());
        }
        false
    }

    /// `this` of a frame, see `CallFrame::global_this`.
    pub(super) fn frame_this(&mut self, frame_idx: usize) -> JsValue {
        if self.frames[frame_idx].global_this {
            let global = self.global_this_value();
            let frame = &mut self.frames[frame_idx];
            frame.this_val = global;
            frame.global_this = false;
        }
        self.frames[frame_idx].this_val.clone()
    }

    pub(super) fn global_this_value(&self) -> JsValue {
        let configured = self.globals.borrow().get("globalThis");
        if !configured.is_undefined() {
            configured
        } else {
            JsValue::Object(self.globals.clone())
        }
    }

    // A with-environment performs HasProperty, including proxy traps, before
    // reading a name. Keep no frame or object borrow across callbacks. A
    // throwing trap must not let resolution fall through to an outer scope.
    pub(super) fn with_binding(
        &mut self, frame_idx: usize, name: &str, captured: bool,
    ) -> Result<Option<JsValue>, ()> {
        let Some(frame) = self.frames.get(frame_idx) else { return Ok(None) };
        let boundary = frame.captured_with_scope_len;
        let range = if captured { 0..boundary } else { boundary..frame.with_scopes.len() };
        for idx in range.rev() {
            let scope = JsValue::Object(self.frames[frame_idx].with_scopes[idx].clone());
            if !self.has_property(&scope, name).ok_or(())? {
                continue;
            }
            let hidden = self.get_property_invoking_getter(
                &scope, native_symbol::WELL_KNOWN_UNSCOPABLES,
            );
            if self.pending_exception.is_some() {
                return Err(());
            }
            if matches!(hidden, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
                let excluded = self.get_property_invoking_getter(&hidden, name).to_boolean();
                if self.pending_exception.is_some() {
                    return Err(());
                }
                if excluded {
                    continue;
                }
            }
            return Ok(Some(scope));
        }
        Ok(None)
    }

    pub(super) fn with_scope_get(&mut self, frame_idx: usize, name: &str, captured: bool) -> Option<JsValue> {
        match self.with_binding(frame_idx, name, captured) {
            Ok(Some(scope)) => Some(match self.get_property_invoking_getter(&scope, name) {
                JsValue::Undefined if self.pending_exception.is_none() =>
                    self.find_named_property(&scope, name).unwrap_or(JsValue::Undefined),
                value => value,
            }),
            Ok(None) => None,
            Err(()) => Some(JsValue::Undefined),
        }
    }

    pub(super) fn with_scope_set(&mut self, frame_idx: usize, name: &str, val: &JsValue, captured: bool) -> bool {
        let scope = match self.with_binding(frame_idx, name, captured) {
            Ok(Some(scope)) => scope,
            Ok(None) => return false,
            Err(()) => return true,
        };
        // A with statement is always non-strict. A false set trap does not
        // throw or create a global binding.
        if matches!(&scope, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG)) {
            native_proxy::proxy_set(self, &scope, name, val);
        } else if let Some(setter) = self.find_setter(&scope, name) {
            let previous = core::mem::replace(&mut self.current_property_name, String::from(name).into());
            self.call_value(&setter, &[val.clone()], scope);
            self.current_property_name = previous;
        } else {
            scope.set_property(String::from(name), val.clone());
        }
        true
    }

    /// The compiler knows the slot of a block binding, whose name is no
    /// longer listed once the block has ended.
    pub(super) fn local_behind_with(&self, frame_idx: usize, name: &str, hint: u16) -> Option<u16> {
        if hint == crate::bytecode::NO_LOCAL { self.resolve_local_name(frame_idx, name) } else { Some(hint) }
    }

    pub(super) fn resolve_local_name(&self, frame_idx: usize, name: &str) -> Option<u16> {
        let frame = self.frames.get(frame_idx)?;
        for (i, local_name) in frame.chunk.local_names.iter().enumerate().rev() {
            if local_name == name {
                return Some(i as u16);
            }
        }
        None
    }

    pub(super) fn resolve_upvalue_name(&self, frame_idx: usize, name: &str) -> Option<u16> {
        let frame = self.frames.get(frame_idx)?;
        for (i, upvalue_name) in frame.chunk.upvalue_names.iter().enumerate() {
            if upvalue_name == name {
                return Some(i as u16);
            }
        }
        None
    }

    pub fn register_native(&mut self, name: &str, func: fn(&mut Vm, &[JsValue]) -> JsValue) {
        let f = JsFunction {
            name: Some(String::from(name).into()),
            kind: FnKind::Native(func),
            object_proto: None,
            this_binding: None,
            upvalues: Captures::default(),
            prototype: None,
            own_props: Default::default(),
            arity: None,
            extras: Default::default(),
        };
        self.set_global(name, JsValue::Function(Rc::new(RefCell::new(f))));
    }
}
