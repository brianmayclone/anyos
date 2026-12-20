// SPDX-License-Identifier: MIT
//! Requests for the host's mounted video surface. Script never decides whether
//! a click was trusted or whether the compositor has changed modes.
use super::{
    get_bridge, native_promise, this_node_id, Dom, EventData, JsRuntime, JsValue, Vm, WebView,
};

#[derive(Default)]
pub(super) struct State {
    activation: bool,
    active: Option<i64>,
    request: Option<(i64, bool)>,
    pending: Option<JsValue>,
}

fn denied(vm: &mut Vm) -> JsValue {
    let error = vm.make_type_error("Fullscreen requires a clicked, active video");
    native_promise::promise_reject(vm, &[error])
}

pub(in crate::js) fn enter(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let node = this_node_id(vm);
    let receiver = vm.current_this.clone();
    let Some(queue) = get_bridge(vm).and_then(|b| {
        b.element_wrappers
            .get(&node)
            .filter(|wrapper| wrapper.strict_eq(&receiver))
            .map(|_| b.media.clone())
    }) else {
        return denied(vm);
    };
    let mut media = queue.borrow_mut();
    let enabled = media.enabled;
    let state = &mut media.fullscreen;
    if !enabled
        || node < 0
        || !state.activation
        || state.pending.is_some()
        || state.active.is_some()
    {
        return denied(vm);
    }
    state.activation = false;
    state.request = Some((node, true));
    let promise = native_promise::make_pending_promise(vm);
    state.pending = Some(promise.clone());
    promise
}

pub(in crate::js) fn exit(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(queue) = get_bridge(vm).map(|b| b.media.clone()) else {
        return denied(vm);
    };
    let mut media = queue.borrow_mut();
    let state = &mut media.fullscreen;
    let Some(node) = state.active.filter(|_| state.pending.is_none()) else {
        return denied(vm);
    };
    state.request = Some((node, false));
    let promise = native_promise::make_pending_promise(vm);
    state.pending = Some(promise.clone());
    promise
}

pub(in crate::js) fn current(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Null;
    };
    let node = bridge.media.borrow().fullscreen.active;
    node.and_then(|id| bridge.element_wrappers.get(&id).cloned())
        .unwrap_or(JsValue::Null)
}

impl WebView {
    pub(crate) fn set_video_click_activation(&mut self, clicked: bool) {
        self.js_runtime.media.borrow_mut().fullscreen.activation = clicked;
    }

    pub fn take_video_fullscreen_request(&mut self) -> Option<(usize, bool)> {
        let (id, enter) = self
            .js_runtime
            .media
            .borrow_mut()
            .fullscreen
            .request
            .take()?;
        Some((usize::try_from(id).ok()?, enter))
    }
}

impl JsRuntime {
    pub(super) fn fullscreen_reply(&mut self, dom: &Dom, id: usize, active: Option<bool>) {
        let promise = {
            let mut queue = self.media.borrow_mut();
            let state = &mut queue.fullscreen;
            if state.pending.is_none() && state.active != Some(id as i64) {
                return;
            }
            if let Some(entered) = active {
                state.active = entered.then_some(id as i64);
            }
            state.pending.take()
        };
        let success = active.is_some();
        if let Some(promise) = promise {
            let vm = self.engine.vm();
            let result = if success {
                Ok(JsValue::Undefined)
            } else {
                Err(vm.make_type_error("Video fullscreen unavailable"))
            };
            native_promise::settle_host_promise(vm, &promise, result);
        }
        let name = if success {
            "fullscreenchange"
        } else {
            "fullscreenerror"
        };
        self.dispatch_event(dom, id, name, &EventData::None);
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn video_fullscreen_needs_a_native_click_and_waits_for_the_host() {
    use crate::js::media::{VideoEvent, VideoUpdate};
    let mut page = WebView::new(280, 160);
    page.set_html_no_js("<video src='clip.webm'></video>");
    page.enable_video_playback(true);
    page.execute_js(&[r#"
        var player=document.querySelector("video");
        player.requestFullscreen().catch(e=>console.log("denied", e.name));
        player.addEventListener("fullscreenchange",()=>console.log("changed", document.fullscreenElement===player));
    "#.into()]);
    assert!(page.take_video_fullscreen_request().is_none());
    assert!(page.js_console().join(" ").contains("denied TypeError"));
    page.set_video_click_activation(true);
    page.execute_js(&["player.requestFullscreen.call({__nodeId:player.__nodeId}).catch(()=>console.log('bad-target'))".into()]);
    assert!(page.take_video_fullscreen_request().is_none());
    assert!(page.js_console().join(" ").contains("bad-target"));
    page.execute_js(&["player.requestFullscreen().then(()=>console.log('entered'))".into()]);
    page.set_video_click_activation(false);
    assert!(!page.js_console().join(" ").contains("entered"));
    let (id, enter) = page.take_video_fullscreen_request().unwrap();
    assert!(enter);
    for active in [true, false] {
        page.queue_video_update(VideoUpdate {
            id,
            event: VideoEvent::Fullscreen(Some(active)),
            frames: Default::default(),
            position_ms: 0,
            duration_ms: 0,
        });
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        if active {
            assert!(page.js_console().join(" ").contains("entered"));
            assert!(page.js_console().join(" ").contains("changed true"));
            page.execute_js(&["document.exitFullscreen()".into()]);
            assert_eq!(page.take_video_fullscreen_request(), Some((id, false)));
        }
    }
    assert!(page.js_console().join(" ").contains("changed false"));
}
