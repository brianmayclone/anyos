// SPDX-License-Identifier: MIT
//! Commands move from the page to the native media player at a script
//! checkpoint. Replies and callbacks return on the JS worker.
mod formats;
pub mod source;
pub(super) mod fullscreen;
pub(super) mod tracks;
use super::{get_bridge, this_node_id, EventData, JsRuntime};
use crate::{dom::Dom, WebView};
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use libjs::{vm::native_promise, JsValue, Vm};

pub(super) fn install_states(window: &libjs::value::JsObject) {
    let media = window.get("HTMLMediaElement");
    let JsValue::Function(ctor) = &media else { return };
    let Some(proto) = ctor.borrow().prototype.clone() else { return };
    for name in ["HTMLVideoElement", "HTMLAudioElement"] {
        if let JsValue::Function(child) = window.get(name) {
            child.borrow_mut().object_proto = Some(media.clone());
        }
    }
    for (name, value) in [
        ("HAVE_NOTHING", 0.), ("HAVE_METADATA", 1.), ("HAVE_CURRENT_DATA", 2.),
        ("HAVE_FUTURE_DATA", 3.), ("HAVE_ENOUGH_DATA", 4.),
        ("NETWORK_EMPTY", 0.), ("NETWORK_IDLE", 1.), ("NETWORK_LOADING", 2.),
        ("NETWORK_NO_SOURCE", 3.),
    ] {
        media.set_property(name.into(), JsValue::Number(value));
        proto.borrow_mut().properties.insert(
            name.into(), libjs::value::Property::readonly(JsValue::Number(value)),
        );
    }
}

pub(super) fn install_volume(element: &mut libjs::value::JsObject, muted: bool) {
    use libjs::{value::Property, vm::accessor_fn};
    for (name, initial) in [("muted", JsValue::Bool(muted)), ("volume", JsValue::Number(1.))] {
        let mut prop = Property::accessor(
            Some(accessor_fn(name, false, volume_get)),
            Some(accessor_fn(name, true, volume_set)),
        );
        // Retain a data snapshot for native audio gain at the worker boundary.
        prop.value = initial;
        element.properties.insert(name.into(), prop);
    }
}

fn volume_get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    vm.current_this.get_property(&vm.current_property_name)
}

fn volume_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let input = args.first().unwrap_or(&JsValue::Undefined);
    let next = if name == "muted" {
        JsValue::Bool(input.to_boolean())
    } else {
        let level = input.to_number();
        if !level.is_finite() {
            vm.throw_native(vm.make_type_error("Volume must be finite"));
            return JsValue::Undefined;
        }
        if !(0.0..=1.0).contains(&level) {
            let error = vm.make_range_error("Volume outside [0,1]");
            error.set_property("name".into(), JsValue::String("IndexSizeError".into()));
            vm.throw_native(error);
            return JsValue::Undefined;
        }
        JsValue::Number(level)
    };
    if !vm.current_this.get_property(&name).strict_eq(&next) {
        vm.current_this.set_property(name.into(), next);
        let id = this_node_id(vm);
        if let Some(bridge) = get_bridge(vm) {
            let mut queue = bridge.media.borrow_mut();
            if queue.volume_events.len() < 256 {
                queue.volume_events.push_back(id);
            }
        }
    }
    JsValue::Undefined
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum SeekPhase { Requested, Replaced, Waiting, Decoding }

struct SeekTarget {
    ticket: u64,
    ms: u64,
    phase: SeekPhase,
}

#[derive(Default)]
pub(super) struct Queue {
    enabled: bool,
    pub(super) exception_proto: Option<JsValue>,
    activation_window_ms: Option<u32>,
    last_activation: Option<u32>,
    av1: Option<fn() -> bool>,
    // These are document resources even when video playback is disabled.
    blobs: BTreeMap<String, (alloc::rc::Rc<core::cell::RefCell<Vec<u8>>>, String)>,
    fullscreen: fullscreen::State,
    store: alloc::rc::Rc<core::cell::RefCell<source::Store>>,
    requests: Vec<(i64, bool)>,
    resets: Vec<i64>,
    seeks: BTreeMap<i64, SeekTarget>,
    next_ticket: u64,
    pub(super) volume_events: alloc::collections::VecDeque<i64>,
    pending: BTreeMap<i64, Vec<JsValue>>,
}

impl Queue {
    pub(super) fn blob(&self, url: &str) -> Option<Vec<u8>> {
        Some(self.blobs.get(url.split('#').next()?)?.0.borrow().clone())
    }

    /// Type and content of an object URL.
    pub(super) fn typed_blob(&self, url: &str) -> Option<(String, Vec<u8>)> {
        let (bytes, mime) = self.blobs.get(url)?;
        Some((mime.clone(), bytes.borrow().clone()))
    }

    /// Elements that a script created get their final ID when they join the
    /// document. From then on calls on them arrive with that one.
    pub(super) fn nodes_committed(&mut self, ids: &BTreeMap<i64, usize>) {
        let committed = |id: i64| ids.get(&id).map_or(id, |&real| real as i64);
        for (id, _) in &mut self.requests {
            *id = committed(*id);
        }
        for id in self.resets.iter_mut().chain(&mut self.volume_events) {
            *id = committed(*id);
        }
        self.seeks = core::mem::take(&mut self.seeks).into_iter().map(|(id, seek)| (committed(id), seek)).collect();
        self.pending = core::mem::take(&mut self.pending).into_iter().map(|(id, list)| (committed(id), list)).collect();
        self.store.borrow_mut().nodes_committed(committed);
    }

    pub(super) fn reset(&mut self) {
        self.last_activation = None;
        self.exception_proto = None;
        self.store = Default::default();
        self.blobs.clear();
        self.fullscreen = Default::default();
        self.requests.clear();
        self.resets.clear();
        self.seeks.clear();
        self.volume_events.clear();
        self.pending.clear();
    }

