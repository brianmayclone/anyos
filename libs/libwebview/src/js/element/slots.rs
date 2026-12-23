//! Slot change signals (DOM, 4.2.2.5). Changes are noted where they happen
//! and compared once per turn, in the microtask that reports them.
use super::{extract_node_id, live_parent, read_tag_name};
use crate::js::{native_fn, JsValue, String, Vec, Vm};

/// The shadow tree of a host, open or closed.
pub(super) const ROOT: &str = "\0shadowRoot";
const PENDING: &str = "__slotsPending";
const LISTENING: &str = "__slotsHeard";
const SHADOWS: &str = "__anyShadow";

fn document_flag(vm: &mut Vm, name: &str) -> bool {
    vm.get_global("document").get_property(name).to_boolean()
}

fn raise(vm: &mut Vm, name: &str) {
    vm.get_global("document").set_hidden_property(name.into(), JsValue::Bool(true));
}

pub(super) fn shadow_attached(vm: &mut Vm) {
    raise(vm, SHADOWS);
}

/// Documents without shadow trees have no slots to look after.
pub(super) fn in_use(vm: &mut Vm) -> bool {
    document_flag(vm, SHADOWS)
}

/// Comparing assignments is wasted while nobody listens.
pub(super) fn listening(vm: &mut Vm) {
    raise(vm, LISTENING);
}

/// A slot, or the children of the host of a shadow root, have changed.
pub(super) fn touched(vm: &mut Vm, node: &JsValue) {
    let document = vm.get_global("document");
    if let JsValue::Array(list) = document.get_property(PENDING) {
        list.borrow_mut().push(node.clone());
        return;
    }
    document.set_hidden_property(PENDING.into(), JsValue::new_array(alloc::vec![node.clone()]));
    vm.enqueue_microtask(native_fn("signalSlots", signal), Vec::new());
}

pub(super) fn children_changed(vm: &mut Vm, parent: &JsValue) {
    let root = parent.get_property(ROOT);
    if root.is_object() {
        touched(vm, &root);
    }
}

pub(super) fn attribute_changed(vm: &mut Vm, name: &str) {
    if !matches!(name, "slot" | "name") || !in_use(vm) {
        return;
    }
    let node = vm.current_this.clone();
    if name == "slot" {
        let parent = live_parent(vm, &node);
        children_changed(vm, &parent);
    } else if read_tag_name(vm, extract_node_id(&node)).eq_ignore_ascii_case("slot") {
        touched(vm, &node);
    }
}

fn signal(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let document = vm.get_global("document");
    let pending = document.get_property(PENDING);
    document.set_hidden_property(PENDING.into(), JsValue::Undefined);
    if document_flag(vm, LISTENING) {
        let window = vm.get_global("window");
        let report = vm.get_property_invoking_getter(&window, "__slotChange");
        vm.call_value(&report, &[pending], window);
    }
    JsValue::Undefined
}

