// SPDX-License-Identifier: MIT
//! ResizeObserver, https://www.w3.org/TR/resize-observer/
//! Sizes are compared after each layout, together with the intersections.

use super::{element::extract_node_id_pub, get_bridge, make_array, window::make_dom_rect, DomBridge};
use alloc::vec::Vec;
use libjs::{vm::native_fn, JsValue, Vm};

pub(super) struct Group {
    observer: JsValue,
    targets: Vec<Target>,
}

struct Target {
    element: JsValue,
    border_box: bool,
    reported: (i32, i32),
}

pub(super) fn constructor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if !callback.is_function() {
        let error = vm.make_type_error("ResizeObserver needs a callback function");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let observer = JsValue::new_object();
    vm.track_realm_object(&observer);
    observer.set_hidden_property("\0callback".into(), callback);
    observer.set_property("observe".into(), native_fn("observe", observe));
    observer.set_property("unobserve".into(), native_fn("unobserve", unobserve));
    observer.set_property("disconnect".into(), native_fn("disconnect", disconnect));
    observer
}

fn observe(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(element) = args.first().filter(|element| element.is_object()) else {
        let error = vm.make_type_error("ResizeObserver.observe needs an element");
        vm.throw_native(error);
        return JsValue::Undefined;
    };
    let border_box = args.get(1).is_some_and(|options| options.get_property("box").to_js_string() == "border-box");
    let observer = vm.current_this.clone();
    if let Some(bridge) = get_bridge(vm) {
        let mut state = bridge.intersections.borrow_mut();
        let at = state.sizes.iter().position(|group| group.observer.strict_eq(&observer)).unwrap_or_else(|| {
            state.sizes.push(Group { observer, targets: Vec::new() });
            state.sizes.len() - 1
        });
        let targets = &mut state.sizes[at].targets;
        // Observing again starts over with the new options.
        targets.retain(|target| !target.element.strict_eq(element));
        targets.push(Target { element: element.clone(), border_box, reported: (0, 0) });
        state.dirty = true;
    }
    JsValue::Undefined
}

fn unobserve(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let observer = vm.current_this.clone();
    if let (Some(bridge), Some(element)) = (get_bridge(vm), args.first()) {
        let mut state = bridge.intersections.borrow_mut();
        for group in state.sizes.iter_mut().filter(|group| group.observer.strict_eq(&observer)) {
            group.targets.retain(|target| !target.element.strict_eq(element));
        }
        state.sizes.retain(|group| !group.targets.is_empty());
    }
    JsValue::Undefined
}

fn disconnect(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let observer = vm.current_this.clone();
    if let Some(bridge) = get_bridge(vm) {
        bridge.intersections.borrow_mut().sizes.retain(|group| !group.observer.strict_eq(&observer));
    }
    JsValue::Undefined
}

/// Observers with the entries of all targets whose size is new to them.
pub(super) fn collect(groups: &mut [Group], bridge: &DomBridge) -> Vec<(JsValue, JsValue)> {
    let mut calls = Vec::new();
    for group in groups {
        let mut entries = Vec::new();
        for target in &mut group.targets {
            let measured = bridge.resolve_node_id(extract_node_id_pub(&target.element)).and_then(|id| {
                let [_, _, width, height] = bridge.geometry.get(id).copied().flatten()?;
                let [x, y, across, down] = bridge.geometry.controls.get(id)?.insets();
                Some(([x, y, (width - across).max(0), (height - down).max(0)], (width, height)))
            });
            // An element without a box measures 0 by 0.
            let ([x, y, width, height], outer) = measured.unwrap_or_default();
            let size = if target.border_box { outer } else { (width, height) };
            if core::mem::replace(&mut target.reported, size) == size {
                continue;
            }
            let sizes = |(width, height): (i32, i32)| {
                let size = JsValue::new_object();
                size.set_property("inlineSize".into(), JsValue::Number(width as f64));
                size.set_property("blockSize".into(), JsValue::Number(height as f64));
                make_array(alloc::vec![size])
            };
            let entry = JsValue::new_object();
            entry.set_property("target".into(), target.element.clone());
            entry.set_property("contentRect".into(), make_dom_rect(x as f64, y as f64, width as f64, height as f64));
            entry.set_property("borderBoxSize".into(), sizes(outer));
            entry.set_property("contentBoxSize".into(), sizes((width, height)));
            entry.set_property("devicePixelContentBoxSize".into(), sizes((width, height)));
            entries.push(entry);
        }
        if !entries.is_empty() {
            calls.push((group.observer.clone(), make_array(entries)));
        }
    }
    calls
}

#[test]
fn size_changes_reach_the_observer_until_it_stops() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html("<style>body{margin:0}main{display:flex;flex-direction:column;height:200px}\
        #a{flex-grow:1;padding:2px 3px;border:1px solid}</style>\
        <main><div id=h style='height:20px'></div><div id=a></div></main><div id=n style='display:none'></div>");
    page.execute_js(&["var seen = [], h = document.getElementById('h'), a = document.getElementById('a');\
        var o = new ResizeObserver(list => { for (const e of list) seen.push(e.target.id + ' ' + e.contentRect.left + ' '\
            + e.contentRect.width + 'x' + e.contentRect.height + ' ' + e.borderBoxSize[0].blockSize) });\
        o.observe(a); o.observe(document.getElementById('n'));".into()]);
    let mut step = |script: &str| {
        page.execute_js(&[script.into()]);
        page.relayout();
        for _ in 0..3 {
            page.run_timers(20);
        }
        let seen = page.js_runtime.eval_with_dom("seen.splice(0).join()", page.dom_val.as_ref().unwrap());
        seen.to_js_string()
    };
    assert_eq!(step(""), "a 3 292x174 180");
    assert_eq!(step("h.style.height = '100px'"), "a 3 292x94 100");
    assert_eq!(step("h.style.color = 'red'"), "");
    assert_eq!(step("o.unobserve(a); h.style.height = '50px'"), "");
}