    pub(super) fn request_seek(&mut self, node: i64, seconds: f64) {
        if self.enabled && seconds.is_finite() && (self.seeks.len() < 128 || self.seeks.contains_key(&node)) {
            let ms = (seconds.max(0.) * 1000.) as u64;
            if !self.seeks.get(&node).is_some_and(|target| target.ms == ms) {
                let phase = match self.seeks.get(&node) {
                    Some(old) if old.phase != SeekPhase::Requested => SeekPhase::Replaced,
                    _ => SeekPhase::Requested,
                };
                self.next_ticket = self.next_ticket.wrapping_add(1);
                self.seeks.insert(node, SeekTarget { ticket: self.next_ticket, ms, phase });
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoEvent {
    Playing,
    Paused,
    TimeUpdate,
    LoopSeek,
    WaitingSeek(u64),
    SeekComplete { ticket: u64, paused: bool },
    SeekFailed(u64),
    Seeked { paused: bool },
    Ended,
    PlayDenied,
    Failed,
    Fullscreen(Option<bool>),
}

#[derive(Clone, Copy, Debug)]
pub struct VideoUpdate {
    pub id: usize,
    pub event: VideoEvent,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub frames: VideoFrames,
}

/// Decoder snapshots travel with each media event across the JS worker boundary.
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoFrames {
    pub width: u32,
    pub height: u32,
    pub displayed: u64,
    pub dropped: u64,
    /// Available timeline for a source still being appended to. None for
    /// media entirely held by the native decoder.
    pub growing_until_ms: Option<u64>,
}

impl VideoFrames {
    fn ready_state(self, position: u64, event: VideoEvent) -> u8 {
        if self.width == 0 || self.height == 0 || event == VideoEvent::Failed {
            return 0;
        }
        if self.displayed == 0 {
            return 1;
        }
        // The last picture remains available while the decoder refills.
        if event == VideoEvent::LoopSeek {
            return 2;
        }
        match self.growing_until_ms {
            Some(end) if end <= position => 2,
            Some(_) => 3,
            None => 4,
        }
    }

    fn apply(self, video: &JsValue) {
        for (key, value) in [
            ("__videoWidth", self.width as f64),
            ("__videoHeight", self.height as f64),
            ("__videoTotal", (self.displayed + self.dropped) as f64),
            ("__videoDropped", self.dropped as f64),
        ] {
            video.set_hidden_property(key.into(), JsValue::Number(value));
        }
    }
}

fn metric(vm: &Vm, key: &str) -> JsValue {
    match vm.current_this.get_property(key) {
        n @ JsValue::Number(_) => n,
        _ => JsValue::Number(0.),
    }
}

pub(super) fn width(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    metric(vm, "__videoWidth")
}

pub(super) fn height(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    metric(vm, "__videoHeight")
}

pub(super) fn current_src(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    match vm.current_this.get_property("__videoCurrentSrc") {
        selected @ JsValue::String(_) => selected,
        _ => JsValue::String(String::new().into()),
    }
}

pub(super) fn playback_quality(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let quality = JsValue::new_object();
    quality.set_property("creationTime".into(), super::performance::now(vm, &[]));
    quality.set_property("totalVideoFrames".into(), metric(vm, "__videoTotal"));
    quality.set_property("droppedVideoFrames".into(), metric(vm, "__videoDropped"));
    quality
}

fn play_denied(vm: &Vm, media: &Queue) -> JsValue {
    super::window::exception::create(vm, media.exception_proto.as_ref(), "NotAllowedError",
        "Audible playback requires a user gesture")
}

pub(super) fn play(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    let Some(queue) = get_bridge(vm).map(|b| b.media.clone()) else {
        return native_promise::promise_reject(vm, &[JsValue::String("InvalidStateError".into())]);
    };
    let guard = queue.borrow();
    if !guard.enabled
        || id == -9999
        || guard.requests.len() >= 128
        || vm.current_this.get_property("tagName").to_js_string() != "VIDEO"
    {
        return native_promise::promise_reject(vm, &[JsValue::String("NotSupportedError".into())]);
    }
    if let Some(window_ms) = guard.activation_window_ms {
        let active = guard.last_activation.is_some_and(|t|
            anyos_std::sys::uptime_ms().wrapping_sub(t) < window_ms);
        if !active && !vm.current_this.get_property("muted").to_boolean()
            && vm.current_this.get_property("volume").to_number() != 0.
        {
            let error = play_denied(vm, &guard);
            drop(guard);
            return native_promise::promise_reject(vm, &[error]);
        }
    }
    drop(guard);
    if !source::request_play(vm, id) {
        let error = vm.make_error("Too many pending media events");
        error.set_property("name".into(), JsValue::String("QuotaExceededError".into()));
        return native_promise::promise_reject(vm, &[error]);
    }
    let mut queue = queue.borrow_mut();
    let promise = native_promise::make_pending_promise(vm);
    queue.pending.entry(id).or_default().push(promise.clone());
    queue.requests.push((id, true));
    promise
}

/// Retire the previous decoder when script explicitly removes all sources.
/// Selection with a src or a source child remains demand-driven by play().
pub(super) fn load(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    let video = vm.current_this.clone();
    if id == -9999 || video.get_property("tagName").to_js_string() != "VIDEO"
        || !matches!(super::live_attribute(vm, id, "src"), JsValue::Null)
        || super::element::find_first_descendant_matching(vm, id, "source").is_some()
    {
        return JsValue::Undefined;
    }
    let network = video.get_property("networkState").to_number() as u8;
    let moved = video.get_property("currentTime").to_number() != 0.;
    source::attach(vm, "");
    video.set_property("currentTime".into(), JsValue::Number(0.));
    video.set_property("error".into(), JsValue::Null);
    video.set_property("paused".into(), JsValue::Bool(true));
    video.set_property("seeking".into(), JsValue::Bool(false));
    video.set_property("networkState".into(), JsValue::Number(3.));
    let Some(bridge) = get_bridge(vm) else { return JsValue::Undefined };
    let pending = {
        let mut queue = bridge.media.borrow_mut();
        queue.requests.retain(|(node, _)| *node != id);
        queue.seeks.remove(&id);
        if queue.enabled && queue.resets.len() < 128 && !queue.resets.contains(&id) {
            queue.resets.push(id);
        }
        queue.pending.remove(&id).unwrap_or_default()
    };
    for promise in pending {
        let error = vm.make_error("The play request was interrupted by a new load request");
        error.set_property("name".into(), JsValue::String("AbortError".into()));
        native_promise::settle_host_promise(vm, &promise, Err(error));
    }
    vm.enqueue_microtask(
        libjs::vm::native_fn("emptyVideo", empty_video),
        alloc::vec![video, JsValue::Number(network as f64), JsValue::Bool(moved)],
    );
    JsValue::Undefined
}

fn empty_video(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [video, JsValue::Number(network), JsValue::Bool(moved)] = args else {
        return JsValue::Undefined;
    };
    let saved = core::mem::replace(&mut vm.current_this, video.clone());
    let key = super::event_listener_node_key(this_node_id(vm));
    if video.get_property("networkState").to_number() == 3. {
        video.set_property("networkState".into(), JsValue::Number(0.));
    }
    for (name, send) in [
        ("abort", matches!(*network as u8, 1 | 2)),
        ("emptied", *network != 0.),
        ("timeupdate", *moved),
    ] {
        if send {
            let evt = super::build_event_object(vm, name, &EventData::None, video.clone(), false, false);
            super::element::dispatch_synthetic_event(vm, key, name, Some(evt));
        }
    }
    vm.current_this = saved;
    JsValue::Undefined
}

pub(super) fn pause(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    if source::request_pause(vm, id) {
        return JsValue::Undefined;
    }
    if let Some(bridge) = get_bridge(vm) {
        let mut queue = bridge.media.borrow_mut();
        if queue.enabled && id != -9999 && queue.requests.len() < 128 {
            queue.requests.push((id, false));
        }
    }
    JsValue::Undefined
}

pub(super) fn can_play_type(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mime = args.first().map(JsValue::to_js_string).unwrap_or_default();
    let answer = get_bridge(vm).map_or("", |bridge| {
        let queue = bridge.media.borrow();
        if queue.enabled { formats::can_play_type(&mime, queue.av1) } else { "" }
    });
    JsValue::String(answer.into())
}

pub(super) fn register_blob(vm: &mut Vm, blob: &JsValue, url: &str) -> bool {
    let Some(bytes) = super::window::blob_data(blob) else { return false };
    let mime = blob.get_property("type").to_js_string();
    let Some(bridge) = get_bridge(vm) else { return false };
    let mut queue = bridge.media.borrow_mut();
    let used: usize = queue.blobs.values().map(|(data, _)| data.borrow().len()).sum();
    if queue.blobs.len() >= 1024 || used.saturating_add(bytes.borrow().len()) > 64 << 20 {
        drop(queue);
        let error = vm.make_type_error("Document object URL limit exceeded");
        vm.throw_native(error);
    } else {
        queue.blobs.insert(url.into(), (bytes, mime));
    }
    true
}

pub(super) fn revoke_blob(vm: &mut Vm, url: &str) {
    if let Some(bridge) = get_bridge(vm) {
        bridge.media.borrow_mut().blobs.remove(url);
    }
}

impl JsRuntime {
    /// The file a link with a `download` attribute at `node` asks for.
    pub(crate) fn link_download(&self, dom: &crate::dom::Dom, node: usize) -> Option<super::Download> {
        let name = String::from(dom.attr(node, "download")?);
        Some(super::Download { name, data: self.media.borrow().blob(dom.attr(node, "href")?) })
    }

    pub(super) fn has_image_blob(&self, url: &str) -> bool {
        self.media.borrow().blobs.contains_key(url.split('#').next().unwrap_or(url))
    }

    /// Resolve within the creating document only. No fallback to a network URL.
    pub fn image_blob(&self, url: &str) -> Option<(Vec<u8>, bool)> {
        let queue = self.media.borrow();
        let (bytes, mime) = queue.blobs.get(url.split('#').next()?)?;
        let copy = bytes.borrow().clone();
        let svg = matches!(mime.split(';').next().unwrap_or("").trim(), "image/svg+xml" | "image/svg");
        Some((copy, svg))
    }
}

impl WebView {
    /// Optional AV1 capability checked only for matching codec strings.
    pub fn set_av1_decoder_probe(&mut self, probe: fn() -> bool) {
        self.js_runtime.media.borrow_mut().av1 = Some(probe);
    }

    /// Require a recent host click before JS can enqueue audible playback.
    /// The embedding application must still enforce its policy at output.
    pub fn require_video_activation(&mut self, window_ms: u32) {
        self.js_runtime.media.borrow_mut().activation_window_ms = Some(window_ms);
    }

    pub fn enable_video_playback(&mut self, enabled: bool) {
        self.js_runtime.media.borrow_mut().enabled = enabled;
    }

    /// Record the selected URL before the request can redirect. The IDL
    /// value stays associated with this selection if the document URL changes.
    pub fn select_video_source(&mut self, id: usize, url: String) {
        if let Some(video) = self.js_runtime.element_wrappers.get(&(id as i64)) {
            video.set_hidden_property("__videoCurrentSrc".into(), JsValue::String(url.into()));
        }
    }

    /// Sample at a completed script checkpoint. A timer may reach EOF while
    /// the DOM is temporarily held by the script worker.
    pub fn video_loops(&self, id: usize) -> bool {
        self.dom().is_some_and(|dom| dom.nodes.get(id).is_some()
            && dom.tag(id) == Some(crate::dom::Tag::Video) && dom.attr(id, "loop").is_some())
    }

    pub fn video_muted(&self, id: usize) -> bool {
        self.video_volume(id) == 0.
    }

    /// Read only from a completed script checkpoint, with the DOM attached.
    pub fn video_volume(&self, id: usize) -> f64 {
        if let Some(video) = self.js_runtime.element_wrappers.get(&(id as i64)) {
            if video.get_property("muted").to_boolean() {
                return 0.;
            }
            let level = video.get_property("volume").to_number();
            return if level.is_finite() { level.clamp(0., 1.) } else { 0. };
        }
        if self.dom().is_some_and(|d| d.nodes.get(id).is_some() && d.attr(id, "muted").is_none()) {
            1.
        } else {
            0.
        }
    }

    pub fn take_video_resets(&mut self) -> Vec<usize> {
        let ids = core::mem::take(&mut self.js_runtime.media.borrow_mut().resets);
        let nodes: Vec<_> = ids.into_iter()
            .filter_map(|key| self.js_runtime.resolve_style_node(key)).collect();
        if !nodes.is_empty() {
            // The decoder may have reported progress while JS owned the DOM.
            self.js_runtime.video_events.retain(|update| {
                matches!(update.event, VideoEvent::Fullscreen(_)) || !nodes.contains(&update.id)
            });
        }
        nodes
    }

    pub fn take_video_commands(&mut self) -> Vec<(usize, bool)> {
        let requests = core::mem::take(&mut self.js_runtime.media.borrow_mut().requests);
        let mut commands = Vec::new();
        for (key, play) in requests {
            if let Some(id) = self.js_runtime.resolve_style_node(key) {
                commands.push((id, play));
            } else {
                let pending = self.js_runtime.take_play_promises(key);
                self.js_runtime.settle_video(pending, VideoEvent::Failed);
            }
        }
        commands
    }

    /// Coalesce repeated timeline writes made during one script turn.
    pub fn take_video_seek(&mut self, id: usize) -> Option<u64> {
        self.take_video_seek_before(id, None)
    }

    /// Keep a newer target queued until all of its tracks can decode it.
    /// A later timeline write supersedes it, including a backward seek.
    pub fn take_video_seek_before(&mut self, id: usize, end: Option<u64>) -> Option<u64> {
        // Legacy decoders reply with an untagged Seeked event.
        let (ticket, ms) = self.begin_video_seek(id, end)?;
        self.js_runtime.media.borrow_mut().seeks.retain(|_, s| s.ticket != ticket);
        Some(ms)
    }

    /// The ticket distinguishes two seeks to the same millisecond across a
    /// worker boundary. Only its corresponding decoder reply may complete it.
    pub fn begin_video_seek(&mut self, id: usize, end: Option<u64>) -> Option<(u64, u64)> {
        let runtime = &self.js_runtime;
        let mut media = runtime.media.borrow_mut();
        let key = media.seeks.keys().copied()
            .find(|&node| runtime.resolve_style_node(node) == Some(id))?;
        let target = media.seeks.get_mut(&key)?;
        if target.phase == SeekPhase::Decoding {
            return None;
        }
        if end.is_some_and(|limit| target.ms >= limit) {
            if target.phase != SeekPhase::Waiting {
                target.phase = SeekPhase::Waiting;
                let (ticket, position_ms) = (target.ticket, target.ms);
                drop(media);
                self.queue_video_update(VideoUpdate {
                    id, event: VideoEvent::WaitingSeek(ticket), position_ms,
                    duration_ms: 0, frames: VideoFrames::default(),
                });
            }
            return None;
        }
        target.phase = SeekPhase::Decoding;
        Some((target.ticket, target.ms))
    }

    pub fn video_seek_waiting(&self, id: usize) -> bool {
        self.js_runtime.waiting_seek(id).is_some()
    }

    pub fn queue_video_update(&mut self, update: VideoUpdate) {
        if self.dom_val.is_some() {
            self.js_runtime.video_events.push_back(update);
        } else if self.layout_root.is_some() {
            self.detached_video_events.push(update);
        }
    }
}

impl JsRuntime {
    fn take_play_promises(&self, key: i64) -> Vec<JsValue> {
        self.media.borrow_mut().pending.remove(&key).unwrap_or_default()
    }

    fn settle_video(&mut self, promises: Vec<JsValue>, event: VideoEvent) {
        for promise in promises {
            let result = match event {
                VideoEvent::Playing => Ok(JsValue::Undefined),
                VideoEvent::PlayDenied => Err(play_denied(self.engine.vm(), &self.media.borrow())),
                VideoEvent::Failed => Err(JsValue::String("NotSupportedError".into())),
                _ => Err(JsValue::String("AbortError".into())),
            };
            native_promise::settle_host_promise(self.engine.vm(), &promise, result);
        }
    }

    fn waiting_seek(&self, id: usize) -> Option<u64> {
        self.media.borrow().seeks.iter().find_map(|(&node, target)| {
            (target.phase == SeekPhase::Waiting && self.resolve_style_node(node) == Some(id)).then_some(target.ticket)
        })
    }

    pub(super) fn dispatch_video_update(&mut self, dom: &Dom, update: VideoUpdate) {
        let id = update.id;
        let event = update.event;
        if let VideoEvent::Fullscreen(active) = event {
            self.fullscreen_reply(dom, id, active);
            return;
        }
        // An earlier callback in this worker turn may have unloaded the video.
        if self.media.borrow().resets.iter().any(|&key| self.resolve_style_node(key) == Some(id)) {
            return;
        }
        // Keep ownership through decoder preroll. A callback may replace a
        // target while an older completion is still in the worker mailbox.
        let (event, pending_seek) = {
            let mut media = self.media.borrow_mut();
            let key = media.seeks.keys().copied().find(|&key| self.resolve_style_node(key) == Some(id));
            match event {
                VideoEvent::Failed => {
                    if let Some(key) = key { media.seeks.remove(&key); }
                    (event, false)
                }
                VideoEvent::SeekComplete { ticket, .. } | VideoEvent::SeekFailed(ticket) => {
                    let Some(key) = key else { return };
                    let target = &media.seeks[&key];
                    if target.ticket != ticket || target.phase != SeekPhase::Decoding {
                        return;
                    }
                    media.seeks.remove(&key);
                    if let VideoEvent::SeekComplete { paused, .. } = event {
                        (VideoEvent::Seeked { paused }, false)
                    } else {
                        (VideoEvent::Failed, false)
                    }
                }
                _ => (event, key.is_some_and(|k| media.seeks[&k].phase != SeekPhase::Requested)),
            }
        };
        if let VideoEvent::WaitingSeek(ticket) = event {
            let waiting = self.waiting_seek(id);
            // A new timeline write may supersede this task before dispatch.
            if waiting == Some(ticket) {
                if let Some(video) = self.element_wrappers.get(&(id as i64)) {
                    let playing = !video.get_property("paused").to_boolean();
                    video.set_property("seeking".into(), JsValue::Bool(true));
                    video.set_property("ended".into(), JsValue::Bool(false));
                    video.set_property("readyState".into(), JsValue::Number(1.));
                    self.dispatch_event(dom, id, "seeking", &EventData::None);
                    if playing && self.waiting_seek(id) == waiting {
                        self.dispatch_event(dom, id, "waiting", &EventData::None);
                    }
                }
            }
            return;
        }
        // Old decoder snapshots can arrive after a detached worker has
        // requested more media. They must not move the HLS load position.
        if pending_seek && matches!(event, VideoEvent::Playing | VideoEvent::TimeUpdate | VideoEvent::Seeked { .. }
            | VideoEvent::Ended | VideoEvent::LoopSeek) {
            return;
        }
        // Snapshot before invoking page code. A playing listener can start
        // another playback whose promise belongs to a later decoder update.
        let mut pending = Vec::new();
        let resumed = matches!(event, VideoEvent::Seeked { paused: false })
            && update.frames.ready_state(update.position_ms, event) >= 3;
        if resumed || !matches!(event, VideoEvent::TimeUpdate | VideoEvent::LoopSeek | VideoEvent::Seeked { .. }) {
            let keys: Vec<_> = self
                .media
                .borrow()
                .pending
                .keys()
                .copied()
                .filter(|&key| self.resolve_style_node(key) == Some(id))
                .collect();
            for key in keys {
                pending.extend(self.take_play_promises(key));
            }
        }
        if dom.nodes.get(id).is_none() || dom.tag(id) != Some(crate::dom::Tag::Video) {
            self.settle_video(pending, VideoEvent::Failed);
            return;
        }
        if event == VideoEvent::PlayDenied {
            // The UI can still deny output if the gesture expired or the
            // page unmuted before this command reached the host. This is
            // not a decoder failure. Do not clear the source or seek state.
            if !pending.is_empty() {
                if let Some(video) = self.element_wrappers.get(&(id as i64)) {
                    video.set_property("paused".into(), JsValue::Bool(true));
                }
                self.settle_video(pending, event);
            }
            return;
        }
        let preserve_seek = pending_seek;
        let ready = if preserve_seek { 1 } else { update.frames.ready_state(update.position_ms, event) };
        let mut previous = 0;
        let mut was_paused = true;
        let mut loop_ready = false;
        if let Some(video) = self.element_wrappers.get(&(id as i64)) {
            loop_ready = matches!(event, VideoEvent::Seeked { .. }) && ready >= 3
                && video.get_property("seeking").to_boolean();
            was_paused = !matches!(video.get_property("paused"), JsValue::Bool(false));
            previous = video.get_property("readyState").to_number() as u8;
            update.frames.apply(video);
            // A pause command can arrive before any decoder exists. In
            // that case there is no duration or playable frame to expose.
            let duration = if ready > 0 && update.duration_ms > 0 {
                update.duration_ms as f64 / 1000.
            } else if ready > 0 && previous > 0 {
                // An unindexed MSE stream has no duration in the decoder.
                video.get_property("duration").to_number()
            } else {
                f64::NAN
            };
            video.set_property("duration".into(), JsValue::Number(duration));
            if !preserve_seek {
                // A late decoder tick can pass the end while the final frame
                // is still on screen. Only Ended completes playback.
                let position = update.position_ms as f64 / 1000.;
                let time = if duration.is_finite() && duration >= 0. {
                    position.min(duration)
                } else {
                    position
                };
                video.set_property("currentTime".into(), JsValue::Number(time));
            }
            video.set_property(
                "paused".into(),
                JsValue::Bool(!matches!(
                    event,
                    VideoEvent::Playing | VideoEvent::TimeUpdate | VideoEvent::LoopSeek | VideoEvent::Seeked { paused: false }
                )),
            );
            if matches!(event, VideoEvent::LoopSeek | VideoEvent::Seeked { .. } | VideoEvent::Failed | VideoEvent::Ended) {
                video.set_property("seeking".into(), JsValue::Bool(event == VideoEvent::LoopSeek));
            }
            video.set_property("ended".into(), JsValue::Bool(event == VideoEvent::Ended));
            video.set_property("readyState".into(), JsValue::Number(ready as f64));
            if ready > 0 {
                let network = if update.frames.growing_until_ms.is_some() { 2. } else { 1. };
                video.set_property("networkState".into(), JsValue::Number(network));
            }
        }
        for (threshold, name) in [(1, "loadedmetadata"), (2, "loadeddata"), (3, "canplay")] {
            if previous < threshold && ready >= threshold && !(threshold == 3 && loop_ready) {
                self.dispatch_event(dom, id, name, &EventData::None);
            }
        }
        // Starting and resuming playback clear paused. A decoder that
        // becomes ready again after buffering only emits playing.
        if event == VideoEvent::Playing && was_paused {
            self.dispatch_event(dom, id, "play", &EventData::None);
        }
        let name = match event {
            VideoEvent::Playing => "playing",
            VideoEvent::Paused => "pause",
            VideoEvent::TimeUpdate => "timeupdate",
            VideoEvent::LoopSeek => "seeking",
            VideoEvent::Seeked { .. } => {
                self.dispatch_event(dom, id, "timeupdate", &EventData::None);
                "seeked"
            }
            VideoEvent::Ended => "ended",
            VideoEvent::Failed => "error",
            VideoEvent::PlayDenied | VideoEvent::Fullscreen(_) | VideoEvent::WaitingSeek(_) | VideoEvent::SeekFailed(_) | VideoEvent::SeekComplete { .. } => return,
        };
        self.dispatch_event(dom, id, name, &EventData::None);
        if loop_ready {
            self.dispatch_event(dom, id, "canplay", &EventData::None);
            if matches!(event, VideoEvent::Seeked { paused: false }) {
                self.dispatch_event(dom, id, "playing", &EventData::None);
            }
        }
        self.settle_video(pending, if resumed { VideoEvent::Playing } else { event });
    }
}

#[cfg(all(test, feature = "host"))]
mod position_tests;

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    #[test]
    fn media_states_are_available_on_elements_and_constructors() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js("<main>Media</main>");
        page.execute_js(&[r#"
            const v=document.createElement('video');
            const keys='HAVE_NOTHING HAVE_METADATA HAVE_CURRENT_DATA HAVE_FUTURE_DATA HAVE_ENOUGH_DATA NETWORK_EMPTY NETWORK_IDLE NETWORK_LOADING NETWORK_NO_SOURCE'.split(' ');
            console.log(keys.map(k=>[v[k],HTMLMediaElement[k],HTMLVideoElement[k],HTMLAudioElement[k]].join('')).join(','));
            console.log(v.readyState===v.HAVE_NOTHING,v.networkState===v.NETWORK_EMPTY,Number.isNaN(v.duration),v.ended,v.seeking,v.paused,v.currentSrc==='');
        "#.into()]);
        let log = page.js_console().join(" ");
        assert_eq!(log, "0000,1111,2222,3333,4444,0000,1111,2222,3333 true true true false false true true");
    }

    #[test]
    fn denied_audible_play_rejects_before_media_events_and_can_retry_on_click() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.require_video_activation(5000);
        page.execute_js(&[r#"
            const v=document.querySelector('video'), m=new MediaSource();
            for(const name of ["play","waiting","loadstart","error"])v.addEventListener(name,()=>console.log(name));
            v.src=URL.createObjectURL(m);
            const Original=window.DOMException;
            window.DOMException=function Fake(){};
            v.play().catch(e=>console.log(e instanceof Original,e instanceof window.DOMException,e.name,e.code,v.paused,v.error===null));
            console.log("sync",v.paused);
        "#.into()]);
        page.run_timers_with_budget(5, 8);
        assert!(page.take_video_commands().is_empty());
        assert_eq!(page.js_console().join(" "), "sync true true false NotAllowedError 0 true true loadstart");
        page.set_video_click_activation(true);
        page.set_video_click_activation(false);
        page.execute_js(&["v.play()".into()]);
        assert_eq!(page.take_video_commands().len(), 1);
    }

    #[test]
    fn muted_play_can_be_denied_after_unmute_without_a_decoder_error() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js("<video muted src='clip.mp4'></video>");
        page.enable_video_playback(true);
        page.require_video_activation(5000);
        page.execute_js(&[r#"
            const v=document.querySelector('video');
            v.addEventListener('error',()=>console.log('unexpected'));
            v.play().catch(e=>console.log(e.name,v.error===null,v.paused));
            v.muted=false;
        "#.into()]);
        let id = page.take_video_commands()[0].0;
        assert!(!page.video_muted(id));
        page.queue_video_update(VideoUpdate {
            id, event: VideoEvent::PlayDenied, position_ms: 0, duration_ms: 0,
            frames: VideoFrames::default(),
        });
        page.run_timers_with_budget(5, 8);
        assert_eq!(page.js_console().join(" "), "NotAllowedError true true");
    }

    #[test]
    fn current_src_tracks_the_selected_source_across_history_and_revocation() {
        let mut page = WebView::new_headless(300, 180);
        page.set_url("https://example.test/section/list");
        page.set_html_no_js("<video><source src='/clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            const v=document.querySelector('video'), t=[v.currentSrc===''];
            v.setAttribute('currentSrc','fake');
            t.push(v.currentSrc==='');
            v.play();
        "#.into()]);
        let id = page.take_video_commands()[0].0;
        page.select_video_source(id, "https://example.test/clip.webm".into());
        page.execute_js(&[r#"
            history.pushState(null,'','/new/page');
            t.push(v.currentSrc==='https://example.test/clip.webm');
            const m=new MediaSource(), u=URL.createObjectURL(m);
            m.addEventListener('sourceopen',()=>{
                URL.revokeObjectURL(u);
                v.currentSrc='fake';
                t.push(v.currentSrc===u);
                console.log(t.join(','));
            });
            v.src=u;
        "#.into()]);
        page.run_timers_with_budget(5, 8);
        assert_eq!(page.js_console().join(" "), "true,true,true,true");
    }

    #[test]
    fn volume_change_is_queued_only_on_real_transitions() {
        let mut page = WebView::new(300, 180);
        page.set_html_no_js("<video muted></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(r#"
            var v = document.querySelector("video"), count = 0;
            v.addEventListener("volumechange", () => { count++; });
            v.muted = true;
            v.volume = 1;
            v.muted = false;
            v.volume -= 0.25;
            v.volume = 0.75;
            try { v.volume = 1.1; } catch (e) { console.log(e.name); }
            console.log("before", count, v.volume, v.muted);
        "#)]);
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        page.execute_js(&[String::from("console.log('after',count)")]);
        assert_eq!(page.js_console().join(" "), "IndexSizeError before 0 0.75 false after 2");
    }

    #[test]
    fn video_volume_tracks_initial_mute_and_script_changes() {
        let mut page = WebView::new(256, 200);
        page.set_html_no_js("<video muted src='clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from("var v=document.querySelector('video'); v.pause()")]);
        let id = page.take_video_commands()[0].0;
        assert!(page.video_muted(id));
        page.execute_js(&[String::from("v.muted=false; v.volume=0.5")]);
        assert_eq!(page.video_volume(id), 0.5);
        page.execute_js(&[String::from("v.muted=true")]);
        assert!(page.video_muted(id));
        page.execute_js(&[String::from("v.muted=false")]);
        assert_eq!(page.video_volume(id), 0.5);
    }

    #[test]
    fn loop_is_a_live_boolean_media_attribute() {
        let mut page = WebView::new(256, 200);
        page.set_html_no_js("<video loop='false' src='clip.webm'></video><audio></audio>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(r#"
            var v = document.querySelector("video"), a = document.querySelector("audio");
            console.log(v.loop, a.loop);
            v.loop = false;
            a.loop = true;
            console.log(v.hasAttribute("loop"), a.getAttribute("loop") === "");
            v.setAttribute("loop", "false");
            a.removeAttribute("loop");
            console.log(v.loop, a.loop);
            v.play();
        "#)]);
        assert_eq!(page.js_console().join(" "), "true false false true true false");
        let id = page.take_video_commands()[0].0;
        assert!(page.video_loops(id));
        page.execute_js(&[String::from("v.loop=false")]);
        assert!(!page.video_loops(id));
    }

    #[test]
    fn loop_rewind_keeps_playing_through_worker_transfer() {
        let mut page = WebView::new(256, 200);
        page.set_html_no_js("<video loop src='clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(r#"
            var v = document.querySelector("video");
            v.addEventListener("canplay", () => console.log("ready"));
            v.addEventListener("playing", () => console.log("playing"));
            v.addEventListener("seeking", () => console.log("seek", v.currentTime, v.seeking, v.ended, v.paused));
            v.addEventListener("seeked", () => console.log("done", v.seeking, v.ended, v.paused));
            v.addEventListener("ended", () => console.log("ended"));
            v.addEventListener("pause", () => console.log("paused"));
            v.play();
        "#)]);
        let id = page.take_video_commands()[0].0;
        for (event, position_ms) in [(VideoEvent::Playing, 980), (VideoEvent::LoopSeek, 0),
            (VideoEvent::Seeked { paused: false }, 0)] {
            page.queue_video_update(VideoUpdate {
                id, event, position_ms, duration_ms: 1000,
                frames: VideoFrames { width: 320, height: 180, displayed: 1, ..VideoFrames::default() },
            });
            let mut worker = page.take_js_execution_state().unwrap();
            worker.run_timers_with_budget(5, 8);
            page.finish_js_execution_state(worker);
        }
        assert_eq!(page.js_console().join(" "), "ready playing seek 0 true false false done false false false ready playing");
        assert_eq!(page.take_video_seek(id), None);
    }

    #[test]
    fn play_event_precedes_playing_only_on_a_paused_transition() {
        let mut page = WebView::new(256, 200);
        page.set_html_no_js("<video src='clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(r#"
            var v = document.querySelector("video");
            v.addEventListener("play", () => console.log("play", v.paused));
            v.addEventListener("playing", () => console.log("playing"));
            v.addEventListener("pause", () => console.log("pause", v.paused));
            v.play();
        "#)]);
        let id = page.take_video_commands()[0].0;
        for event in [VideoEvent::Playing, VideoEvent::Playing, VideoEvent::Paused, VideoEvent::Playing] {
            page.queue_video_update(VideoUpdate {
                id, event, position_ms: 20, duration_ms: 6000, frames: VideoFrames::default(),
            });
            let mut worker = page.take_js_execution_state().unwrap();
            worker.run_timers_with_budget(5, 8);
            page.finish_js_execution_state(worker);
        }
        assert_eq!(page.js_console().join(" "), "play false playing playing pause true play false playing");
    }

    #[test]
    fn inline_button_seek_uses_the_current_video_time() {
        let mut page = WebView::new(500, 300);
        page.set_html_no_js(r#"<video src="clip.webm"></video>
            <button onclick="getMovie().currentTime+=10">skip</button>"#);
        page.enable_video_playback(true);
        page.enable_html_clicks("");
        page.execute_js(&[String::from(r#"
            document.movie = document.querySelector("video");
            function getMovie(){ return document.movie; }
            getMovie().play();
        "#)]);
        let id = page.take_video_commands()[0].0;
        page.queue_video_update(VideoUpdate {
            id, event: VideoEvent::Playing, position_ms: 5000, duration_ms: 60000,
            frames: VideoFrames::default(),
        });
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        let dom = page.dom().unwrap();
        let button = (0..dom.nodes.len()).find(|&n| dom.attr(n, "onclick").is_some()).unwrap();
        page.dispatch_click(Some(button), 2, 2, 0);
        let (ticket15000, ms) = page.begin_video_seek(id, None).unwrap();
        assert_eq!(ms, 15000);
        page.execute_js(&[String::from(r#"
            getMovie().addEventListener("timeupdate", () => console.log("update", getMovie().currentTime));
            getMovie().addEventListener("seeked", () => console.log("seeked", getMovie().currentTime));
        "#)]);
        for (event, position_ms) in [
            (VideoEvent::SeekComplete { ticket: ticket15000, paused: false }, 15000),
            (VideoEvent::TimeUpdate, 15500),
        ] {
            page.queue_video_update(VideoUpdate {
                id, event, position_ms, duration_ms: 60000, frames: VideoFrames::default(),
            });
            let mut worker = page.take_js_execution_state().unwrap();
            worker.run_timers_with_budget(5, 8);
            page.finish_js_execution_state(worker);
        }
        assert_eq!(page.js_console().join(" "), "update 15 seeked 15 update 15.5");
        assert_eq!(page.take_video_seek(id), None);
    }

    #[test]
    fn unbuffered_seek_does_not_jump_back_on_an_old_decoder_tick() {
        let mut page = WebView::new_headless(256, 200);
        page.set_html_no_js("<video src='clip.mp4'></video>");
        page.enable_video_playback(true);
        page.execute_js(&["var v=document.querySelector('video'); v.pause()".into()]);
        let id = page.take_video_commands()[0].0;
        let update = |event, position_ms| VideoUpdate {
            id, event, position_ms, duration_ms: 60000,
            frames: VideoFrames { width: 320, height: 180, displayed: 1,
                growing_until_ms: Some(8000), ..Default::default() },
        };
        page.queue_video_update(update(VideoEvent::Playing, 2000));
        page.run_timers_with_budget(5, 8);
        page.execute_js(&[r#"
            for (const name of ["seeking","waiting","seeked"])
                v.addEventListener(name, () => console.log(name,v.currentTime,v.seeking,v.paused));
            v.currentTime=32;
        "#.into()]);
        for ms in [2200, 2500] {
            page.queue_video_update(update(VideoEvent::TimeUpdate, ms));
            assert_eq!(page.take_video_seek_before(id, Some(7550)), None);
            page.run_timers_with_budget(5, 8);
        }
        page.execute_js(&["console.log('position', v.currentTime, v.readyState)".into()]);
        assert_eq!(page.js_console().join(" "), "seeking 32 true false waiting 32 true false position 32 1");
        page.execute_js(&["v.currentTime=4".into()]);
        let (ticket4000, ms) = page.begin_video_seek(id, Some(7550)).unwrap();
        assert_eq!(ms, 4000);
        page.queue_video_update(update(VideoEvent::SeekComplete { ticket: ticket4000, paused: false }, 4000));
        page.run_timers_with_budget(5, 8);
        assert!(page.js_console().join(" ").ends_with("seeked 4 false false"));
    }

    #[test]
    fn paused_unbuffered_seek_supersedes_stale_events_and_cancels_on_failure() {
        let mut page = WebView::new_headless(256, 200);
        page.set_html_no_js("<video src='clip.mp4'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            var v=document.querySelector('video');
            v.pause();
            v.addEventListener("seeking", () => console.log("seek",v.currentTime,v.paused));
            v.addEventListener("waiting", () => console.log("waiting"));
            v.currentTime=16;
        "#.into()]);
        let id = page.take_video_commands()[0].0;
        assert_eq!(page.take_video_seek_before(id, Some(8000)), None);
        page.execute_js(&["v.currentTime=25".into()]);
        assert_eq!(page.take_video_seek_before(id, Some(8000)), None);
        page.run_timers_with_budget(5, 8);
        assert!(page.video_seek_waiting(id));
        assert_eq!(page.js_console().join(" "), "seek 25 true");
        page.queue_video_update(VideoUpdate {
            id, event: VideoEvent::Failed, position_ms: 0, duration_ms: 0,
            frames: VideoFrames::default(),
        });
        page.run_timers_with_budget(5, 8);
        assert!(!page.video_seek_waiting(id));
        assert_eq!(page.take_video_seek(id), None);
        page.execute_js(&["console.log(v.seeking,v.paused,v.readyState)".into()]);
        assert!(page.js_console().join(" ").ends_with("false true 0"));
    }

    #[test]
    fn pending_play_survives_old_frames_and_a_replaced_seek_during_preroll() {
        let mut page = WebView::new_headless(256, 200);
        page.set_html_no_js("<video src='clip.mp4'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            var v=document.querySelector('video');
            v.pause();
            v.addEventListener("seeked", () => console.log("seeked",v.currentTime,v.paused));
            v.currentTime=16;
        "#.into()]);
        let id = page.take_video_commands()[0].0;
        assert_eq!(page.take_video_seek_before(id, Some(8000)), None);
        page.run_timers_with_budget(5, 8);
        page.execute_js(&["v.play().then(()=>console.log('resumed'))".into()]);
        assert_eq!(page.take_video_commands(), [(id, true)]);
        let (ticket16000, ms) = page.begin_video_seek(id, Some(20000)).unwrap();
        assert_eq!(ms, 16000);
        page.execute_js(&["v.currentTime=5; v.currentTime=16".into()]);
        let (replacement, _) = page.begin_video_seek(id, Some(20000)).unwrap();
        assert_ne!(replacement, ticket16000);
        page.execute_js(&["v.currentTime=5".into()]);
        let update = |event, position_ms| VideoUpdate {
            id, event, position_ms, duration_ms: 60000,
            frames: VideoFrames { width: 320, height: 180, displayed: 1,
                growing_until_ms: Some(20000), ..Default::default() },
        };
        page.queue_video_update(update(VideoEvent::TimeUpdate, 2500));
        page.run_timers_with_budget(5, 8);
        let (ticket5000, ms) = page.begin_video_seek(id, Some(20000)).unwrap();
        assert_eq!(ms, 5000);
        page.queue_video_update(update(VideoEvent::SeekComplete { ticket: ticket16000, paused: false }, 16000));
        page.queue_video_update(update(VideoEvent::SeekFailed(ticket16000), 16000));
        page.queue_video_update(update(VideoEvent::Playing, 16000));
        page.queue_video_update(update(VideoEvent::TimeUpdate, 16500));
        page.run_timers_with_budget(5, 8);
        page.execute_js(&["console.log('target',v.currentTime,v.seeking)".into()]);
        assert_eq!(page.js_console().join(" "), "target 5 true");
        page.queue_video_update(update(VideoEvent::SeekComplete { ticket: ticket5000, paused: false }, 5000));
        page.run_timers_with_budget(5, 8);
        assert_eq!(page.js_console().join(" "), "target 5 true seeked 5 false resumed");
    }

    #[test]
    fn growing_seek_waits_for_both_tracks_and_can_be_superseded() {
        let mut page = WebView::new_headless(256, 200);
        page.set_html_no_js("<video src='clip.mp4'></video>");
        page.enable_video_playback(true);
        page.execute_js(&["var v=document.querySelector('video'); v.pause(); v.currentTime=12".into()]);
        let id = page.take_video_commands()[0].0;
        assert_eq!(page.take_video_seek_before(id, Some(8000)), None);
        assert_eq!(page.take_video_seek_before(id, Some(12000)), None);
        assert_eq!(page.take_video_seek_before(id, Some(12001)), Some(12000));
        page.execute_js(&["v.currentTime=40".into()]);
        assert_eq!(page.take_video_seek_before(id, Some(12001)), None);
        page.execute_js(&["v.currentTime=0.25".into()]);
        assert_eq!(page.take_video_seek_before(id, Some(12001)), Some(250));
        assert_eq!(page.take_video_seek(id), None);
    }

    #[test]
    fn media_seek_keeps_latest_target_and_does_not_resume_a_paused_video() {
        let mut page = WebView::new(256, 200);
        page.set_html_no_js("<video src='clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(r#"
            var v = document.querySelector("video");
            v.pause();
            v.currentTime = 1;
            v.currentTime = 2.5;
            v.addEventListener("seeked", () => console.log("seeked", v.paused, v.currentTime));
        "#)]);
        let id = page.take_video_commands()[0].0;
        let (ticket2500, ms) = page.begin_video_seek(id, None).unwrap();
        assert_eq!(ms, 2500);
        page.queue_video_update(VideoUpdate {
            id, event: VideoEvent::SeekComplete { ticket: ticket2500, paused: true }, position_ms: 2500, duration_ms: 6000,
            frames: VideoFrames::default(),
        });
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        assert!(page.js_console().join(" ").contains("seeked true 2.5"));
        assert_eq!(page.take_video_seek(id), None);
        assert!(page.take_video_commands().is_empty());
    }

    #[test]
    fn play_requested_by_a_playing_listener_waits_for_its_own_update() {
        let mut page = WebView::new_headless(256, 200);
        page.set_html_no_js("<video src='clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r#"
            const video = document.querySelector("video");
            let first = true;
            video.addEventListener("playing", () => {
                if (first) {
                    first = false;
                    video.play().then(() => console.log("second"));
                }
            });
            video.play().then(() => console.log("first"));
        "#.into()]);
        let id = page.take_video_commands()[0].0;
        for expected in ["first", "first second"] {
            page.queue_video_update(VideoUpdate {
                id, event: VideoEvent::Playing, position_ms: 0, duration_ms: 6000,
                frames: VideoFrames { width: 480, height: 270, displayed: 1, ..Default::default() },
            });
            let mut worker = page.take_js_execution_state().unwrap();
            worker.run_timers_with_budget(5, 8);
            page.finish_js_execution_state(worker);
            assert_eq!(page.js_console().join(" "), expected);
        }
    }

    #[test]
    fn loading_a_video_without_sources_empties_only_that_player() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js("<video id=v src='clip.webm'></video><video id=b></video>");
        page.enable_video_playback(true);
        page.execute_js(&[r##"
            var v = document.querySelector("#v"), other = document.querySelector("#b");
            v.play();
        "##.into()]);
        let id = page.take_video_commands()[0].0;
        page.queue_video_update(VideoUpdate {
            id, event: VideoEvent::Playing, position_ms: 1250, duration_ms: 6000,
            frames: VideoFrames { width: 480, height: 270, displayed: 38, ..Default::default() },
        });
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        page.execute_js(&[r##"
            const events = [];
            for (const name of ["abort","emptied","timeupdate"]) {
                v.addEventListener(name, e => events.push(e.type));
            }
            other.play();
            v.play().catch(e=>console.log(e.name));
            v.removeAttribute("src");
            v.load();
            console.log(v.readyState,v.networkState,v.paused,v.currentTime,v.videoWidth,v.videoHeight,
                        Number.isNaN(v.duration),v.error===null,events.length);
        "##.into()]);
        page.queue_video_update(VideoUpdate {
            id, event: VideoEvent::TimeUpdate, position_ms: 1300, duration_ms: 6000,
            frames: VideoFrames { width: 480, height: 270, displayed: 39, ..Default::default() },
        });
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        page.execute_js(&["console.log(events.join(','),v.networkState);".into()]);
        assert_eq!(page.js_console().join(" "), "0 3 true 0 0 0 true true 0 AbortError abort,emptied,timeupdate 0");
        let commands = page.take_video_commands();
        assert_eq!(commands.len(), 1);
        assert_ne!(commands[0].0, id);
        assert_eq!(page.take_video_resets(), alloc::vec![id]);
        assert_eq!(page.take_video_seek(id), None);
    }

    #[test]
    fn media_play_promise_waits_for_decoder_and_reports_end() {
        let mut page = WebView::new(256, 200);
        page.set_html_no_js("<video id=v src='clip.webm'></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(
            r#"
           var v = document.querySelector("video");
           const before = v.getVideoPlaybackQuality();
           const events = [];
           for (const name of ["loadedmetadata","loadeddata","canplay","playing"]) {
               v.addEventListener(name, () => events.push(name));
           }
           const initial = [v.videoWidth, v.videoHeight, before.totalVideoFrames];
           v.addEventListener("ended", () => {
               console.log(events.join(","),v.networkState===v.NETWORK_IDLE);
               const q = v.getVideoPlaybackQuality();
               console.log("ended",v.paused,v.currentTime,v.readyState>=v.HAVE_CURRENT_DATA);
               console.log("frames",initial.join(","), v.videoWidth,v.videoHeight,
                   q.totalVideoFrames,q.droppedVideoFrames,q.creationTime >= before.creationTime,
                   before.totalVideoFrames);
               v.src = "other.webm";
               console.log("reset",v.videoWidth,v.videoHeight,v.getVideoPlaybackQuality().totalVideoFrames);
           });
           v.play().then(() => {
               events.push("resolved");
               console.log("started",v.paused);
           }, () => console.log("failed"));
        "#,
        )]);
        let commands = page.take_video_commands();
        assert_eq!(commands.len(), 1, "{:?}", page.js_console());
        assert!(commands[0].1);
        assert!(page.js_console().is_empty());
        let id = commands[0].0;
        let update = VideoUpdate {
            id,
            event: VideoEvent::Playing,
            position_ms: 0,
            duration_ms: 6000,
            frames: VideoFrames { width: 480, height: 270, displayed: 178, dropped: 2, growing_until_ms: None },
        };
        page.queue_video_update(update);
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.queue_video_update(VideoUpdate {
            event: VideoEvent::Ended,
            position_ms: 6000,
            ..update
        });
        page.finish_js_execution_state(worker);
        let mut worker = page.take_js_execution_state().unwrap();
        worker.run_timers_with_budget(5, 8);
        page.finish_js_execution_state(worker);
        let out = page.js_console().join(" ");
        assert!(
            out.contains("started false") && out.contains("ended true 6 true")
                && out.contains("loadedmetadata,loadeddata,canplay,playing,resolved true")
                && out.contains("frames 0,0,0 480 270 180 2 true 0")
                && out.contains("reset 0 0 0"),
            "{out}"
        );
    }

    #[test]
    fn media_codec_support_respects_containers() {
        let support = |s: &str| formats::can_play_type(s, None);
        assert_eq!(support("video/webm"), "maybe");
        assert_eq!(support("video/mp4; codecs=avc1"), "maybe");
        assert_eq!(support("video/webm; codecs=\"vp09.00.10.08, opus\""), "probably");
        assert_eq!(support("video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\""), "probably");
        assert_eq!(support("video/mp4; codecs=av01.0.04M.08"), "");
        assert_eq!(support("video/webm; codecs=avc1"), "");
        assert_eq!(support("audio/ogg"), "");
        for s in ["avc1.XX", "avc3.42001F0", "avc1.00001e", "avc1.4200ff",
                  "avc1.42001e,mp4a.40.99", "avc1.42001e,mp4a.40."] {
            let mime = alloc::format!("video/mp4; codecs=\"{s}\"");
            assert_eq!(support(&mime), "", "{s}");
            assert!(!formats::supported(&mime, true, None));
        }
        assert_eq!(support("video/mp4; codecs=hvc1.1.6.L93.B0"), "maybe");
        for codec in ["avc1", "hvc1", "hev1", "hvc1.1.6.L93.B0", "hvc1.xxx", "avc1.42001e,mp4a.40.5"] {
            assert!(!formats::supported(&alloc::format!("video/mp4; codecs={codec}"), true, None));
        }
        for codec in ["hvc1", "hev1", "hvc1.xxx"] {
            assert_eq!(support(&alloc::format!("video/mp4; codecs={codec}")), "");
        }
        for codec in ["vp09.00.10.08.03.01.01.01.00", "vp09.01.10.08.01.01.01.01.00"] {
            let mime = alloc::format!("video/webm; codecs={codec}");
            assert_eq!(support(&mime), "");
            assert!(!formats::supported(&mime, true, None));
        }
    }

    #[test]
    fn can_play_type_confidence_depends_on_container_codec_and_provider() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js("<video></video>");
        page.set_av1_decoder_probe(|| true);
        let query = r#"console.log(["video/mp4", "video/webm; codecs=vp9",
            "video/mp4; codecs=avc1.42C01E", "video/mp4; codecs=av01.0.01M.08",
            "video/mp4; codecs=avc1.bad"].map(t=>document.querySelector("video").canPlayType(t)).join("|"))"#;
        page.execute_js(&[query.into()]);
        page.enable_video_playback(true);
        page.execute_js(&[query.into()]);
        assert_eq!(page.js_console().join(" "), "|||| maybe|probably|probably|probably|");
    }
}
