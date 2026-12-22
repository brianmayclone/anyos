// SPDX-License-Identifier: MIT
//! Immutable TimeRanges snapshots for the contiguous finite WebM reader.
use super::{fail, store, target, this_node_id, JsValue, Vm};
use libjs::{value::Property, vm::native_fn};

pub(super) fn install(vm: &Vm, window: &mut libjs::value::JsObject) {
    use crate::js::window::{illegal_constructor, make_native_constructor};
    let ctor = make_native_constructor(vm, "TimeRanges", illegal_constructor, None);
    if let JsValue::Object(o) = vm.get_property_with_proto(&ctor, "prototype") {
        let mut proto = o.borrow_mut();
        proto.set("start".into(), native_fn("start", start));
        proto.set("end".into(), native_fn("end", end));
    }
    window.set("TimeRanges".into(), ctor);
}

fn start(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if end(vm, args).is_undefined() {
        return JsValue::Undefined;
    }
    JsValue::Number(0.)
}

fn end(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(index) = args.first() else {
        return fail(vm, "TypeError");
    };
    if libjs::vm::native_math::to_uint32(index.to_number()) != 0
        || vm.current_this.get_property("length").to_number() != 1.
    {
        return fail(vm, "IndexSizeError");
    }
    vm.current_this.get_property("__rangeEnd")
}

fn snapshot(vm: &mut Vm, seconds: Option<f64>) -> JsValue {
    let ranges = target(vm, "TimeRanges");
    if let JsValue::Object(o) = &ranges {
        let mut o = o.borrow_mut();
        let length = if seconds.is_some() { 1. } else { 0. };
        o.properties
            .insert("length".into(), Property::readonly(JsValue::Number(length)));
        if let Some(end) = seconds {
            let mut slot = Property::readonly(JsValue::Number(end));
            slot.enumerable = false;
            o.properties.insert("__rangeEnd".into(), slot);
        }
    }
    ranges
}

pub(super) fn track(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let store = store.borrow();
    let Some(t) = store
        .sources
        .iter()
        .flat_map(|s| &s.tracks)
        .find(|t| t.object.strict_eq(&vm.current_this))
    else {
        return fail(vm, "InvalidStateError");
    };
    snapshot(vm, t.range_end)
}

pub(in crate::js) fn media(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let node = this_node_id(vm);
    let end = store(vm).and_then(|store| {
        let store = store.borrow();
        let source = store.sources.iter().find(|s| s.node == Some(node))?;
        let mut tracks = source.tracks.iter();
        let first = tracks.next()?.range_end?;
        tracks.try_fold(first, |until, t| Some(until.min(t.range_end?)))
    });
    snapshot(vm, end)
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_ranges_are_snapshots_of_committed_tracks() {
    let mut page = super::WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[alloc::string::String::from(
        r#"
        const v=document.querySelector('video');
        const s=new MediaSource();
        s.addEventListener('sourceopen',()=>{
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            const a=s.addSourceBuffer('audio/webm; codecs="opus"');
            const before=b.buffered;
            try { before.start(0); } catch (e) { console.log(e.name); }
            const bytes=[26,69,223,163,128,24,83,128,103,250,21,73,169,102,135,42,215,
                         177,131,15,66,64,22,84,174,107,128,31,67,182,117,131,231,129,0,
                         31,67,182,117,132,231,130,11,184];
            b.addEventListener("updateend",()=>{
                console.log(before instanceof TimeRanges,before.length,b.buffered.start(0),
                    b.buffered.end(0),v.buffered.length);
                bytes[bytes.length-2]=10;
                bytes[bytes.length-1]=40;
                a.appendBuffer(new Uint8Array(bytes));
            });
            a.addEventListener("updateend",()=>{
                const old=v.buffered;
                console.log(old.end(0),v.seekable.end(0));
                s.removeSourceBuffer(a);
                console.log(old.end(0),v.buffered.end(0));
                try { old.end(1); } catch (e) { console.log(e.name); }
            });
            b.appendBuffer(new Uint8Array(bytes));
        });
        v.src=URL.createObjectURL(s);
        "#,
    )]);
    page.run_timers_with_budget(5, 8);
    let log = page.js_console().join(" ");
    assert!(
        log.contains("IndexSizeError true 0 0 3 0 2.6 2.6 2.6 3 IndexSizeError"),
        "{log}"
    );
}

#[cfg(all(test, feature = "host"))]
#[test]
fn short_stream_prefix_is_buffered_even_while_decoder_is_waiting() {
    let mut page = super::WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[alloc::string::String::from(
        r#"
        const v=document.querySelector('video'),s=new MediaSource();
        s.onsourceopen=()=>{
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            const init=[26,69,223,163,128,24,83,128,103,255,21,73,169,102,135,42,215,
                         177,131,15,66,64,22,84,174,107,150,174,148,131,129,1,134,133,
                         86,95,86,80,57,224,136,176,130,1,224,186,130,1,14];
            function cluster(t){
                return [31,67,182,117,139,231,130,t>>8,t&255,163,133,129,0,0,128,0];
            }
            b.onupdateend=()=>console.log(b.buffered.length,v.buffered.length,
                b.buffered.length ? b.buffered.end(0) : 0);
            b.appendBuffer(new Uint8Array(init.concat(cluster(0),cluster(1000))));
            v.play();
        };
        v.src=URL.createObjectURL(s);
        "#,
    )]);
    page.run_timers_with_budget(5, 8);
    let commands = page.take_video_commands();
    assert_eq!(commands.len(), 1);
    let id = commands[0].0;
    let url = page.video_source(id).unwrap().to_owned();
    assert!(matches!(
        page.media_input(id, &url),
        super::MediaInput::Pending
    ));
    assert_eq!(page.js_console().join(" "), "1 1 1");
}
