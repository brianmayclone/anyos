// SPDX-License-Identifier: MIT
//! Web Animation handles for the inline opacity and transform renderer.

use super::*;
use crate::js::{event_target, window::make_native_constructor};
use libjs::vm::native_promise;

pub(in crate::js) fn install(
    vm: &Vm,
    window: &mut JsObject,
    document: &JsValue,
    target: Option<alloc::rc::Rc<core::cell::RefCell<JsObject>>>,
) {
    let effect = make_native_constructor(vm, "KeyframeEffect", effect_ctor, None);
    window.set("KeyframeEffect".into(), effect);
    let ctor = make_native_constructor(vm, "Animation", animation_ctor, target);
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        let mut proto = proto.borrow_mut();
        event_target::install(&mut proto);
        proto.set("play".into(), native_fn("play", play));
        proto.set("pause".into(), native_fn("pause", pause));
        proto.set("cancel".into(), native_fn("cancel", cancel));
        proto.set("finish".into(), native_fn("finish", finish));
    }
    window.set("Animation".into(), ctor);
    let timeline = JsValue::new_object();
    timeline.set_property("currentTime".into(), JsValue::Number(0.));
    document.set_property("timeline".into(), timeline);
}

fn instance(vm: &mut Vm, name: &str) -> JsValue {
    let ctor = vm.get_global(name);
    let value = JsValue::new_object();
    if let (JsValue::Object(o), JsValue::Object(proto)) =
        (&value, vm.get_property_with_proto(&ctor, "prototype"))
    {
        o.borrow_mut().prototype = Some(proto);
    }
    value
}

fn effect_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let effect = instance(vm, "KeyframeEffect");
    effect.set_property(
        "target".into(),
        args.first().cloned().unwrap_or(JsValue::Null),
    );
    effect.set_hidden_property(
        "\0frames".into(),
        args.get(1).cloned().unwrap_or(JsValue::Undefined),
    );
    effect.set_hidden_property(
        "\0timing".into(),
        args.get(2).cloned().unwrap_or(JsValue::Undefined),
    );
    effect
}

fn animation_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let handle = instance(vm, "Animation");
    vm.track_realm_object(&handle);
    handle.set_property(
        "effect".into(),
        args.first().cloned().unwrap_or(JsValue::Null),
    );
    let timeline = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| vm.get_global("document").get_property("timeline"));
    handle.set_property("timeline".into(), timeline);
    handle.set_property("finished".into(), native_promise::make_pending_promise(vm));
    handle.set_property("currentTime".into(), JsValue::Null);
    set_state(&handle, "idle");
    handle
}

pub(super) fn animate(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let effect = effect_ctor(
        vm,
        &[
            vm.current_this.clone(),
            args.first().cloned().unwrap_or(JsValue::Undefined),
            args.get(1).cloned().unwrap_or(JsValue::Undefined),
        ],
    );
    let handle = animation_ctor(vm, &[effect]);
    start(vm, &handle);
    handle
}

fn set_state(handle: &JsValue, state: &str) {
    handle.set_property("playState".into(), JsValue::String(state.into()));
}

fn start(vm: &mut Vm, handle: &JsValue) {
    match handle.get_property("playState").to_js_string().as_str() {
        "running" => return,
        "paused" => return set_state(handle, "running"),
        "finished" => {
            handle.set_property("finished".into(), native_promise::make_pending_promise(vm))
        }
        _ => {}
    }
    let effect = handle.get_property("effect");
    let target = effect.get_property("target");
    let frames = effect.get_property("\0frames");
    let timing = effect.get_property("\0timing");
    set_state(handle, "running");
    handle.set_property("currentTime".into(), JsValue::Number(0.));
    start_effect(vm, handle, &target, &frames, &timing);
}

fn play(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    start(vm, &vm.current_this.clone());
    JsValue::Undefined
}

fn pause(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if vm.current_this.get_property("playState").to_js_string() == "idle" {
        start(vm, &vm.current_this.clone());
    }
    set_state(&vm.current_this, "paused");
    JsValue::Undefined
}

