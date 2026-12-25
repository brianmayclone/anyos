//! Idle periods use the remaining budget of a single timer turn. Timed-out
//! callbacks run as ordinary tasks, even when no idle time is available.

use super::{illegal_constructor, make_native_constructor};
use crate::js::performance::monotonic_ms;
use crate::js::{get_bridge, push_pending_timer, PendingTimer, TimerKind};
use alloc::vec::Vec;
use libjs::value::{JsObject, Property};
use libjs::vm::native_fn;
use libjs::{JsValue, Vm};

const TURN_MS: f64 = 8.0;

pub(super) fn constructor(vm: &Vm) -> JsValue {
    let ctor = make_native_constructor(vm, "IdleDeadline", illegal_constructor, None);
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        proto.borrow_mut().set(
            "timeRemaining".into(),
            native_fn("timeRemaining", remaining),
        );
    }
    ctor
}

pub(super) fn request(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(callback) = args.first().filter(|v| v.is_function()) else {
        vm.throw_native(vm.make_type_error("requestIdleCallback requires a function"));
        return JsValue::Undefined;
    };
    let timeout = args
        .get(1)
        .filter(|v| !v.is_nullish())
        .map(|v| vm.get_property_invoking_getter(v, "timeout").to_number() as u32)
        .unwrap_or(0);
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Number(0.);
    };
    let id = bridge.next_timer_id;
    bridge.next_timer_id += 1;
    push_pending_timer(
        &mut bridge.timers,
        PendingTimer {
            id,
            callback: callback.clone(),
            this_arg: JsValue::Undefined,
            args: Vec::new(),
            delay_ms: 0,
            repeat: false,
            elapsed_ms: 0,
            kind: TimerKind::Idle(timeout),
        },
    );
    JsValue::Number(id as f64)
}

fn remaining(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let end = vm.current_this.get_property("__idleEnd").to_number();
    let left = end - monotonic_ms();
    // A wrapped guest uptime or an expired retained deadline grants no time.
    JsValue::Number(if left > 0. && left <= TURN_MS {
        left
    } else {
        0.
    })
}

pub(in crate::js) fn deadline(vm: &mut Vm, end: f64, expired: bool) -> JsValue {
    let ctor = vm.get_global("IdleDeadline");
    let mut obj = JsObject::with_tag("IdleDeadline");
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        obj.prototype = Some(proto);
    }
    obj.properties.insert(
        "didTimeout".into(),
        Property::readonly(JsValue::Bool(expired)),
    );
    obj.properties.insert(
        "__idleEnd".into(),
        Property::hidden(JsValue::Number(if expired { 0. } else { end })),
    );
    JsValue::Object(alloc::rc::Rc::new(core::cell::RefCell::new(obj)))
}

pub(in crate::js) fn turn_end() -> f64 {
    monotonic_ms() + TURN_MS
}

pub(in crate::js) fn exhausted(end: f64) -> bool {
    monotonic_ms() >= end
}

#[test]
fn idle_deadlines_are_ordered_budgeted_and_cancelable() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<main>Idle</main>");
    page.execute_js(&[r#"
        const trace = [];
        const id = requestIdleCallback(() => trace.push('canceled'));
        window.cancelIdleCallback(id);
        window.requestIdleCallback(e => trace.push('T:'+e.didTimeout+':'+e.timeRemaining()), {timeout:1});
        requestIdleCallback(e => trace.push('N:'+e.didTimeout+':'+
            (e.timeRemaining()>0 && e.timeRemaining()<=50)+':'+(e instanceof IdleDeadline)));
        setTimeout(() => trace.push('S'),0);
    "#.into()]);
    page.tick(16);
    page.tick(16);
    page.execute_js(&["console.log(trace.join(','))".into()]);
    assert!(
        page.js_console()
            .join(" ")
            .contains("S,T:true:0,N:false:true:true"),
        "{:?}",
        page.js_console()
    );
}
