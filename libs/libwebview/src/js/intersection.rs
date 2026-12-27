// SPDX-License-Identifier: MIT
//! Sample IntersectionObserver against the last committed layout on the
//! document thread. Layout and scrolling only invalidate the snapshot.

use super::{
    element::extract_node_id_pub, get_bridge, make_array, window::make_dom_rect, JsRuntime,
};
use alloc::vec::Vec;
use libjs::{JsValue, Vm};

#[derive(Default)]
pub(super) struct Observers {
    groups: Vec<Group>,
    scroll: i32,
    pub(super) dirty: bool,
    /// Resize observers look at the same layouts.
    pub(super) sizes: Vec<super::resize::Group>,
}

struct Group {
    observer: JsValue,
    targets: Vec<Target>,
    thresholds: Vec<f64>,
    margin: [(f64, bool); 4],
}

struct Target {
    element: JsValue,
    previous: Option<(bool, usize)>,
}

impl Observers {
    pub(super) fn invalidate(&mut self) {
        self.dirty = !self.groups.is_empty() || !self.sizes.is_empty();
    }
}

impl JsRuntime {
    pub(crate) fn intersection_scroll(&mut self, scroll: i32) {
        let mut observers = self.intersections.borrow_mut();
        if observers.scroll != scroll {
            observers.scroll = scroll;
            observers.invalidate();
        }
    }
}

pub(super) fn class() -> JsValue {
    super::interface::interface("IntersectionObserver", constructor, &[
        ("observe", observe), ("unobserve", unobserve), ("disconnect", disconnect),
        ("takeRecords", |_, _| make_array(Vec::new())),
    ])
}

fn constructor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let observer = JsValue::new_object();
    vm.track_realm_object(&observer);
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let root = options.get_property("root");
    let margin = options.get_property("rootMargin");
    observer.set_hidden_property("\0callback".into(), callback);
    observer.set_property(
        "root".into(),
        if root.is_nullish() {
            JsValue::Null
        } else {
            root
        },
    );
    observer.set_property(
        "rootMargin".into(),
        if margin.is_undefined() {
            JsValue::String("0px".into())
        } else {
            margin
        },
    );
    let mut thresholds = match options.get_property("threshold") {
        JsValue::Array(a) => a.borrow().to_dense_vec(),
        JsValue::Number(n) => alloc::vec![JsValue::Number(n)],
        _ => Vec::new(),
    };
    if thresholds.is_empty() {
        thresholds.push(JsValue::Number(0.));
    }
    thresholds.sort_by(|x, y| x.to_number().total_cmp(&y.to_number()));
    observer.set_property("thresholds".into(), make_array(thresholds));
    observer
}

fn margins(text: &str) -> [(f64, bool); 4] {
    let mut values = [(0., false); 4];
    let mut n = 0;
    for part in text.split_ascii_whitespace().take(4) {
        let (raw, percent) = match part.strip_suffix('%') {
            Some(value) => (value, true),
            None => (part.strip_suffix("px").unwrap_or(part), false),
        };
        values[n] = (raw.parse().unwrap_or(0.), percent);
        n += 1;
    }
    let [t, r, b, _] = values;
    match n {
        1 => [t; 4],
        2 => [t, r, t, r],
        3 => [t, r, b, r],
        _ => values,
    }
}

fn observe(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(element) = args.first() else {
        return JsValue::Undefined;
    };
    let observer = vm.current_this.clone();
    if let Some(bridge) = get_bridge(vm) {
        let mut state = bridge.intersections.borrow_mut();
        let group = match state
            .groups
            .iter()
            .position(|g| g.observer.strict_eq(&observer))
        {
            Some(i) => &mut state.groups[i],
            None => {
                let thresholds = match observer.get_property("thresholds") {
                    JsValue::Array(a) => a
                        .borrow()
                        .to_dense_vec()
                        .iter()
                        .map(JsValue::to_number)
                        .collect(),
                    _ => Vec::new(),
                };
                let margin = margins(&observer.get_property("rootMargin").to_js_string());
                state.groups.push(Group {
                    observer,
                    targets: Vec::new(),
                    thresholds,
                    margin,
                });
                state.groups.last_mut().unwrap()
            }
        };
        if !group.targets.iter().any(|t| t.element.strict_eq(element)) {
            group.targets.push(Target {
                element: element.clone(),
                previous: None,
            });
            state.dirty = true;
        }
    }
    JsValue::Undefined
}

fn unobserve(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let observer = vm.current_this.clone();
    if let (Some(bridge), Some(element)) = (get_bridge(vm), args.first()) {
        let mut state = bridge.intersections.borrow_mut();
        for group in &mut state.groups {
            if group.observer.strict_eq(&observer) {
                group.targets.retain(|t| !t.element.strict_eq(element));
            }
        }
        state.groups.retain(|g| !g.targets.is_empty());
    }
    JsValue::Undefined
}

fn disconnect(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let observer = vm.current_this.clone();
    if let Some(bridge) = get_bridge(vm) {
        bridge
            .intersections
            .borrow_mut()
            .groups
            .retain(|g| !g.observer.strict_eq(&observer));
    }
    JsValue::Undefined
}