fn cancel(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let handle = vm.current_this.clone();
    if handle.get_property("playState").to_js_string() != "idle" {
        let err = vm.make_type_error("Animation cancelled");
        err.set_property("name".into(), JsValue::String("AbortError".into()));
        native_promise::settle_host_promise(vm, &handle.get_property("finished"), Err(err));
        handle.set_property("finished".into(), native_promise::make_pending_promise(vm));
        handle.set_property("currentTime".into(), JsValue::Null);
        set_state(&handle, "idle");
        queue_event(vm, handle, "cancel");
    }
    JsValue::Undefined
}

fn finish(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let handle = vm.current_this.clone();
    if handle.get_property("playState").to_js_string() == "idle" {
        start(vm, &handle);
    }
    if handle.get_property("playState").to_js_string() != "finished" {
        let timing = handle.get_property("effect").get_property("\0timing");
        let (duration, delay, iterations, _) = parse_animation_options(Some(&timing));
        if iterations == 0 {
            let error = vm.make_type_error("Cannot finish an infinite animation");
            error.set_property("name".into(), JsValue::String("InvalidStateError".into()));
            vm.throw_native(error);
            return JsValue::Undefined;
        }
        let end = delay.saturating_add(duration.saturating_mul(iterations as u64));
        handle.set_property("currentTime".into(), JsValue::Number(end as f64));
        set_state(&handle, "finished");
        native_promise::settle_host_promise(
            vm,
            &handle.get_property("finished"),
            Ok(handle.clone()),
        );
        queue_event(vm, handle, "finish");
    }
    JsValue::Undefined
}

fn queue_event(vm: &mut Vm, handle: JsValue, kind: &str) {
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        push_pending_timer(&mut bridge.timers, event_task(id, handle, kind));
    }
}

pub(in crate::js) fn event_task(id: u32, handle: JsValue, kind: &str) -> PendingTimer {
    fn dispatch(vm: &mut Vm, args: &[JsValue]) -> JsValue {
        let kind = arg_string(vm, args, 0);
        let event = JsValue::new_object();
        event.set_property("type".into(), JsValue::String(kind.clone().into()));
        event_target::dispatch_event(vm, &kind, event);
        JsValue::Undefined
    }
    PendingTimer {
        id,
        callback: native_fn("animationEvent", dispatch),
        this_arg: handle,
        args: alloc::vec![JsValue::String(kind.into())],
        delay_ms: 0,
        repeat: false,
        elapsed_ms: 0,
        kind: crate::js::TimerKind::Ordinary,
    }
}

fn start_effect(
    vm: &mut Vm,
    handle: &JsValue,
    target: &JsValue,
    keyframes: &JsValue,
    timing: &JsValue,
) {
    let node_id = extract_node_id(target);
    let from_opacity = read_keyframe_number(keyframes, "opacity", false);
    let to_opacity = read_keyframe_number(keyframes, "opacity", true);
    let from_transform = read_keyframe_string(keyframes, "transform", false);
    let to_transform = read_keyframe_string(keyframes, "transform", true);
    let (duration_ms, delay_ms, iterations, fill_forwards) = parse_animation_options(Some(timing));
    let style = inline_style::cached(target);
    let current_opacity = match style.get_property("opacity") {
        JsValue::Number(n) => Some(n as f32),
        JsValue::String(s) => s.parse::<f32>().ok(),
        _ => None,
    };
    let current_transform = match style.get_property("transform") {
        JsValue::String(s) if !s.is_empty() => Some(s),
        _ => None,
    };

    let opacity = from_opacity.is_some() || to_opacity.is_some();
    let transform = from_transform.is_some() || to_transform.is_some();
    let anim = StyleAnimation {
        node_id,
        handle: handle.clone(),
        promise: handle.get_property("finished"),
        original_opacity: current_opacity
            .map(|n| alloc::format!("{n}"))
            .unwrap_or_default(),
        original_transform: current_transform.clone().unwrap_or_default().into(),
        duration_ms,
        delay_ms,
        elapsed_ms: 0,
        iterations,
        fill_forwards,
        from_opacity: from_opacity
            .or(current_opacity.filter(|_| opacity))
            .or(to_opacity),
        to_opacity: to_opacity.or(from_opacity).or(current_opacity),
        from_transform: from_transform
            .clone()
            .or_else(|| current_transform.clone().filter(|_| transform).map(String::from))
            .or_else(|| to_transform.clone()),
        to_transform: to_transform.or(from_transform).or(current_transform.map(String::from)),
    };

    if let Some(bridge) = get_bridge(vm) {
        bridge.pending_style_animations.push(anim);
    }
}
