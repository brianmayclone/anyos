//! `performance`: the clock of a page and its timeline (High Resolution Time,
//! Performance Timeline, User Timing, Navigation Timing).
//!
//! The members sit on the prototypes, scripts take them from there. Those
//! that only read data of an object are listed in `own_data.rs`.
use super::window::{illegal_constructor, make_native_constructor};
use super::*;

const ENTRIES: &str = "__surfPerformanceEntries";
const ORIGIN: &str = "__clockOrigin";

type Method = fn(&mut Vm, &[JsValue]) -> JsValue;

const METHODS: &[(&str, Method)] = &[
    ("now", now), ("mark", mark), ("measure", measure), ("getEntries", entries),
    ("getEntriesByName", entries_by_name), ("getEntriesByType", entries_by_type),
    ("clearMarks", |vm, args| clear(vm, args, "mark")), ("clearMeasures", |vm, args| clear(vm, args, "measure")),
    // No resources are recorded, so there is nothing to limit or to clear.
    ("clearResourceTimings", |_, _| JsValue::Undefined), ("setResourceTimingBufferSize", |_, _| JsValue::Undefined),
    ("toJSON", to_json),
];

/// Phases of the old `performance.timing`, all without a measurement.
const TIMING: &str = "navigationStart fetchStart domainLookupStart domainLookupEnd connectStart connectEnd \
    requestStart responseStart responseEnd domLoading domInteractive domContentLoadedEventStart \
    domContentLoadedEventEnd domComplete loadEventStart loadEventEnd";

const NAVIGATION: &str = "redirectCount workerStart fetchStart domainLookupStart domainLookupEnd connectStart \
    connectEnd secureConnectionStart requestStart responseStart responseEnd domInteractive \
    domContentLoadedEventStart domContentLoadedEventEnd domComplete loadEventStart loadEventEnd transferSize \
    encodedBodySize decodedBodySize";

pub(super) fn install(vm: &mut Vm, window: &mut JsObject, event_target: &JsValue, url: String) {
    let prototype = |class: &JsValue| match class {
        JsValue::Function(class) => class.borrow().prototype.clone(),
        _ => None,
    };
    let mut class = |vm: &mut Vm, name: &str, create: Method, parent: Option<&JsValue>, methods: &[(&str, Method)]| {
        let class = make_native_constructor(vm, name, create, parent.and_then(prototype));
        if let Some(proto) = prototype(&class) {
            for &(name, method) in methods {
                proto.borrow_mut().set(name.into(), native_fn(name, method));
            }
        }
        window.set(name.into(), class.clone());
        class
    };
    let json: &[(&str, Method)] = &[("toJSON", to_json)];
    let performance = class(vm, "Performance", illegal_constructor, Some(event_target), METHODS);
    let entry = class(vm, "PerformanceEntry", illegal_constructor, None, json);
    let mark = class(vm, "PerformanceMark", new_mark, Some(&entry), &[]);
    let measure = class(vm, "PerformanceMeasure", illegal_constructor, Some(&entry), &[]);
    let resource = class(vm, "PerformanceResourceTiming", illegal_constructor, Some(&entry), json);
    let navigation = class(vm, "PerformanceNavigationTiming", illegal_constructor, Some(&resource), json);
    let timing = class(vm, "PerformanceTiming", illegal_constructor, None, json);
    let kind = class(vm, "PerformanceNavigation", illegal_constructor, None, json);

    let object = |class: &JsValue| {
        let object = JsValue::new_object();
        if let (JsValue::Object(object), Some(proto)) = (&object, prototype(class)) {
            object.borrow_mut().prototype = Some(proto);
        }
        object
    };
    let perf = object(&performance);
    for (slot, class) in [("\0mark", &mark), ("\0measure", &measure), ("\0navigation", &navigation)] {
        if let Some(proto) = prototype(class) {
            perf.set_hidden_property(slot.into(), JsValue::Object(proto));
        }
    }
    perf.set_hidden_property(ENTRIES.into(), JsValue::new_array(vec![navigation_entry(&perf, url)]));
    let phases = object(&timing);
    zeros(&phases, TIMING);
    perf.set_property("timing".into(), phases);
    let types = object(&kind);
    for (name, value) in [("TYPE_NAVIGATE", 0.0), ("TYPE_RELOAD", 1.0), ("TYPE_BACK_FORWARD", 2.0), ("TYPE_RESERVED", 255.0), ("type", 0.0), ("redirectCount", 0.0)] {
        types.set_property(name.into(), JsValue::Number(value));
    }
    perf.set_property("navigation".into(), types);
    perf.set_hidden_property(ORIGIN.into(), JsValue::Number(monotonic_ms()));
    perf.set_property("timeOrigin".into(), libjs::vm::native_date::date_now(vm, &[]));
    window.set("performance".into(), perf);
}