pub(super) fn sample(vm: &mut Vm, viewport: [u32; 2], time: u64) -> JsValue {
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let mut state = bridge.intersections.borrow_mut();
    state.dirty = false;
    let resized = super::resize::collect(&mut state.sizes, bridge);
    let scroll = state.scroll;
    let rect = |element: &JsValue| {
        let id = bridge.resolve_node_id(extract_node_id_pub(element))?;
        let [x, y, w, h] = bridge.geometry.get(id).copied().flatten()?;
        let offset = if bridge.geometry.fixed.get(id).copied().unwrap_or(false) {
            0
        } else {
            scroll
        };
        Some((x as f64, y as f64 - offset as f64, w as f64, h as f64))
    };
    let mut callbacks = resized;
    for group in &mut state.groups {
        let root = group.observer.get_property("root");
        let bounds = if root.is_nullish() {
            Some((0., 0., viewport[0] as f64, viewport[1] as f64))
        } else {
            rect(&root)
        };
        let (rx, ry, rw, rh) = bounds.unwrap_or_default();
        let [top, right, bottom, left] = group
            .margin
            .map(|(v, percent)| if percent { v * rw / 100. } else { v });
        let mut entries = Vec::new();
        for target in &mut group.targets {
            // The next layout tells about elements that no layout has seen.
            let id = bridge.resolve_node_id(extract_node_id_pub(&target.element));
            if target.previous.is_none() && id.is_none_or(|id| id >= bridge.geometry.len()) {
                continue;
            }
            let frame = rect(&target.element);
            let (x, y, w, h) = frame.unwrap_or_default();
            let x0 = x.max(rx - left);
            let y0 = y.max(ry - top);
            let x1 = (x + w).min(rx + rw + right);
            let y1 = (y + h).min(ry + rh + bottom);
            let intersects = frame.is_some() && bounds.is_some() && x0 <= x1 && y0 <= y1;
            let ratio = if !intersects {
                0.
            } else if w * h == 0. {
                1.
            } else {
                ((x1 - x0) * (y1 - y0) / (w * h)).clamp(0., 1.)
            };
            let key = (
                intersects,
                group.thresholds.partition_point(|&v| v <= ratio),
            );
            if target.previous.replace(key) == Some(key) {
                continue;
            }
            let entry = JsValue::new_object();
            entry.set_property("target".into(), target.element.clone());
            entry.set_property("time".into(), JsValue::Number(time as f64));
            entry.set_property("isIntersecting".into(), JsValue::Bool(intersects));
            entry.set_property("intersectionRatio".into(), JsValue::Number(ratio));
            entry.set_property("boundingClientRect".into(), make_dom_rect(x, y, w, h));
            entry.set_property(
                "rootBounds".into(),
                make_dom_rect(rx - left, ry - top, rw + left + right, rh + top + bottom),
            );
            entry.set_property(
                "intersectionRect".into(),
                if intersects {
                    make_dom_rect(x0, y0, x1 - x0, y1 - y0)
                } else {
                    make_dom_rect(0., 0., 0., 0.)
                },
            );
            entries.push(entry);
        }
        if !entries.is_empty() {
            callbacks.push((group.observer.clone(), make_array(entries)));
        }
    }
    // Callbacks can synchronously unregister targets and create new observers.
    drop(state);
    for (observer, entries) in callbacks {
        let callback = observer.get_property("\0callback");
        vm.call_value(&callback, &[entries, observer.clone()], observer);
        vm.last_exception.take();
    }
    JsValue::Undefined
}

#[test]
fn intersections_follow_committed_geometry_and_viewport_changes() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js(
        r#"<body style="margin:0">
        <div style="height:300px"></div>
        <div id="box" style="width:100px;height:100px"></div>
        <div id="hide" style="display:none"></div>
        <div id="pin" style="position:fixed;left:0;top:10px;height:20px;width:10px"></div>"#,
    );
    let mut state = page.take_js_execution_state().unwrap();
    let dom = &state.dom;
    let rt = &mut state.runtime;
    rt.set_viewport(300, 200);
    rt.execute_script_sources(
        dom,
        "https://example.test/",
        &[r#"
        var trace = '', box = document.getElementById('box');
        var io = new IntersectionObserver(function(entries, o) {
            for (let e of entries) trace += e.target.id + ':' + e.intersectionRatio + ',';
        }, {threshold:[0,0.5,1]});
        io.observe(box);
        io.observe(box);
        io.observe(document.getElementById('hide'));
        io.observe(document.getElementById('pin'));
        var extra = new IntersectionObserver(function(entries) {
            trace += 'extra:' + entries[0].isIntersecting + ',';
        }, {rootMargin:'0px 0px 110px'});
        extra.observe(box);
    "#
        .into()],
    );
    assert_eq!(rt.eval_with_dom("trace", dom).to_js_string(), "");
    rt.tick(dom, 16);
    assert_eq!(
        rt.eval_with_dom("trace", dom).to_js_string(),
        "box:0,hide:0,pin:1,extra:true,"
    );
    rt.eval_with_dom("trace = ''; extra.disconnect()", dom);
    for y in [150, 151, 200, 300, 450] {
        rt.intersection_scroll(y);
        rt.tick(dom, 16);
    }
    assert_eq!(
        rt.eval_with_dom("trace", dom).to_js_string(),
        "box:0.5,box:1,box:0,"
    );
    rt.eval_with_dom("io.unobserve(box); trace = ''", dom);
    rt.intersection_scroll(170);
    rt.tick(dom, 16);
    assert_eq!(rt.eval_with_dom("trace", dom).to_js_string(), "");
}
