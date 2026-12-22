// SPDX-License-Identifier: MIT
//! MediaSource attachment is a sequence of media tasks, not a synchronous
//! state change or a promise reaction. Detaching drops all remaining tasks.
use super::{store, JsValue, Vm};
use crate::dom::Dom;
use crate::js::{media::Queue, EventData, JsRuntime};
use alloc::{collections::VecDeque, string::String, vec::Vec};

enum Stage {
    Play,
    Waiting,
    Pause(Vec<JsValue>),
    LoadStart,
    Open,
}

pub(super) struct Pending {
    video: JsValue,
    events: VecDeque<Stage>,
    load_started: bool,
}

impl Pending {
    pub(super) fn new(video: JsValue) -> Self {
        Self {
            video,
            events: VecDeque::new(),
            load_started: false,
        }
    }
}

pub(in crate::js::media) fn request_play(vm: &mut Vm, id: i64) -> bool {
    let Some(store) = store(vm) else { return true };
    let mut store = store.borrow_mut();
    let Some(pending) = store
        .sources
        .iter_mut()
        .find(|s| s.node == Some(id))
        .and_then(|s| s.opening.as_mut())
    else {
        return true;
    };
    if pending.video.get_property("paused").to_boolean() {
        // Reserve both playback events and the following pause before the
        // caller creates a promise or submits a decoder command.
        if pending.events.len() > 256 - 3 {
            return false;
        }
        pending.events.push_back(Stage::Play);
        pending.events.push_back(Stage::Waiting);
        pending
            .video
            .set_property("paused".into(), JsValue::Bool(false));
    }
    true
}

pub(in crate::js::media) fn request_pause(vm: &mut Vm, id: i64) -> bool {
    let Some(store) = store(vm) else { return false };
    let mut store = store.borrow_mut();
    let Some(source) = store.sources.iter_mut().find(|s| s.node == Some(id)) else {
        return false;
    };
    let Some(pending) = source.opening.as_mut() else {
        return false;
    };
    if pending.video.get_property("paused").to_boolean() {
        return true;
    }
    let Some(bridge) = super::get_bridge(vm) else {
        return false;
    };
    let mut queue = bridge.media.borrow_mut();
    queue.requests.retain(|(node, _)| *node != id);
    source.waiting = false;
    pending
        .video
        .set_property("paused".into(), JsValue::Bool(true));
    pending
        .events
        .push_back(Stage::Pause(queue.pending.remove(&id).unwrap_or_default()));
    true
}

pub(super) fn abort(vm: &mut Vm, promises: Vec<JsValue>) {
    for promise in promises {
        let error = vm.make_error("The play request was interrupted");
        error.set_property("name".into(), JsValue::String("AbortError".into()));
        libjs::vm::native_promise::settle_host_promise(vm, &promise, Err(error));
    }
}

impl Pending {
    pub(super) fn cancel(self, vm: &mut Vm) {
        for event in self.events {
            if let Stage::Pause(promises) = event {
                abort(vm, promises);
            }
        }
    }
}

impl Queue {
    pub(in crate::js) fn opening_pending(&self) -> bool {
        self.store
            .borrow()
            .sources
            .iter()
            .any(|s| s.opening.is_some())
    }
}

