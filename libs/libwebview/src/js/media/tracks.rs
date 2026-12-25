// SPDX-License-Identifier: MIT
//! Live text track lists for script-created tracks. External WebVTT resources
//! and cue presentation are handled separately from the list lifecycle.
use crate::js::{
    event_target, native_set_timeout,
    window::{illegal_constructor, make_native_constructor},
};
use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;
use libjs::{
    value::{JsObject, Property},
    vm::native_fn,
    JsValue, Vm,
};

pub(in crate::js) fn install(
    vm: &Vm,
    window: &mut JsObject,
    event_proto: Option<Rc<RefCell<JsObject>>>,
) {
    for name in ["TextTrackList", "TextTrack"] {
        let ctor = make_native_constructor(vm, name, illegal_constructor, event_proto.clone());
        if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
            let mut proto = proto.borrow_mut();
            event_target::install(&mut proto);
            if name == "TextTrackList" {
                proto.set("getTrackById".into(), native_fn("getTrackById", get_by_id));
            }
        }
        window.set(name.into(), ctor);
    }
    let media = window.get("HTMLMediaElement");
    if let JsValue::Object(proto) = vm.get_property_with_proto(&media, "prototype") {
        let mut proto = proto.borrow_mut();
        proto.properties.insert(
            "textTracks".into(),
            Property::accessor(Some(native_fn("get textTracks", list)), None),
        );
        proto.set("addTextTrack".into(), native_fn("addTextTrack", add));
    }
}

fn target(vm: &mut Vm, name: &'static str) -> JsObject {
    let mut obj = JsObject::with_tag(name);
    let ctor = vm.get_global(name);
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        obj.prototype = Some(proto);
    }
    obj
}

fn list(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let cached = vm.current_this.get_property("__textTracks");
    if let JsValue::Object(_) = cached {
        return cached;
    }
    let mut object = target(vm, "TextTrackList");
    super::super::lists::iterate_by_index(&mut object, "TextTrackList");
    object
        .properties
        .insert("length".into(), Property::readonly(JsValue::Number(0.)));
    for name in ["onaddtrack", "onremovetrack", "onchange"] {
        object.set(name.into(), JsValue::Null);
    }
    let result = JsValue::Object(Rc::new(RefCell::new(object)));
    vm.current_this
        .set_hidden_property("__textTracks".into(), result.clone());
    result
}

fn get_by_id(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(id) = args.first() else {
        vm.throw_native(vm.make_type_error("getTrackById requires an ID"));
        return JsValue::Undefined;
    };
    let id = id.to_js_string();
    let list = &vm.current_this;
    for i in 0..(list.get_property("length").to_number() as usize).min(256) {
        let track = list.get_property(&alloc::format!("{i}"));
        if track.get_property("id").to_js_string() == id {
            return track;
        }
    }
    JsValue::Null
}

fn add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = |index: usize| {
        args.get(index)
            .filter(|v| !matches!(v, JsValue::Undefined))
            .map(JsValue::to_js_string)
            .unwrap_or_default()
    };
    let kind = text(0);
    if !matches!(
        kind.as_str(),
        "subtitles" | "captions" | "descriptions" | "chapters" | "metadata"
    ) {
        vm.throw_native(vm.make_type_error("Unknown text track kind"));
        return JsValue::Undefined;
    }
    let list = list(vm, &[]);
    let count = list.get_property("length").to_number() as usize;
    if count >= 256 {
        vm.throw_native(vm.make_type_error("Too many text tracks"));
        return JsValue::Undefined;
    }
    let mut object = target(vm, "TextTrack");
    for (name, value) in [
        ("id", String::new()),
        ("label", text(1)),
        ("language", text(2)),
        ("kind", kind),
    ] {
        object
            .properties
            .insert(name.into(), Property::readonly(JsValue::String(value.into())));
    }
    object.set("mode".into(), JsValue::String("hidden".into()));
    object.set("oncuechange".into(), JsValue::Null);
    for name in ["cues", "activeCues"] {
        object.properties.insert(
            name.into(),
            Property::readonly(JsValue::new_array(Vec::new())),
        );
    }
    let track = JsValue::Object(Rc::new(RefCell::new(object)));
    if let JsValue::Object(target) = &list {
        let mut target = target.borrow_mut();
        target
            .properties
            .insert(alloc::format!("{count}"), Property::readonly(track.clone()));
        target.properties.insert(
            "length".into(),
            Property::readonly(JsValue::Number((count + 1) as f64)),
        );
        target.invalidate_shape();
    }
    // A media task runs after the script's microtask checkpoint.
    native_set_timeout(
        vm,
        &[
            native_fn("addtrack", notify),
            JsValue::Number(0.),
            list,
            track.clone(),
        ],
    );
    track
}

fn notify(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [list, track] = args else {
        return JsValue::Undefined;
    };
    let event = JsValue::new_object();
    event.set_property("type".into(), JsValue::String("addtrack".into()));
    event.set_property("track".into(), track.clone());
    let saved = core::mem::replace(&mut vm.current_this, list.clone());
    event_target::dispatch_event(vm, "addtrack", event);
    vm.current_this = saved;
    JsValue::Undefined
}

#[test]
fn media_tracks_are_live_and_announce_additions_after_promises() {
    let mut page = crate::WebView::new(320, 200);
    page.set_html_no_js("<video></video>");
    page.execute_js(&[String::from(r#"
        const video=document.querySelector("video"), audio=document.createElement("audio"), list=video.textTracks;
        const seen=[];
        list.onaddtrack=e=>seen.push(e.track===track && e.target===list);
        list.addEventListener("addtrack",e=>seen.push(e.track.kind));
        const track=video.addTextTrack("subtitles","Titel","de");
        let bad=false;try {video.addTextTrack("bad")}catch(e){bad=e instanceof TypeError}
        console.log(list===video.textTracks,list instanceof TextTrackList,list instanceof EventTarget,
            list.length,list[0]===track,track instanceof TextTrack, track.mode,track.label,track.language,
            list.getTrackById("")===track,list.getTrackById("other")===null,audio.textTracks.length,bad);
        Promise.resolve().then(()=>seen.push("promise"));
    "#)]);
    page.run_timers_with_budget(10, 32);
    page.execute_js(&[String::from("console.log(seen.join(','));")]);
    assert_eq!(
        page.js_console().join(" "),
        "true true true 1 true true hidden Titel de true true 0 true promise,true,subtitles"
    );
}
