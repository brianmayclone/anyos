// SPDX-License-Identifier: MIT
//! Disposal for isolated browser documents. Other embedders may retain
//! values returned by eval_with_dom and must explicitly opt in.

use super::{JsRuntime, JsValue};

impl Drop for JsRuntime {
    fn drop(&mut self) {
        self.release_document_realm();
    }
}

impl JsRuntime {
    /// Mark this document as the sole owner of its JS objects. The embedder
    /// must not share live values with other realms or retain them past reset.
    pub fn own_document_realm(&mut self) {
        self.engine.vm().track_realm_allocations();
        self.owns_realm = true;
    }

    /// Unlink rooted and detached cycles, including DOM sibling links and
    /// closures capturing their own environment. Iteration avoids recursing
    /// on a long sibling chain. Empty worker handoff runtimes stay lazy.
    pub(super) fn release_document_realm(&mut self) {
        use core::mem::{replace, take};
        if !take(&mut self.owns_realm) {
            return;
        }
        let vm = self.engine.vm();
        let mut pending = alloc::vec![JsValue::Object(vm.globals.clone())];
        vm.take_realm_allocations(&mut pending);
        pending.extend(take(&mut vm.module_registry).into_values());
        pending.extend(take(&mut self.element_wrappers).into_values());
        pending.extend(
            take(&mut self.event_listeners)
                .into_iter()
                .map(|l| l.callback),
        );
        for timer in take(&mut self.timers) {
            pending.push(timer.callback);
            pending.push(timer.this_arg);
            pending.extend(timer.args);
        }
        while let Some(value) = pending.pop() {
            let properties = match value {
                JsValue::Object(obj) => {
                    let Ok(mut obj) = obj.try_borrow_mut() else {
                        continue;
                    };
                    if let Some(proto) = obj.prototype.take() {
                        pending.push(JsValue::Object(proto));
                    }
                    if let Some(storage) = obj.collection.take().as_ref().and_then(|c| c.storage()) {
                        if let Ok(mut storage) = storage.try_borrow_mut() {
                            pending.extend(storage.take_values().into_iter().filter(|v| !is_scalar(v)));
                        }
                    }
                    take(&mut obj.properties)
                }
                JsValue::Array(a) => {
                    let Ok(mut a) = a.try_borrow_mut() else {
                        continue;
                    };
                    pending.extend(
                        take(&mut a.elements)
                            .into_values()
                            .filter(|v| !is_scalar(v)),
                    );
                    take(&mut a.properties)
                }
                JsValue::Function(f) => {
                    let Ok(mut f) = f.try_borrow_mut() else {
                        continue;
                    };
                    pending.extend(f.object_proto.take());
                    pending.extend(f.this_binding.take());
                    if let Some(proto) = f.prototype.take() {
                        pending.push(JsValue::Object(proto));
                    }
                    if let Some(extras) = f.take_extras() {
                        pending.extend(extras.bound_target.map(JsValue::Function));
                        pending.extend(extras.super_class);
                        pending.extend(extras.bound_args);
                        pending.extend(extras.with_scopes.into_iter().map(JsValue::Object));
                    }
                    pending.extend(
                        take(&mut *f.own_props)
                            .into_values()
                            .filter(|v| !is_scalar(v)),
                    );
                    for cell in take(&mut f.upvalues).iter() {
                        if let Ok(mut value) = cell.try_borrow_mut() {
                            pending.push(replace(&mut *value, JsValue::Undefined));
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            for property in properties.into_values() {
                if !is_scalar(&property.value) {
                    pending.push(property.value);
                }
                if let Some(accessors) = property.accessors {
                    pending.extend(accessors.getter);
                    pending.extend(accessors.setter);
                }
            }
        }
    }
}

pub(super) fn is_scalar(value: &JsValue) -> bool {
    matches!(
        value,
        JsValue::Undefined
            | JsValue::Null
            | JsValue::Bool(_)
            | JsValue::Number(_)
            | JsValue::String(_)
            | JsValue::BigInt(_)
    )
}

#[cfg(test)]
mod tests {
    use alloc::rc::Rc;

    #[test]
    fn a_dropped_view_releases_its_scripts() {
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html("<p>x<script>var a = document.querySelector('p'); a.me = a; var f = () => f</script>");
        let globals = Rc::downgrade(&page.js_runtime().engine.vm().globals);
        assert!(globals.upgrade().is_some());
        drop(page);
        assert!(globals.upgrade().is_none());
    }
}