impl JsRuntime {
    pub(in crate::js) fn dispatch_opening(&mut self, dom: &Dom) -> bool {
        let (video, object, stage) = {
            let queue = self.media.borrow();
            let mut store = queue.store.borrow_mut();
            let Some(source) = store.sources.iter_mut().find(|s| s.opening.is_some()) else {
                return false;
            };
            let mut pending = source.opening.take().unwrap();
            let stage = pending
                .events
                .pop_front()
                .unwrap_or(if pending.load_started {
                    Stage::Open
                } else {
                    Stage::LoadStart
                });
            let video = pending.video.clone();
            if !matches!(stage, Stage::Open) {
                video.set_property("networkState".into(), JsValue::Number(2.));
                if let Some(url) = source.url.as_ref() {
                    video.set_hidden_property(
                        "__videoCurrentSrc".into(),
                        JsValue::String(url.clone().into()),
                    );
                }
                if matches!(stage, Stage::LoadStart) {
                    pending.load_started = true;
                }
                source.opening = Some(pending);
            } else {
                source
                    .object
                    .set_property("readyState".into(), JsValue::String("open".into()));
            }
            (video, source.object.clone(), stage)
        };

        // Listeners may detach the source or install another one. Release
        // all queue borrows before entering JS, then checkpoint promises.
        self.run_with_dom(dom, |engine| {
            let vm = engine.vm();
            if matches!(stage, Stage::Open) {
                super::dispatch(vm, &[object, JsValue::String(String::from("sourceopen").into())]);
            } else {
                let name = match stage {
                    Stage::Play => "play",
                    Stage::Waiting => "waiting",
                    Stage::Pause(_) => "pause",
                    _ => "loadstart",
                };
                let saved = core::mem::replace(&mut vm.current_this, video.clone());
                let key = crate::js::event_listener_node_key(super::this_node_id(vm));
                let evt =
                    crate::js::build_event_object(vm, name, &EventData::None, video, false, false);
                crate::js::element::dispatch_synthetic_event(vm, key, name, Some(evt));
                vm.current_this = saved;
                if let Stage::Pause(promises) = stage {
                    abort(vm, promises);
                }
            }
            vm.drain_microtasks();
            JsValue::Undefined
        });
        true
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;

    #[test]
    fn opening_waits_for_a_task_and_immediate_play_precedes_loadstart() {
        let mut page = WebView::new(300, 180);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            const v=document.querySelector('video'), s=new MediaSource();
            function log(t){console.log(t,v.paused,v.readyState,v.networkState,s.readyState)}
            for(const name of ["loadstart","play","waiting"])v.addEventListener(name,()=>log(name));
            s.onsourceopen=()=>log("open");
            v.src=URL.createObjectURL(s);log("src");
            try {s.addSourceBuffer('video/webm;codecs="vp9"')} catch(e){console.log(e.name)}
            try {s.endOfStream()} catch(e){console.log(e.name)}
            v.play(); v.play(); log("called");
            Promise.resolve().then(()=>log("then"));
        "#
        .into()]);
        let before = "src true 0 3 closed InvalidStateError InvalidStateError called false 0 3 closed then false 0 3 closed";
        assert_eq!(page.js_console().join(" "), before);
        for _ in 0..4 {
            page.run_timers_with_budget(1, 1);
        }
        assert_eq!(page.js_console().join(" "), alloc::format!("{before} play false 0 2 closed waiting false 0 2 closed loadstart false 0 2 closed open false 0 2 open"));
    }

    #[test]
    fn early_pause_rejects_play_after_the_pause_event_and_does_not_start_the_decoder() {
        let mut page = WebView::new(300, 180);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            const v=document.querySelector('video'), s=new MediaSource();
            for(const name of ["loadstart","play","waiting","pause"]) v.addEventListener(name,()=>console.log(name));
            s.onsourceopen=()=>console.log("open");
            v.src=URL.createObjectURL(s);
            v.play().catch(e=>console.log(e.name)); v.pause();
            console.log(v.paused);
        "#.into()]);
        page.run_timers_with_budget(5, 8);
        assert!(page.take_video_commands().is_empty());
        assert_eq!(
            page.js_console().join(" "),
            "true play waiting pause AbortError loadstart open"
        );
    }

    #[test]
    fn saturating_the_event_queue_leaves_no_live_play_request() {
        let mut page = WebView::new(300, 180);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            const v=document.querySelector('video'), s=new MediaSource();
            let aborted=0,overflow=0;
            v.src=URL.createObjectURL(s);
            for(let i=0;i<86;i++){
                v.play().catch(e=>{if(e.name==="AbortError")aborted++;else if(e.name==="QuotaExceededError")overflow++;});
                v.pause();
            }
        "#.into()]);
        for _ in 0..34 {
            page.run_timers_with_budget(5, 8);
        }
        assert!(page.take_video_commands().is_empty());
        page.execute_js(&["console.log(aborted,overflow,v.paused,s.readyState)".into()]);
        assert_eq!(page.js_console().join(" "), "85 1 true open");
    }

    #[test]
    fn replacing_source_from_loadstart_cancels_the_old_open() {
        let mut page = WebView::new(300, 180);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            const v=document.querySelector('video'), a=new MediaSource(), b=new MediaSource();
            a.onsourceopen=()=>console.log("unexpected open");
            a.onsourceclose=()=>console.log("unexpected close");
            b.onsourceopen=()=>console.log("new",a.readyState,b.readyState);
            let count=0;
            v.addEventListener("loadstart",()=>{
                console.log("load",v.networkState,v.paused);
                if(!count++)v.src=URL.createObjectURL(b);
            });
            v.src=URL.createObjectURL(a);
        "#
        .into()]);
        page.run_timers_with_budget(5, 8);
        assert_eq!(
            page.js_console().join(" "),
            "load 2 true load 2 true new closed open"
        );
    }
}