fn zeros(object: &JsValue, names: &str) {
    for name in names.split_ascii_whitespace() {
        object.set_property(name.into(), JsValue::Number(0.0));
    }
}

/// Keep the precision of the real clock. Consecutive readings are allowed
/// to coincide, including on platforms with only a millisecond tick.
pub(super) fn monotonic_ms() -> f64 {
    #[cfg(feature = "host")]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    #[cfg(not(feature = "host"))]
    { anyos_std::sys::uptime_ms() as f64 }
}

pub(super) fn now(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let elapsed = monotonic_ms() - receiver(vm).get_property(ORIGIN).to_number();
    // Guest uptime wraps every 2^32 milliseconds.
    JsValue::Number(if elapsed < 0.0 { elapsed + 4294967296.0 } else { elapsed })
}

/// The object called, or the one of the window for a detached function.
fn receiver(vm: &mut Vm) -> JsValue {
    if vm.current_this.get_property(ENTRIES).is_undefined() { vm.get_global("performance") } else { vm.current_this.clone() }
}

fn entry(perf: &JsValue, name: String, kind: &str, start: f64, duration: f64) -> JsValue {
    let entry = JsValue::new_object();
    if let (JsValue::Object(entry), JsValue::Object(proto)) = (&entry, perf.get_property(&format!("\0{kind}"))) {
        entry.borrow_mut().prototype = Some(proto);
    }
    entry.set_property("name".into(), JsValue::String(name.into()));
    entry.set_property("entryType".into(), JsValue::String(kind.into()));
    entry.set_property("startTime".into(), JsValue::Number(start));
    entry.set_property("duration".into(), JsValue::Number(duration));
    entry
}

/// The bridge currently receives no main-resource phase measurements. Do not
/// report guest uptime as load duration or assume HTTP/2.
fn navigation_entry(perf: &JsValue, url: String) -> JsValue {
    let entry = entry(perf, url, "navigation", 0.0, 0.0);
    for (name, value) in [("initiatorType", "navigation"), ("type", "navigate"), ("nextHopProtocol", ""), ("renderBlockingStatus", "blocking")] {
        entry.set_property(name.into(), JsValue::String(value.into()));
    }
    zeros(&entry, NAVIGATION);
    entry
}

fn push(perf: &JsValue, entry: &JsValue) {
    if let JsValue::Array(list) = perf.get_property(ENTRIES) {
        list.borrow_mut().push(entry.clone());
    }
}

/// The recorded entries that `wanted` accepts by name and type.
fn select(perf: &JsValue, wanted: impl Fn(&str, &str) -> bool) -> Vec<JsValue> {
    let JsValue::Array(list) = perf.get_property(ENTRIES) else { return Vec::new() };
    let list = list.borrow();
    (0..list.len()).map(|at| list.get(at))
        .filter(|entry| wanted(&entry.get_property("name").to_js_string(), &entry.get_property("entryType").to_js_string()))
        .collect()
}

fn given<'a>(args: &'a [JsValue], index: usize) -> Option<&'a JsValue> {
    args.get(index).filter(|value| !value.is_nullish())
}

/// `new PerformanceMark(name, {startTime, detail})`
fn new_mark(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let mut start = JsValue::Undefined;
    let mut detail = JsValue::Null;
    if let Some(options) = given(args, 1) {
        start = vm.get_property_invoking_getter(options, "startTime");
        detail = vm.get_property_invoking_getter(options, "detail");
    }
    let start = if start.is_undefined() { now(vm, &[]).to_number() } else { start.to_number() };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if !(start >= 0.0) {
        let error = vm.make_type_error(&format!("Failed to construct 'PerformanceMark': '{name}' cannot have a negative start time."));
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let perf = vm.get_global("performance");
    let entry = entry(&perf, name, "mark", start, 0.0);
    entry.set_property("detail".into(), if detail.is_undefined() { JsValue::Null } else { detail });
    entry
}

fn mark(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let perf = receiver(vm);
    let entry = new_mark(vm, args);
    if !entry.is_undefined() {
        push(&perf, &entry);
    }
    entry
}

/// A time given as a number, as the name of a mark or of a loading phase.
fn time_of(vm: &mut Vm, perf: &JsValue, value: &JsValue) -> Option<f64> {
    if let JsValue::Number(time) = value {
        return Some(*time);
    }
    let name = vm.string_of(value)?;
    let marks = select(perf, |other, kind| kind == "mark" && other == name);
    if let Some(mark) = marks.last() {
        return Some(mark.get_property("startTime").to_number());
    }
    if TIMING.split_ascii_whitespace().any(|phase| phase == name) {
        return Some(0.0);
    }
    canvas::dom_error(vm, "SyntaxError", &format!("Failed to execute 'measure' on 'Performance': The mark '{name}' does not exist."));
    None
}

/// `measure(name, start?, end?)` or `measure(name, {start, end, duration, detail})`
fn measure(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let perf = receiver(vm);
    let name = arg_string(vm, args, 0);
    let (mut from, mut to) = (given(args, 1).cloned(), given(args, 2).cloned());
    let (mut length, mut detail) = (None, JsValue::Null);
    if let Some(options @ JsValue::Object(_)) = from.clone() {
        let mut read = |name: &str| Some(vm.get_property_invoking_getter(&options, name)).filter(|value| !value.is_nullish());
        (from, to, length) = (read("start"), read("end"), read("duration").map(|value| value.to_number()));
        detail = read("detail").unwrap_or(JsValue::Null);
    }
    let current = now(vm, &[]).to_number();
    let mut times = [None, None];
    for (time, value) in times.iter_mut().zip([&from, &to]) {
        if let Some(value) = value {
            *time = time_of(vm, &perf, value);
            if time.is_none() {
                return JsValue::Undefined;
            }
        }
    }
    let end = times[1].or_else(|| Some(times[0]? + length?)).unwrap_or(current);
    let start = times[0].or_else(|| Some(end - length?)).unwrap_or(0.0);
    if option_env!("SURF_TRACE_FRAMES").is_some() {
        anyos_std::println!("[js-measure] {} elapsed={}ms", name, end - start);
    }
    let entry = entry(&perf, name, "measure", start, end - start);
    entry.set_property("detail".into(), detail);
    push(&perf, &entry);
    entry
}

fn entries(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    make_array(select(&receiver(vm), |_, _| true))
}

fn entries_by_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let kind = given(args, 1).map(JsValue::to_js_string);
    make_array(select(&receiver(vm), |other, of| other == name && kind.as_deref().map_or(true, |kind| kind == of)))
}

