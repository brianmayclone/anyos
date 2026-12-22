// SPDX-License-Identifier: MIT
//! Requests for the host's mounted video surface. Script never decides whether
//! a click was trusted or whether the compositor has changed modes.
use super::{
    get_bridge, native_promise, this_node_id, Dom, EventData, JsRuntime, JsValue, Vm, WebView,
};

#[derive(Default)]
pub(super) struct State {
    activation: bool,
    // The host only knows the video. DOM events and fullscreenElement
    // belong to the requesting player element, which can be its ancestor.
    owner: Option<i64>,
    surface: Option<i64>,
    active: bool,
    request: Option<(i64, bool)>,
    pending: Option<JsValue>,
}

fn denied(vm: &mut Vm) -> JsValue {
    let error = vm.make_type_error("Fullscreen requires a clicked, active video");
    native_promise::promise_reject(vm, &[error])
}

/// Accept only one video in a connected, bounded subtree. Never use an
/// arbitrary first match in a feed containing multiple players.
fn video_surface(dom: &Dom, owner: usize) -> Option<usize> {
    let mut root = owner;
    for _ in 0..dom.nodes.len() {
        if root == 0 {
            break;
        }
        root = dom.nodes.get(root)?.parent?;
    }
    if root != 0 {
        return None;
    }
    let mut remaining = 4096usize;
    let mut stack = alloc::vec![owner];
    let mut video = None;
    while let Some(node) = stack.pop() {
        remaining = remaining.checked_sub(1)?;
        let current = dom.nodes.get(node)?;
        if dom.tag(node) == Some(crate::dom::Tag::Video) {
            if video.replace(node).is_some() {
                return None;
            }
            continue;
        }
        if current.children.len() > remaining.saturating_sub(stack.len()) {
            return None;
        }
        stack.extend_from_slice(&current.children);
    }
    video
}

pub(in crate::js) fn enter(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let node = this_node_id(vm);
    let receiver = vm.current_this.clone();
    let Some(bridge) = get_bridge(vm) else {
        return denied(vm);
    };
    if node < 0
        || !bridge
            .element_wrappers
            .get(&node)
            .is_some_and(|v| v.strict_eq(&receiver))
    {
        return denied(vm);
    }
    let queue = bridge.media.clone();
    let mut media = queue.borrow_mut();
    let enabled = media.enabled;
    let state = &mut media.fullscreen;
    if !enabled || !state.activation || state.pending.is_some() || state.active {
        return denied(vm);
    }
    let Some(surface) = video_surface(bridge.dom(), node as usize) else {
        return denied(vm);
    };
    state.activation = false;
    state.owner = Some(node);
    state.surface = Some(surface as i64);
    state.request = Some((surface as i64, true));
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
    let Some(node) = state
        .surface
        .filter(|_| state.active && state.pending.is_none())
    else {
        return denied(vm);
    };
    state.request = Some((node, false));
    let promise = native_promise::make_pending_promise(vm);
    state.pending = Some(promise.clone());
    promise
}

pub(in crate::js) fn enabled(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    JsValue::Bool(get_bridge(vm).is_some_and(|bridge| bridge.media.borrow().enabled))
}

pub(in crate::js) fn current(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Null;
    };
    let state = bridge.media.borrow();
    let node = state.fullscreen.owner.filter(|_| state.fullscreen.active);
    node.and_then(|id| bridge.element_wrappers.get(&id).cloned())
        .unwrap_or(JsValue::Null)
}

impl WebView {
    pub(crate) fn set_video_click_activation(&mut self, clicked: bool) {
        let mut media = self.js_runtime.media.borrow_mut();
        media.fullscreen.activation = clicked;
        if clicked {
            media.last_activation = Some(anyos_std::sys::uptime_ms());
        }
    }

    pub fn take_video_fullscreen_request(&mut self) -> Option<(usize, bool)> {
        let (owner, id, enter) = {
            let mut queue = self.js_runtime.media.borrow_mut();
            let state = &mut queue.fullscreen;
            let (id, enter) = state.request.take()?;
            (state.owner? as usize, usize::try_from(id).ok()?, enter)
        };
        // A click callback can remove or replace the video synchronously.
        if enter && self.dom().and_then(|dom| video_surface(dom, owner)) != Some(id) {
            self.queue_video_update(super::VideoUpdate {
                id,
                event: super::VideoEvent::Fullscreen(None),
                frames: Default::default(),
                position_ms: 0,
                duration_ms: 0,
            });
            return None;
        }
        Some((id, enter))
    }
}