fn entries_by_type(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let kind = arg_string(vm, args, 0);
    make_array(select(&receiver(vm), |_, of| of == kind))
}

fn clear(vm: &mut Vm, args: &[JsValue], kind: &str) -> JsValue {
    let name = given(args, 0).map(JsValue::to_js_string);
    let perf = receiver(vm);
    let kept = select(&perf, |other, of| of != kind || name.as_deref().is_some_and(|name| name != other));
    if let JsValue::Array(list) = perf.get_property(ENTRIES) {
        *list.borrow_mut() = libjs::value::JsArray::from_vec(kept);
    }
    JsValue::Undefined
}

/// The data of an object as a plain one.
fn to_json(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let copy = JsValue::new_object();
    if let JsValue::Object(object) = &vm.current_this {
        for (name, property) in object.borrow().properties.iter().filter(|(_, property)| property.enumerable) {
            copy.set_property(name.as_str().into(), property.value.clone());
        }
    }
    copy
}

#[cfg(test)]
#[test]
fn the_timeline_follows_user_timing() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<p>x</p>");
    page.execute_js(&[String::from(r#"
        const of = (type, name) => Object.getOwnPropertyDescriptor(type.prototype, name).get;
        const mark = performance.mark('a', { startTime: 5, detail: { n: 1 } });
        performance.mark('b', { startTime: 9 });
        const between = performance.measure('ab', 'a', 'b'), options = performance.measure('o', { start: 2, duration: 3, detail: 'd' });
        const caught = run => { try { run(); return 'none'; } catch (error) { return error.name; } };
        console.log(mark instanceof PerformanceMark, mark.detail.n, between instanceof PerformanceMeasure, between.startTime, between.duration,
            options.startTime + options.duration, options.detail, new PerformanceMark('c').detail, performance.getEntriesByName('c').length);
        console.log(caught(() => performance.measure('x', 'missing')), caught(() => performance.mark('x', { startTime: -1 })),
            caught(() => new PerformanceMeasure()), performance.measure('n', 'navigationStart').startTime);
        console.log(of(PerformanceEntry, 'name').call(mark), of(PerformanceEntry, 'startTime').call(mark), of(Performance, 'timeOrigin').call(performance) > 1e12,
            of(PerformanceResourceTiming, 'initiatorType').call(performance.getEntriesByType('navigation')[0]), JSON.stringify(between));
        console.log(performance instanceof EventTarget, performance.timing instanceof PerformanceTiming, String(performance),
            Performance.prototype.now.call(performance) >= 0, typeof Performance.prototype.setResourceTimingBufferSize, Object.keys(performance).includes('now'));
        performance.clearMarks('a'); console.log(performance.getEntriesByType('mark').map(entry => entry.name).join());
        performance.clearMeasures(); console.log(performance.getEntries().length);
    "#)]);
    assert_eq!(page.js_console().join("|"), "true 1 true 5 4 5 d null 0|SyntaxError TypeError TypeError 0|\
a 5 true navigation {\"name\":\"ab\",\"entryType\":\"measure\",\"startTime\":5,\"duration\":4,\"detail\":null}|\
true true [object Performance] true function false|b|2");
}