impl JsRuntime {
    pub(super) fn fullscreen_reply(&mut self, dom: &Dom, id: usize, active: Option<bool>) {
        let (owner, promise) = {
            let mut queue = self.media.borrow_mut();
            let state = &mut queue.fullscreen;
            if state.surface != Some(id as i64)
                || (state.pending.is_none() && active != Some(false))
            {
                return;
            }
            if let Some(entered) = active {
                state.active = entered;
            }
            let Some(owner) = state.owner else { return };
            if !state.active {
                state.surface = None;
                state.owner = None;
            }
            (owner as usize, state.pending.take())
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
        self.dispatch_event(dom, owner, name, &EventData::None);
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

#[cfg(all(test, feature = "host"))]
#[test]
fn player_container_fullscreen_tracks_the_owner_and_matching_surface() {
    use crate::js::media::{VideoEvent, VideoUpdate};
    let mut page = WebView::new(280, 160);
    page.set_html_no_js(
        r#"<div id="player"><div><video src="sample.webm"></video></div></div>
        <div id="many"><video></video><video></video></div>"#,
    );
    page.enable_video_playback(true);
    page.execute_js(&[r#"
        const panel=document.getElementById("player"), many=document.getElementById("many");
        document.addEventListener("fullscreenchange", e=>console.log("change",e.target===panel, document.fullscreenElement===panel));
        panel.requestFullscreen().catch(()=>console.log("inactive"));
    "#.into()]);
    assert!(page.take_video_fullscreen_request().is_none());
    page.set_video_click_activation(true);
    page.execute_js(&["many.requestFullscreen().catch(()=>console.log('ambiguous'))".into()]);
    assert!(page.take_video_fullscreen_request().is_none());
    page.execute_js(&["if(document.fullscreenEnabled === true && 'onfullscreenchange' in document) panel.requestFullscreen().then(()=>console.log('entered'))".into()]);
    page.set_video_click_activation(false);
    let (id, true) = page.take_video_fullscreen_request().unwrap() else {
        panic!()
    };
    assert_eq!(page.video_source(id), Some("sample.webm"));
    for (surface, active) in [(id + 1, true), (id, true), (id, false)] {
        page.queue_video_update(VideoUpdate {
            id: surface,
            event: VideoEvent::Fullscreen(Some(active)),
            frames: Default::default(),
            position_ms: 0,
            duration_ms: 0,
        });
        page.run_timers_with_budget(5, 8);
        if surface != id {
            assert_eq!(page.js_console().join(" "), "inactive ambiguous");
        } else if active {
            assert!(page.js_console().join(" ").contains("change true true"));
            page.execute_js(&["document.exitFullscreen()".into()]);
            assert_eq!(page.take_video_fullscreen_request(), Some((id, false)));
        }
    }
    assert!(page.js_console().join(" ").contains("change true false"));
}

#[cfg(all(test, feature = "host"))]
#[test]
fn replacing_video_before_fullscreen_handoff_rejects_the_promise() {
    let mut page = WebView::new(280, 160);
    page.set_html_no_js(r#"<div id="player"><video src="sample.webm"></video></div>"#);
    page.enable_video_playback(true);
    page.set_video_click_activation(true);
    page.execute_js(&[r#"
        const panel=document.getElementById("player");
        panel.addEventListener("fullscreenerror",e=>console.log("error",e.target===panel));
        panel.requestFullscreen().catch(()=>console.log("cancelled",document.fullscreenElement===null));
        panel.innerHTML="<video src='other.webm'></video>";
    "#.into()]);
    page.set_video_click_activation(false);
    assert!(page.take_video_fullscreen_request().is_none());
    page.run_timers_with_budget(5, 8);
    let trace = page.js_console().join(" ");
    assert!(
        trace.contains("error true") && trace.contains("cancelled true"),
        "{trace}"
    );
}

#[cfg(all(test, feature = "host"))]
#[test]
fn fullscreen_enabled_follows_host_media_availability() {
    let mut page = WebView::new(280, 160);
    page.set_html_no_js("<video></video>");
    for enabled in [false, true, false] {
        page.enable_video_playback(enabled);
        page.execute_js(&["console.log(document.fullscreenEnabled)".into()]);
    }
    assert_eq!(page.js_console().join(" "), "false true false");
}
