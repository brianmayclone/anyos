// SPDX-License-Identifier: MIT
//! Finite, clear MediaSource clips. Only JS-owned buffers may be appended.
//! Each document has a bounded store and its own object URL registry.
use super::{get_bridge, WebView};
use crate::js::{event_target, this_node_id};
use alloc::{rc::Rc, string::String, sync::Arc, vec, vec::Vec};
use core::cell::RefCell;
use libjs::{
    vm::{
        native_fn,
        native_typed_array::{data_view_info, get_buffer, get_typed_array_info},
    },
    JsValue, Vm,
};

const LIMIT: usize = 64 << 20;
const MAX_SOURCES: usize = 16;

#[derive(Default)]
pub(super) struct Store {
    sources: Vec<Source>,
}

impl Store {
    pub(super) fn nodes_committed(&mut self, committed: impl Fn(i64) -> i64) {
        for source in &mut self.sources {
            source.node = source.node.map(&committed);
        }
    }
}

struct Source {
    opening: Option<opening::Pending>,
    metadata_pending: bool,
    object: JsValue,
    url: Option<String>,
    node: Option<i64>,
    revoked: bool,
    ended: bool,
    failed: bool,
    waiting: bool,
    tracks: Vec<Track>,
}

struct Track {
    object: JsValue,
    audio: bool,
    webm: bool,
    bytes: Arc<Vec<u8>>,
    updating: bool,
    append_id: u32,
    remove_to: Option<usize>,
    initialized: bool,
    checkpoint: usize,
    range_end: Option<f64>,
    progress: Option<(usize, u64)>,
}

pub(in crate::js) mod ranges;
mod metadata;
mod opening;
pub(super) use opening::{request_play, request_pause};
mod webm;
mod mp4;
mod eviction;
use mp4::initialized as mp4_initialized;
use webm::complete as complete_webm;

#[derive(Clone, Copy)]
pub struct Growing {
    /// Zero size indicates sequential MP4 without a declared final length.
    pub video_size: usize,
    pub audio_size: usize,
    pub buffered_ms: u64,
}

impl Source {
    // MSE prepare-append and range removal can both extend a cleanly
    // ended source. The state changes synchronously, the event is queued.
    fn reopen(&mut self, vm: &mut Vm) {
        if self.ended {
            self.ended = false;
            self.object.set_property("readyState".into(), JsValue::String("open".into()));
            notify(vm, &self.object, "sourceopen");
        }
    }

    fn growing(&self) -> Option<Growing> {
        if self.ended || self.tracks.iter().any(|t| t.updating) {
            return None;
        }
        let video = self.tracks.iter().find(|t| !t.audio)?;
        let (video_size, video_ms) = video.progress?;
        let (audio_size, audio_ms) = match self.tracks.iter().find(|t| t.audio) {
            Some(audio) => audio.progress?,
            None => (video_size, video_ms),
        };
        let buffered_ms = video_ms.min(audio_ms);
        (buffered_ms != u64::MAX).then_some(Growing { video_size, audio_size, buffered_ms })
    }

    fn ready(&self) -> bool {
        self.ended
            || (self.tracks.iter().any(|t| !t.audio)
                && self.tracks.iter().all(|t| !t.updating && if t.webm {
                    complete_webm(&t.bytes)
                } else {
                    t.progress.is_some_and(|(_, ms)| ms == u64::MAX)
                }))
            || self.growing().is_some()
    }

    fn wake(&mut self, vm: &mut Vm) {
        if self.waiting && self.ready() {
            if let (Some(node), Some(bridge)) = (self.node, get_bridge(vm)) {
                self.waiting = false;
                bridge.media.borrow_mut().requests.push((node, true));
            }
        }
    }
}

fn store(vm: &mut Vm) -> Option<Rc<RefCell<Store>>> {
    let bridge = get_bridge(vm)?;
    let queue = bridge.media.borrow();
    queue.enabled.then(|| queue.store.clone())
}

fn fail(vm: &mut Vm, name: &str) -> JsValue {
    let e = vm.make_type_error(name);
    e.set_property("name".into(), JsValue::String(name.into()));
    vm.throw_native(e);
    JsValue::Undefined
}

pub(in crate::js) fn install(
    vm: &Vm,
    window: &mut libjs::value::JsObject,
    event_proto: Option<Rc<RefCell<libjs::value::JsObject>>>,
) {
    use crate::js::window::{illegal_constructor, make_native_constructor};
    ranges::install(vm, window);
    let error = make_native_constructor(vm, "MediaError", illegal_constructor, None);
    let proto = vm.get_property_with_proto(&error, "prototype");
    for (name, code) in [
        ("MEDIA_ERR_ABORTED", 1.), ("MEDIA_ERR_NETWORK", 2.),
        ("MEDIA_ERR_DECODE", 3.), ("MEDIA_ERR_SRC_NOT_SUPPORTED", 4.),
    ] {
        error.set_property(name.into(), JsValue::Number(code));
        proto.set_property(name.into(), JsValue::Number(code));
    }
    window.set("MediaError".into(), error);
    let source = make_native_constructor(vm, "MediaSource", ctor, event_proto.clone());
    source.set_property(
        "isTypeSupported".into(),
        native_fn("isTypeSupported", supported),
    );
    let lists = make_native_constructor(vm, "SourceBufferList", illegal_constructor, event_proto.clone());
    if let JsValue::Object(o) = vm.get_property_with_proto(&lists, "prototype") {
        event_target::install(&mut o.borrow_mut());
    }
    window.set("SourceBufferList".into(), lists);
    let buffer = make_native_constructor(vm, "SourceBuffer", illegal_constructor, event_proto);
    if let JsValue::Object(o) = vm.get_property_with_proto(&source, "prototype") {
        let mut proto = o.borrow_mut();
        event_target::install(&mut proto);
        proto.set("addSourceBuffer".into(), native_fn("addSourceBuffer", add));
        proto.set(
            "removeSourceBuffer".into(),
            native_fn("removeSourceBuffer", remove),
        );
        proto.set("endOfStream".into(), native_fn("endOfStream", end));
    }
    if let JsValue::Object(o) = vm.get_property_with_proto(&buffer, "prototype") {
        let mut proto = o.borrow_mut();
        event_target::install(&mut proto);
        proto.properties.insert(
            "buffered".into(),
            libjs::value::Property::accessor(Some(native_fn("get buffered", ranges::track)), None),
        );
        proto.set("appendBuffer".into(), native_fn("appendBuffer", append));
        proto.set("remove".into(), native_fn("remove", eviction::remove));
        proto.set("abort".into(), native_fn("abort", abort));
    }
    window.set("MediaSource".into(), source.clone());
    window.set("WebKitMediaSource".into(), source);
    window.set("SourceBuffer".into(), buffer);
}

fn target(vm: &mut Vm, class: &str) -> JsValue {
    let target = JsValue::new_object();
    let constructor = vm.get_global(class);
    if let (JsValue::Object(o), JsValue::Object(proto)) = (
        &target,
        vm.get_property_with_proto(&constructor, "prototype"),
    ) {
        o.borrow_mut().prototype = Some(proto);
    }
    target
}

fn notify(vm: &mut Vm, object: &JsValue, name: &str) {
    vm.enqueue_microtask(
        native_fn("mediaEvent", dispatch),
        vec![object.clone(), JsValue::String(name.into())],
    );
}

fn dispatch(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [object, JsValue::String(name), ..] = args else {
        return JsValue::Undefined;
    };
    if name == "update" {
        let Some(store) = store(vm) else {
            return JsValue::Undefined;
        };
        let mut store = store.borrow_mut();
        let Some(track) = store
            .sources
            .iter_mut()
            .flat_map(|s| s.tracks.iter_mut())
            .find(|t| t.object.strict_eq(object))
        else {
            return JsValue::Undefined;
        };
        // An abort followed immediately by appendBuffer reuses the object.
        // Only the completion for this append may commit bytes and wake playback.
        if !track.updating
            || !matches!(args.get(2), Some(JsValue::Number(id)) if *id == track.append_id as f64)
        {
            return JsValue::Undefined;
        }
        track.updating = false;
        let mut removed = false;
        if let Some(keep) = track.remove_to.take() {
            if keep < track.bytes.len() {
                Arc::make_mut(&mut track.bytes).truncate(keep);
                removed = true;
            }
        }
        // Parse once per completed update, never on every presentation tick.
        if track.webm {
            let committed = webm::buffered(&track.bytes);
            // Players use buffered to choose the next segment to request.
            // Report short prefixes too, but keep the decoder's two seconds
            // of probe data and half-second playback margin.
            track.progress = committed.filter(|&(_, ms)| ms >= 2500);
            track.range_end = committed.and_then(|(_, ms)| match ms {
                u64::MAX => webm::complete_duration(&track.bytes),
                _ => Some(ms as f64 / 1000.),
            });
        }
        let was_initialized = track.initialized;
        if !track.initialized {
            track.initialized = if track.webm {
                webm::initialized(&track.bytes, track.audio)
            } else {
                mp4_initialized(&track.bytes, track.audio)
            };
        }
        if !track.webm && track.initialized {
            let committed = mp4::buffered(&track.bytes)
                .or_else(|| mp4::sequential(&track.bytes).map(|ms| (0, ms)));
            track.range_end = committed.map(|(_, ms)| ms as f64 / 1000.);
            track.progress = committed.and_then(|(size, ms)| {
                if size == track.bytes.len() {
                    Some((size, u64::MAX))
                } else {
                    // Same probe and decode headroom as growing WebM.
                    (ms >= 2500).then_some((size, ms))
                }
            });
        }
        let activated = !was_initialized && track.initialized;
        let range_end = track.range_end;
        let complete = track.progress.is_some_and(|(_, ms)| ms == u64::MAX);
        object.set_property("updating".into(), JsValue::Bool(false));
        notify(vm, object, "updateend");
        if let Some(source) = store
            .sources
            .iter_mut()
            .find(|source| source.tracks.iter().any(|t| t.object.strict_eq(object)))
        {
            if removed {
                // Invalidate native decoder snapshots before a new play()
                // sees the shorter prefix, never mutate an Arc held by it.
                if let (Some(node), Some(bridge)) = (source.node, get_bridge(vm)) {
                    let mut media = bridge.media.borrow_mut();
                    if !media.resets.contains(&node) {
                        media.resets.push(node);
                    }
                }
            }
            if activated {
                source.metadata_pending = true;
                list(vm, source);
            }
            if !removed && complete {
                if let Some(end) = range_end {
                    let current = source.object.get_property("duration").to_number();
                    if current.is_nan() || current < end {
                        source.object.set_property("duration".into(), JsValue::Number(end));
                    }
                }
            }
            source.wake(vm);
        }
    }
    let previous = core::mem::replace(&mut vm.current_this, object.clone());
    let event = JsValue::new_object();
    event.set_property("type".into(), JsValue::String(name.clone()));
    event_target::dispatch_event(vm, name, event);
    vm.current_this = previous;
    JsValue::Undefined
}

fn ctor(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(store) = store(vm) else {
        return fail(vm, "NotSupportedError");
    };
    let mut store = store.borrow_mut();
    if store.sources.len() >= MAX_SOURCES {
        return fail(vm, "QuotaExceededError");
    }
    let object = target(vm, "MediaSource");
    object.set_property("readyState".into(), JsValue::String("closed".into()));
    object.set_property("duration".into(), JsValue::Number(f64::NAN));
    for name in ["sourceBuffers", "activeSourceBuffers"] {
        use libjs::value::Property;
        let list = target(vm, "SourceBufferList");
        if let (JsValue::Object(source), JsValue::Object(o)) = (&object, &list) {
            o.borrow_mut().properties.insert("length".into(), Property::readonly(JsValue::Number(0.)));
            source.borrow_mut().properties.insert(name.into(), Property::readonly(list.clone()));
        }
    }
    store.sources.push(Source {
        opening: None,
        metadata_pending: false,
        object: object.clone(),
        url: None,
        node: None,
        revoked: false,
        ended: false,
        failed: false,
        waiting: false,
        tracks: Vec::new(),
    });
    object
}

pub(in crate::js) fn register(vm: &mut Vm, object: &JsValue, url: &str) {
    if let Some(store) = store(vm) {
        if let Some(source) = store
            .borrow_mut()
            .sources
            .iter_mut()
            .find(|s| s.object.strict_eq(object))
        {
            source.url = Some(url.into());
            source.revoked = false;
        }
    }
}

pub(in crate::js) fn revoke(vm: &mut Vm, url: &str) {
    if let Some(store) = store(vm) {
        let mut store = store.borrow_mut();
        if let Some(source) = store
            .sources
            .iter_mut()
            .find(|s| s.url.as_deref() == Some(url))
        {
            source.revoked = true;
        }
        store.sources.retain(|s| !s.revoked || s.node.is_some());
    }
}

fn close(vm: &mut Vm, source: &mut Source) {
    source.metadata_pending = false;
    source.node = None;
    source.ended = false;
    source.failed = false;
    source.waiting = false;
    for track in &mut source.tracks {
        cancel_append(vm, track);
    }
    source.tracks.clear();
    list(vm, source);
    source
        .object
        .set_property("readyState".into(), JsValue::String("closed".into()));
    if let Some(pending) = source.opening.take() {
        pending.cancel(vm);
    } else {
        notify(vm, &source.object, "sourceclose");
    }
}

pub(in crate::js) fn attach(vm: &mut Vm, url: &str) {
    if vm.current_this.get_property("tagName").to_js_string() != "VIDEO" {
        return;
    }
    super::VideoFrames::default().apply(&vm.current_this);
    vm.current_this.set_property("duration".into(), JsValue::Number(f64::NAN));
    vm.current_this.set_property("readyState".into(), JsValue::Number(0.));
    vm.current_this.set_property("ended".into(), JsValue::Bool(false));
    let id = this_node_id(vm);
    let Some(store) = store(vm) else { return };
    let mut store = store.borrow_mut();
    for source in &mut store.sources {
        if source.node == Some(id) && source.url.as_deref() != Some(url) {
            if let Some(bridge) = get_bridge(vm) {
                let mut queue = bridge.media.borrow_mut();
                queue.seeks.remove(&id);
                queue.requests.retain(|(node, _)| *node != id);
                let promises = queue.pending.remove(&id).unwrap_or_default();
                drop(queue);
                opening::abort(vm, promises);
            }
            vm.current_this.set_property("seeking".into(), JsValue::Bool(false));
            vm.current_this.set_property("paused".into(), JsValue::Bool(true));
            close(vm, source);
        }
        if !source.revoked && source.node.is_none() && source.url.as_deref() == Some(url) {
            source.node = Some(id);
            source.opening = Some(opening::Pending::new(vm.current_this.clone()));
            vm.current_this.set_hidden_property("__videoCurrentSrc".into(), JsValue::String(String::new().into()));
            vm.current_this.set_property("error".into(), JsValue::Null);
            vm.current_this.set_property("networkState".into(), JsValue::Number(3.));
        }
    }
    store.sources.retain(|s| !s.revoked || s.node.is_some());
}

fn accepts(vm: &mut Vm, mime: &str) -> bool {
    let av1 = get_bridge(vm).and_then(|bridge| bridge.media.borrow().av1);
    super::formats::supported(mime, true, av1)
}

/// Report the same clear video formats as the playback path. The current
/// software provider limits decoded frames to 4096 * 2304 pixels.
pub(in crate::js) fn decoding_supported(vm: &mut Vm, config: &JsValue) -> bool {
    if store(vm).is_none()
        || !matches!(
            config.get_property("type").to_js_string().as_str(),
            "file" | "media-source"
        )
        || !config.get_property("keySystemConfiguration").is_nullish()
    {
        return false;
    }
    let video = config.get_property("video");
    let mime = video.get_property("contentType").to_js_string();
    let w = video.get_property("width").to_number();
    let h = video.get_property("height").to_number();
    let fps = video.get_property("framerate").to_number();
    let av1 = get_bridge(vm).and_then(|bridge| bridge.media.borrow().av1);
    if !mime.trim().to_ascii_lowercase().starts_with("video/")
        || !super::formats::supports_height(&mime, true, av1, h)
        || !(w >= 1. && w <= 4096. && h >= 1. && h <= 4096. && w * h <= 4096. * 2304.)
        || !fps.is_finite()
        || fps <= 0.
        || fps > 240.
    {
        return false;
    }
    let audio = config.get_property("audio");
    if audio.is_nullish() {
        return true;
    }
    let mime = audio.get_property("contentType").to_js_string();
    let channels = audio.get_property("channels");
    let rate = audio.get_property("samplerate");
    mime.trim().to_ascii_lowercase().starts_with("audio/")
        && accepts(vm, &mime)
        && (channels.is_undefined() || matches!(channels.to_js_string().parse::<u8>(), Ok(1..=8)))
        && (rate.is_undefined() || (8000.0..=192000.0).contains(&rate.to_number()))
}

fn supported(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(store(vm).is_some() && args.first().is_some_and(|v| accepts(vm, &v.to_js_string())))
}

/// SourceBufferList is live. Keep the two instances and any listeners
/// attached by the page before sourceopen. This player supports one video
/// buffer and one audio buffer, both selected once their tracks initialize.
fn list(vm: &mut Vm, source: &Source) {
    use libjs::value::Property;
    for (name, active) in [("sourceBuffers", false), ("activeSourceBuffers", true)] {
        let list = source.object.get_property(name);
        let JsValue::Object(o) = &list else { continue };
        let old = list.get_property("length").to_number() as usize;
        let mut obj = o.borrow_mut();
        let mut count = 0;
        for track in &source.tracks {
            if active && !track.initialized {
                continue;
            }
            obj.properties.insert(alloc::format!("{count}"), Property::readonly(track.object.clone()));
            count += 1;
        }
        if old == count {
            continue;
        }
        for index in count..old {
            obj.properties.remove(&alloc::format!("{index}"));
        }
        obj.properties.insert("length".into(), Property::readonly(JsValue::Number(count as f64)));
        obj.invalidate_shape();
        drop(obj);
        notify(vm, &list, if count > old { "addsourcebuffer" } else { "removesourcebuffer" });
    }
}

fn add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mime = args.first().map(JsValue::to_js_string).unwrap_or_default();
    if !accepts(vm, &mime) {
        return fail(vm, "NotSupportedError");
    }
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let mut store = store.borrow_mut();
    let Some(source) = store
        .sources
        .iter_mut()
        .find(|s| s.object.strict_eq(&vm.current_this) && s.node.is_some() && s.opening.is_none() && !s.ended)
    else {
        return fail(vm, "InvalidStateError");
    };
    let audio = mime.trim().to_ascii_lowercase().starts_with("audio/");
    if source.tracks.iter().any(|t| t.audio == audio) {
        return fail(vm, "QuotaExceededError");
    }
    let object = target(vm, "SourceBuffer");
    object.set_property("updating".into(), JsValue::Bool(false));
    object.set_property("mode".into(), JsValue::String("segments".into()));
    object.set_property("timestampOffset".into(), JsValue::Number(0.));
    object.set_property("appendWindowStart".into(), JsValue::Number(0.));
    object.set_property("appendWindowEnd".into(), JsValue::Number(f64::INFINITY));
    source.tracks.push(Track {
        object: object.clone(),
        audio,
        webm: mime
            .split(';')
            .next()
            .is_some_and(|ty| ty.trim().to_ascii_lowercase().ends_with("/webm")),
        bytes: Arc::new(Vec::new()),
        updating: false,
        append_id: 0,
        remove_to: None,
        initialized: false,
        checkpoint: 0,
        range_end: None,
        progress: None,
    });
    list(vm, source);
    object
}

fn remove(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let mut store = store.borrow_mut();
    let Some(source) = store
        .sources
        .iter_mut()
        .find(|s| s.object.strict_eq(&vm.current_this))
    else {
        return fail(vm, "InvalidStateError");
    };
    let Some(index) = source
        .tracks
        .iter()
        .position(|t| args.first().is_some_and(|v| t.object.strict_eq(v)))
    else {
        return fail(vm, "NotFoundError");
    };
    cancel_append(vm, &mut source.tracks[index]);
    source.tracks.remove(index);
    list(vm, source);
    source.wake(vm);
    JsValue::Undefined
}

fn append(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(value) = args.first() else {
        return fail(vm, "TypeError");
    };
    let (data, offset, length) = if let Some((buf, start, len, _)) = get_typed_array_info(value) {
        (buf, start, len)
    } else if let Some(view) = data_view_info(value) {
        view
    } else if let Some(buf) = get_buffer(value) {
        let len = buf.borrow().len();
        (buf, 0, len)
    } else {
        return fail(vm, "TypeError");
    };
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let mut store = store.borrow_mut();
    let total: usize = store
        .sources
        .iter()
        .flat_map(|s| s.tracks.iter())
        .map(|t| t.bytes.len())
        .sum();
    if length > LIMIT.saturating_sub(total) {
        return fail(vm, "QuotaExceededError");
    }
    let Some((source, index)) = store.sources.iter_mut().find_map(|s| {
        let i = s.tracks.iter().position(|t| t.object.strict_eq(&vm.current_this))?;
        Some((s, i))
    }) else {
        return fail(vm, "InvalidStateError");
    };
    if source.node.is_none() || source.failed || source.tracks[index].updating {
        return fail(vm, "InvalidStateError");
    }
    let track = &mut source.tracks[index];
    // A decoder may hold a snapshot while the open source accepts more data.
    let bytes = Arc::make_mut(&mut track.bytes);
    if bytes.try_reserve(length).is_err() {
        return fail(vm, "QuotaExceededError");
    }
    track.checkpoint = bytes.len();
    bytes.extend_from_slice(&data.borrow()[offset..offset + length]);
    source.reopen(vm);
    schedule_update(vm, &mut source.tracks[index])
}

fn schedule_update(vm: &mut Vm, track: &mut Track) -> JsValue {
    track.updating = true;
    track
        .object
        .set_property("updating".into(), JsValue::Bool(true));
    track.append_id = track.append_id.wrapping_add(1);
    notify(vm, &track.object, "updatestart");
    vm.enqueue_microtask(
        native_fn("mediaEvent", dispatch),
        vec![
            track.object.clone(),
            JsValue::String("update".into()),
            JsValue::Number(track.append_id as f64),
        ],
    );
    JsValue::Undefined
}

fn abort(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let mut store = store.borrow_mut();
    let Some(track) = store
        .sources
        .iter_mut()
        .filter(|s| !s.ended)
        .flat_map(|s| s.tracks.iter_mut())
        .find(|t| t.object.strict_eq(&vm.current_this))
    else {
        return fail(vm, "InvalidStateError");
    };
    if track.remove_to.is_some() {
        return fail(vm, "InvalidStateError");
    }
    cancel_append(vm, track);
    track.object.set_property("appendWindowStart".into(), JsValue::Number(0.));
    track.object.set_property("appendWindowEnd".into(), JsValue::Number(f64::INFINITY));
    JsValue::Undefined
}

fn cancel_append(vm: &mut Vm, track: &mut Track) {
    if track.updating {
        // The decoder keeps its immutable, pre-append snapshot. Roll back
        // the producer even if an additional reader holds the current Arc.
        if track.remove_to.take().is_none() {
            Arc::make_mut(&mut track.bytes).truncate(track.checkpoint);
        }
        track.updating = false;
        track
            .object
            .set_property("updating".into(), JsValue::Bool(false));
        notify(vm, &track.object, "abort");
        notify(vm, &track.object, "updateend");
    }
}

/// Before any track metadata, either MSE error reason means the resource
/// cannot be used. Deliver the error after sourceended and before sourceclose.
fn early_error(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    use libjs::{value::Property, vm::native_promise};
    let [object] = args else { return JsValue::Undefined };
    let Some(store) = store(vm) else { return JsValue::Undefined };
    let id = {
        let mut store = store.borrow_mut();
        let Some((source, id)) = store.sources.iter_mut()
            .find(|source| source.object.strict_eq(object) && source.ended)
            .and_then(|source| source.node.map(|id| (source, id)))
        else {
            // The application already detached the failed source.
            return JsValue::Undefined;
        };
        close(vm, source);
        store.sources.retain(|s| !s.revoked || s.node.is_some());
        id
    };
    let Some(bridge) = get_bridge(vm) else { return JsValue::Undefined };
    let mut media = bridge.media.borrow_mut();
    media.requests.retain(|(node, _)| *node != id);
    media.seeks.remove(&id);
    let pending = media.pending.remove(&id).unwrap_or_default();
    drop(media);
    let video = crate::js::element::make_element(vm, id);
    let error = target(vm, "MediaError");
    if let JsValue::Object(o) = &error {
        let mut o = o.borrow_mut();
        o.properties.insert("code".into(), Property::readonly(JsValue::Number(4.)));
        o.properties.insert("message".into(), Property::readonly(JsValue::String(
            "Media source ended before initialization".into(),
        )));
    }
    video.set_property("error".into(), error);
    video.set_property("networkState".into(), JsValue::Number(3.));
    video.set_property("readyState".into(), JsValue::Number(0.));
    video.set_property("paused".into(), JsValue::Bool(true));
    for promise in pending {
        let reason = vm.make_type_error("Media source not supported");
        reason.set_property("name".into(), JsValue::String("NotSupportedError".into()));
        native_promise::settle_host_promise(vm, &promise, Err(reason));
    }
    let previous = core::mem::replace(&mut vm.current_this, video);
    crate::js::element::dispatch_synthetic_event(
        vm, crate::js::event_listener_node_key(id), "error", None,
    );
    vm.current_this = previous;
    JsValue::Undefined
}

fn end(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let reason = args.first().filter(|v| !v.is_undefined()).map(JsValue::to_js_string);
    if reason.as_deref().is_some_and(|s| !matches!(s, "network" | "decode")) {
        return fail(vm, "TypeError");
    }
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let mut store = store.borrow_mut();
    let Some(source) = store.sources.iter_mut().find(|s| {
        s.object.strict_eq(&vm.current_this)
            && s.node.is_some()
            && s.opening.is_none()
            && !s.ended
            && s.tracks.iter().all(|t| !t.updating)
    }) else {
        return fail(vm, "InvalidStateError");
    };
    source.ended = true;
    source.failed = reason.is_some();
    source
        .object
        .set_property("readyState".into(), JsValue::String("ended".into()));
    notify(vm, &source.object, "sourceended");
    if reason.is_some() && !source.tracks.iter().any(|t| t.initialized) {
        source.waiting = false;
        if source.node.is_some() {
            vm.enqueue_microtask(native_fn("mediaError", early_error), vec![source.object.clone()]);
        }
    } else {
        source.wake(vm);
    }
    JsValue::Undefined
}

pub enum MediaInput {
    Pending,
    Ready {
        growing: Option<Growing>,
        video: Arc<Vec<u8>>,
        audio: Option<Arc<Vec<u8>>>,
    },
    Missing,
}

impl WebView {
    /// A pause while buffering must prevent endOfStream from resuming the video.
    pub fn cancel_media_wait(&self, id: usize) -> bool {
        let runtime = &self.js_runtime;
        let queue = runtime.media.borrow();
        let mut store = queue.store.borrow_mut();
        let mut cancelled = false;
        for source in &mut store.sources {
            if source.waiting
                && source.node.and_then(|key| runtime.resolve_style_node(key)) == Some(id)
            {
                source.waiting = false;
                cancelled = true;
            }
        }
        cancelled
    }

    pub fn media_input(&self, id: usize, url: &str) -> MediaInput {
        self.media_snapshot(id, url, true)
    }

    /// Only the final committed samples bound seeks on previously open
    /// streams. A page-provided MediaSource duration can exceed that range.
    pub fn finished_media_duration_ms(&self, id: usize, url: &str) -> Option<u64> {
        let runtime = &self.js_runtime;
        let queue = runtime.media.borrow();
        let store = queue.store.borrow();
        let source = store.sources.iter().find(|s| s.ended
            && s.url.as_deref() == Some(url)
            && s.node.and_then(|key| runtime.resolve_style_node(key)) == Some(id))?;
        let mut end = u64::MAX;
        for track in &source.tracks {
            end = end.min((track.range_end? * 1000. + 0.5) as u64);
        }
        (end != u64::MAX && end > 0).then_some(end)
    }

    pub fn media_snapshot(&self, id: usize, url: &str, wait: bool) -> MediaInput {
        let runtime = &self.js_runtime;
        let queue = runtime.media.borrow();
        let mut store = queue.store.borrow_mut();
        let Some(source) = store.sources.iter_mut().find(|s| {
            s.url.as_deref() == Some(url)
                && s.node.and_then(|key| runtime.resolve_style_node(key)) == Some(id)
        }) else {
            return MediaInput::Missing;
        };
        if !source.ready() {
            source.waiting |= wait;
            return MediaInput::Pending;
        }
        let Some(video) = source
            .tracks
            .iter()
            .find(|t| !t.audio && !t.bytes.is_empty())
        else {
            return MediaInput::Missing;
        };
        MediaInput::Ready {
            growing: source.growing(),
            video: video.bytes.clone(),
            audio: source
                .tracks
                .iter()
                .find(|t| t.audio)
                .map(|t| t.bytes.clone()),
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_cancels_only_the_interrupted_append() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(r#"
        const v=document.querySelector("video"), s=new MediaSource(), seq=[];
        s.onsourceopen=()=>{
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            b.onupdatestart=()=>seq.push('start');
            b.onabort=()=>seq.push('abort');
            b.onupdate=()=>seq.push('update');
            b.onupdateend=()=>seq.push('end');
            b.appendBuffer(new Uint8Array([1,2]));
            b.abort();
            b.appendBuffer(new Uint8Array([3,4]));
        };
        v.src=URL.createObjectURL(s);
    "#)]);
    page.run_timers_with_budget(5, 8);
    page.eval_js_for_devtools("console.log(seq.join(','));s.endOfStream();v.play()");
    let output = page.js_console().join(" ");
    assert!(output.contains("start,abort,end,start,update,end"), "{output}");
    let id = page.take_video_commands()[0].0;
    let MediaInput::Ready { video, .. } = page.media_input(id, page.video_source(id).unwrap()) else {
        panic!("no replacement bytes")
    };
    assert_eq!(&video[..], &[3, 4]);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_abort_preserves_decoder_snapshot_and_committed_prefix() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(r#"
        const v=document.querySelector("video"), s=new MediaSource();
        s.onsourceopen=()=>{
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            b.appendBuffer(new Uint8Array([0x1a,0x45,0xdf,0xa3,0x80,0x18,0x53,0x80,0x67,0x8a,
                0x16,0x54,0xae,0x6b,0x85,0xae,0x83,0x83,0x81,1]));
        };
        v.src=URL.createObjectURL(s);
        v.play();
    "#)]);
    page.run_timers_with_budget(5, 8);
    let id = page.take_video_commands()[0].0;
    let snapshot = |page: &WebView| {
        let url = page.video_source(id).unwrap();
        let MediaInput::Ready { video, .. } = page.media_snapshot(id, url, false) else {
            panic!("missing committed data")
        };
        video
    };
    let before = snapshot(&page);
    page.eval_js_for_devtools(r#"
        const b=s.sourceBuffers[0];
        b.appendWindowStart=2;b.appendWindowEnd=9;
        b.appendBuffer(new Uint8Array([2,3]));
        b.abort();
        console.log(b.updating,b.appendWindowStart,b.appendWindowEnd);
    "#);
    assert!(page.js_console().join(" ").contains("false 0 Infinity"));
    let after = snapshot(&page);
    assert_eq!(before.len(), 20);
    assert_eq!(before.last(), Some(&1));
    assert_eq!(before, after);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_removal_finishes_interrupted_append() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(r#"
        const v=document.querySelector("video"), s=new MediaSource(), seq=[];
        s.onsourceopen=()=>{
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            b.onabort=()=>seq.push('abort');
            b.onupdate=()=>seq.push('unexpected');
            b.onupdateend=()=>seq.push('end');
            s.sourceBuffers.onremovesourcebuffer=()=>seq.push('removed');
            b.appendBuffer(new Uint8Array([1]));
            s.removeSourceBuffer(b);
            seq.push(b.updating,s.sourceBuffers.length);
            try { b.abort(); } catch(e) { seq.push(e.name); }
        };
        v.src=URL.createObjectURL(s);
    "#)]);
    page.run_timers_with_budget(5, 8);
    page.eval_js_for_devtools("console.log(seq.join(','))");
    let output = page.js_console().join(" ");
    assert!(output.contains("false,0,InvalidStateError,abort,end,removed"), "{output}");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_early_failures_do_not_wake_the_decoder() {
    for reason in ["network", "decode"] {
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(r#"
            const v=document.querySelector("video");
            const s=new MediaSource(), seq=[];
            s.addEventListener("sourceended",()=>seq.push("sourceended"));
            s.addEventListener("sourceclose",()=>seq.push("sourceclose"));
            v.addEventListener("error",()=>seq.push("error"));
            s.onsourceopen=()=>{
                const b=s.addSourceBuffer('video/webm; codecs="vp9"');
                try { s.endOfStream("invalid"); } catch (e) { seq.push(e.name,s.readyState); }
                v.play().catch(e=>window.rejection=e.name);
                s.endOfStream("REASON");
                try { b.appendBuffer(new Uint8Array([0])); } catch (e) { seq.push(e.name); }
                seq.push(s.readyState);
            };
            v.src=URL.createObjectURL(s);
        "#).replace("REASON", reason)]);
        page.run_timers_with_budget(5, 8);
        page.eval_js_for_devtools("console.log(seq.join(','),s.readyState,v.error.code,v.error instanceof MediaError,v.readyState,v.networkState,v.paused,s.sourceBuffers.length,window.rejection)");
        let output = page.js_console().join(" ");
        assert!(output.contains("TypeError,open,InvalidStateError,ended,sourceended,error,sourceclose closed 4 true 0 3 true 0 NotSupportedError"), "{output}");
        assert!(page.take_video_commands().is_empty());
    }
}

/// Players create their element, attach the source and only later reach it
/// again, when it has its final node ID.
#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_follows_an_element_created_by_script() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<p></p>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(r#"
        const seq=[], v=document.createElement("video"), w=document.createElement("video");
        const s=new MediaSource(), t=new MediaSource();
        s.onsourceopen=()=>{ s.addSourceBuffer('video/webm; codecs="vp9"'); s.endOfStream("network"); };
        v.onerror=()=>seq.push("error",v.error.code,v.networkState,v.readyState);
        v.src=URL.createObjectURL(s);
        w.src=URL.createObjectURL(t);
        t.onsourceclose=()=>seq.push("closed");
    "#)]);
    page.run_timers_with_budget(5, 8);
    page.eval_js_for_devtools("w.src='other.webm'; console.log(t.readyState)");
    page.run_timers_with_budget(5, 8);
    page.eval_js_for_devtools("console.log(seq.join(','))");
    let output = page.js_console().join(" ");
    assert!(output.contains("< closed") || output.contains("closed "), "{output}");
    assert!(output.contains("error,4,3,0,closed"), "{output}");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn active_tracks_require_complete_container_metadata() {
    let mut mp4 = vec![0; 8];
    mp4.extend_from_slice(b"vide");
    for kind in [b"hdlr", b"mdia", b"trak", b"moov"] {
        let mut atom = ((mp4.len() + 8) as u32).to_be_bytes().to_vec();
        atom.extend_from_slice(kind);
        atom.extend_from_slice(&mp4);
        mp4 = atom;
    }
    assert!(mp4_initialized(&mp4, false));
    assert!(!mp4_initialized(&mp4, true));
    assert!(!mp4_initialized(&mp4[..mp4.len()-1], false));
    mp4[4..8].copy_from_slice(b"mdat");
    assert!(!mp4_initialized(&mp4, false));

    let init = [
        0x1a, 0x45, 0xdf, 0xa3, 0x80,
        0x18, 0x53, 0x80, 0x67, 0x9a,
        0x16, 0x54, 0xae, 0x6b, 0x85, 0xae, 0x83, 0x83, 0x81, 2,
    ];
    assert!(webm::initialized(&init, true));
    assert!(!webm::initialized(&init, false));
    assert!(!webm::initialized(&init[..init.len()-1], true));
}

#[cfg(all(test, feature = "host"))]
#[test]
fn source_buffer_lists_keep_identity_and_deliver_membership_events() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(r#"
        const v=document.querySelector("video");
        const s=new MediaSource(), list=s.sourceBuffers, active=s.activeSourceBuffers, seq=[];
        seq.push(typeof list.item,list instanceof SourceBufferList,list instanceof EventTarget,list.length,active.length);
        list.addEventListener("addsourcebuffer",e=>seq.push(e.target===list?"add":"error"));
        list.onremovesourcebuffer=()=>seq.push("remove");
        s.onsourceopen=()=>{
            const a=s.addSourceBuffer('audio/webm; codecs="opus"');
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            seq.push(list===s.sourceBuffers,active===s.activeSourceBuffers,list.length,list[0]===a,list[1]===b,active.length);
            s.removeSourceBuffer(a);
            seq.push(list.length,list[0]===b,list[1]===undefined);
        };
        v.src=URL.createObjectURL(s);
    "#)]);
    page.run_timers_with_budget(5, 8);
    page.eval_js_for_devtools("console.log(seq.join(','))");
    let output = page.js_console().join(" ");
    assert!(output.contains("undefined,true,true,0,0,true,true,2,true,true,0,1,true,true,add,add,remove"), "{output}");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_preserves_order_and_view_offsets() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(
        r#"
        const v=document.querySelector('video');
        const s=new MediaSource();
        s.addEventListener('sourceopen',()=>{
            console.log("open",s.readyState);
            URL.revokeObjectURL(v.src);
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            if (!(s instanceof MediaSource && b instanceof SourceBuffer &&
                    s instanceof EventTarget && b instanceof EventTarget &&
                    b.appendBuffer===SourceBuffer.prototype.appendBuffer &&
                    s.addSourceBuffer===MediaSource.prototype.addSourceBuffer))
                throw Error("wrong media prototypes");
            let step=0;
            b.addEventListener('updateend',()=>{
                console.log("end",step,b.updating);
                if (step++==0) b.appendBuffer(new Uint8Array([5,6]).buffer);
                else if (step===2) {
                    const bytes = new Uint8Array([7,0,128,255,8]);
                    b.appendBuffer(new DataView(bytes.buffer, 1, 3));
                    bytes[2] = 9;
                } else {s.endOfStream(); v.play();}
            });
            const a=new Uint8Array([1,2,3,4]);
            b.appendBuffer(a.subarray(1,3));
            a[1]=99;
        });
        v.src=URL.createObjectURL(s);
    "#,
    )]);
    page.run_timers_with_budget(5, 8);
    let cmds = page.take_video_commands();
    assert_eq!(cmds.len(), 1, "{:?}", page.js_console());
    let id = cmds[0].0;
    let url = page.video_source(id).unwrap();
    let MediaInput::Ready { video, .. } = page.media_input(id, url) else {
        panic!("no buffered data")
    };
    assert_eq!(&video[..], &[2, 3, 5, 6, 0, 128, 255]);
    assert!(page
        .js_console()
        .join(" ")
        .contains("open open end 0 false end 1 false end 2 false"));
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_pause_before_end_cancels_pending_start() {
    let mut page = WebView::new(300, 200);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[String::from(
        r#"
        var v=document.querySelector('video');
        var s=new MediaSource();
        v.src=URL.createObjectURL(s);
        v.play();
        "#,
    )]);
    page.run_timers_with_budget(5, 8);
    let commands = page.take_video_commands();
    assert_eq!(commands.len(), 1);
    let id = commands[0].0;
    let url = page.video_source(id).unwrap();
    assert!(matches!(page.media_input(id, url), MediaInput::Pending));
    page.eval_js_for_devtools("v.pause()");
    assert_eq!(page.take_video_commands(), vec![(id, false)]);
    assert!(page.cancel_media_wait(id));
    assert!(!page.cancel_media_wait(id));
    page.eval_js_for_devtools("s.endOfStream(); console.log(s.readyState);");
    assert!(page.js_console().join(" ").contains("ended"));
    assert!(page.take_video_commands().is_empty());
}

#[cfg(all(test, feature = "host"))]
#[test]
fn decoding_info_checks_actual_video_and_audio_capabilities() {
    for enabled in [false, true] {
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(enabled);
        page.execute_js(&[String::from(
            r#"
            const c = navigator.mediaCapabilities;
            const config = {
                type: "media-source",
                video: {contentType: 'video/webm; codecs="vp9"', width:480, height:270,
                        framerate:30, bitrate:350000},
                audio: {contentType: 'audio/webm; codecs="opus"', bitrate:64000}
            };
            c.decodingInfo(config).then(v => console.log(v.supported, v.powerEfficient));
            c.encodingInfo(config).then(v => console.log(v.supported));
            config.video.width = 100000;
            c.decodingInfo(config).then(v => console.log(v.supported));
            config.video.width = 480;
            config.video.framerate = 9999;
            c.decodingInfo(config).then(v => console.log(v.supported));
            config.video.framerate = 30;
            config.audio.channels = "99";
            c.decodingInfo(config).then(v => console.log(v.supported));
            config.audio.channels = "2";
            config.audio.samplerate = 500000;
            c.decodingInfo(config).then(v => console.log(v.supported));
            config.audio.samplerate = 48000;
            c.decodingInfo(config).then(v => console.log(v.supported));
            config.keySystemConfiguration = {};
            c.decodingInfo(config).then(v => console.log(v.supported));
            delete config.keySystemConfiguration;
            config.audio.contentType = 'audio/webm; codecs="unknown"';
            c.decodingInfo(config).then(v => console.log(v.supported));
            "#,
        )]);
        let result = page.js_console().join(" ");
        assert_eq!(
            result,
            alloc::format!("{enabled} false false false false false false {enabled} false false")
        );
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_finite_webm_requires_all_declared_bytes() {
    let clip = b"\x1a\x45\xdf\xa3\x81\x01\x18\x53\x80\x67\x40\x02ab";
    for cut in 0..clip.len() {
        assert!(!complete_webm(&clip[..cut]));
    }
    assert!(complete_webm(clip));
    for size in [0, 0xff, 0x7f] {
        let mut data = *clip;
        data[10] = size;
        data[11] = 0xff;
        assert!(!complete_webm(&data));
    }
}

#[cfg(all(test, feature = "host"))]
mod indexed_tests {
    use super::*;

    fn atom(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut out = ((8 + bytes.len()) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(bytes);
        out
    }

    pub(super) fn clip(version: u8) -> (Vec<u8>, usize) {
        let handler = atom(b"hdlr", b"\0\0\0\0\0\0\0\0vide");
        let mut bytes = atom(b"moov", &atom(b"trak", &atom(b"mdia", &handler)));
        let mut index = vec![version, 0, 0, 0];
        index.extend_from_slice(&1u32.to_be_bytes());
        index.extend_from_slice(&1000u32.to_be_bytes());
        index.extend_from_slice(&[0; 16][..if version == 0 { 8 } else { 16 }]);
        index.extend_from_slice(&4u32.to_be_bytes());
        let run = atom(b"trun", &[0, 0, 0, 0, 0, 0, 0, 1]);
        let mut fragment = atom(b"moof", &atom(b"traf", &run));
        fragment.extend(atom(b"mdat", &[1, 2, 3]));
        for _ in 0..4 {
            index.extend_from_slice(&(fragment.len() as u32).to_be_bytes());
            index.extend_from_slice(&1000u32.to_be_bytes());
            index.extend_from_slice(&0x80000000u32.to_be_bytes());
        }
        let first = bytes.len() + 8 + index.len() - 48;
        bytes.extend(atom(b"sidx", &index));
        bytes.extend(fragment.repeat(4));
        (bytes, first)
    }

    #[test]
    fn indexed_mp4_bounds_partial_fragments_and_rejects_bad_indices() {
        for version in [0, 1] {
            let (bytes, entry) = clip(version);
            let start = entry + 48;
            let size = (bytes.len() - start) / 4;
            for cut in 0..=bytes.len() {
                let whole = cut.saturating_sub(start) / size;
                assert_eq!(mp4::buffered(&bytes[..cut]),
                    (whole > 0).then_some((bytes.len(), whole as u64 * 1000)));
            }
            for at in [entry, entry - 5, entry - 1, start + 4, start + size - 7] {
                let mut bad = bytes.clone();
                bad[at] = 0xff;
                assert_eq!(mp4::buffered(&bad), None);
            }
            let mut bad = bytes.clone();
            bad[entry + 4..entry + 8].fill(0);
            assert_eq!(mp4::buffered(&bad), None);
            bad = bytes;
            bad.push(0);
            assert_eq!(mp4::buffered(&bad), None);
        }
    }

    #[test]
    fn indexed_mp4_wakes_playback_while_the_tail_is_pending() {
        let (bytes, _) = clip(1);
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[alloc::format!(r#"
            const v=document.querySelector('video'), s=new MediaSource();
            s.onsourceopen=()=>{{
                const b=s.addSourceBuffer('video/mp4; codecs="avc1.42C01E"');
                b.onupdateend=()=>console.log("range",b.buffered.end(0),v.buffered.end(0),s.readyState);
                b.appendBuffer(new Uint8Array({:?}));
                v.play();
            }};
            v.src=URL.createObjectURL(s);
        "#, &bytes[..bytes.len()-1])]);
        page.run_timers_with_budget(5, 8);
        assert_eq!(page.js_console().join(" "), "range 3 3 open");
        let id = page.take_video_commands()[0].0;
        let url = page.video_source(id).unwrap().to_string();
        let MediaInput::Ready { growing: Some(info), .. } = page.media_snapshot(id, &url, false)
            else { panic!("waiting for the final fragment") };
        assert_eq!((info.video_size, info.buffered_ms), (bytes.len(), 3000));
    }

    fn sequential_init() -> Vec<u8> {
        let header = |n: u32| {
            let mut out = vec![0; 20];
            out[0] = 1;
            out.extend(n.to_be_bytes());
            out
        };
        let mut media = atom(b"mdhd", &header(90_000));
        media.extend(atom(b"hdlr", b"\0\0\0\0\0\0\0\0vide"));
        let mut track = atom(b"tkhd", &header(1));
        track.extend(atom(b"mdia", &media));
        let mut movie = atom(b"trak", &track);
        movie.extend(atom(b"mvex", &atom(b"trex", &[0, 0, 0, 0, 0, 0, 0, 1])));
        atom(b"moov", &movie)
    }

    fn sequential_fragment(time: u64) -> Vec<u8> {
        let mut traf = atom(b"tfhd", &[0, 0, 0, 0, 0, 0, 0, 1]);
        let mut tfdt = vec![1, 0, 0, 0];
        tfdt.extend(time.to_be_bytes());
        traf.extend(atom(b"tfdt", &tfdt));
        let mut run = Vec::new();
        for field in [0x01000f01u32, 1, 96, 180_000, 3, 0, 0] {
            run.extend(field.to_be_bytes());
        }
        traf.extend(atom(b"trun", &run));
        let mut bytes = atom(b"moof", &atom(b"traf", &traf));
        bytes.extend(atom(b"mdat", &[1, 2, 3]));
        bytes
    }

    #[test]
    fn sequential_mp4_requires_complete_contiguous_track_data() {
        let origin = 1u64 << 33;
        let mut bytes = sequential_init();
        bytes.extend(sequential_fragment(origin));
        assert_eq!(mp4::sequential(&bytes), Some(2000));
        for time in [origin, origin + 180_001, u64::MAX] {
            let mut bad = bytes.clone();
            bad.extend(sequential_fragment(time));
            assert_eq!(mp4::sequential(&bad), None);
        }
        let start = bytes.len();
        bytes.extend(sequential_fragment(origin + 180_000));
        assert_eq!(mp4::sequential(&bytes), Some(4000));
        for end in start + 1..bytes.len() {
            assert_eq!(mp4::sequential(&bytes[..end]), None);
        }
        // Track ID, sample count, data offset, sample byte count.
        for offset in [31, 67, 71, 79] {
            let mut bad = bytes.clone();
            bad[start + offset] ^= 1;
            assert_eq!(mp4::sequential(&bad), None);
        }
    }

    #[test]
    fn appending_after_a_clean_end_reopens_before_the_next_update() {
        let mut bytes = sequential_init();
        bytes.extend(sequential_fragment(0));
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[alloc::format!(r#"
            const v=document.querySelector('video'), s=new MediaSource(), seq=[];
            s.onsourceended=()=>seq.push('ended');
            s.onsourceopen=()=>{{
                seq.push('open');
                if (s.sourceBuffers.length) return;
                const b=s.addSourceBuffer('video/mp4; codecs="avc1.42C01E"');
                b.onupdatestart=()=>seq.push('start');
                b.onupdateend=()=>seq.push('end');
                b.appendBuffer(new Uint8Array({bytes:?}));
            }};
            v.src=URL.createObjectURL(s);
        "#)]);
        page.run_timers_with_budget(5, 8);
        page.execute_js(&["s.endOfStream(); v.play();".into()]);
        let id = page.take_video_commands()[0].0;
        let url = page.video_source(id).unwrap().to_string();
        let MediaInput::Ready { video: old, .. } = page.media_snapshot(id, &url, false)
            else { panic!("first snapshot missing") };
        let tail = sequential_fragment(180_000);
        page.execute_js(&[alloc::format!(r#"
            const b=s.sourceBuffers[0];
            b.appendBuffer(new Uint8Array({tail:?}));
            seq.push(s.readyState);
            try {{ b.appendBuffer(new Uint8Array(0)); }} catch (e) {{ seq.push(e.name); }}
        "#)]);
        page.execute_js(&["console.log(seq.join(','),b.buffered.end(0));".into()]);
        assert_eq!(page.js_console().join(" "), "open,start,end,ended,open,InvalidStateError,open,start,end 4");
        assert_eq!(&old[..], &bytes[..]);
        bytes.extend(tail);
        assert_eq!(page.finished_media_duration_ms(id, &url), None);
        let MediaInput::Ready { video, growing: Some(info), .. } = page.media_snapshot(id, &url, false)
            else { panic!("new snapshot missing") };
        assert_eq!(&video[..], &bytes[..]);
        assert_eq!(info.buffered_ms, 4000);
    }

    #[test]
    fn sequential_mp4_offers_a_growing_snapshot_without_a_file_size() {
        let mut bytes = sequential_init();
        bytes.extend(sequential_fragment(0));
        bytes.extend(sequential_fragment(180_000));
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[alloc::format!(r#"
            const v=document.querySelector('video'), s=new MediaSource();
            s.onsourceopen=()=>{{
                const b=s.addSourceBuffer('video/mp4; codecs="avc1.42C01E"');
                b.onupdateend=()=>console.log("range",b.buffered.end(0),v.buffered.end(0),s.readyState);
                b.appendBuffer(new Uint8Array({bytes:?}));
                v.play();
            }};
            v.src=URL.createObjectURL(s);
        "#)]);
        page.run_timers_with_budget(5, 8);
        assert_eq!(page.js_console().join(" "), "range 4 4 open");
        let id = page.take_video_commands()[0].0;
        let url = page.video_source(id).unwrap().to_string();
        let MediaInput::Ready { growing: Some(info), .. } = page.media_snapshot(id, &url, false)
            else { panic!("waiting for the final fragment") };
        assert_eq!((info.video_size, info.buffered_ms), (0, 4000));
        assert_eq!(page.finished_media_duration_ms(id, &url), None);
        page.execute_js(&["s.duration=800; s.endOfStream()".into()]);
        assert_eq!(page.finished_media_duration_ms(id, &url), Some(4000));
        page.execute_js(&["v.currentTime=20".into()]);
        assert_eq!(page.take_video_seek_before(id, Some(3500)), None);
        page.run_timers_with_budget(5, 8);
        page.execute_js(&["v.src=URL.createObjectURL(new MediaSource()); console.log(v.seeking)".into()]);
        page.run_timers_with_budget(5, 8);
        assert_eq!(page.take_video_seek(id), None);
        assert!(page.js_console().join(" ").ends_with("false"));
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_source_checks_codec_fields_and_accepts_bounded_stream_hints() {
    let mut page = WebView::new_headless(300, 240);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[r#"
        const m=new MediaSource(), v=document.querySelector('video');
        const types=[
            'video/webm; codecs="vp09.00.51.08.01.01.01.01.00"; width=640; height=360; framerate=30; bitrate=300000',
            'audio/webm; channels=2; codecs="opus"',
            'video/webm; codecs="vp09.02.51.10.01.09.16.09.00"',
            'video/webm; codecs="vp09.02.51.10.01.09.99.99.00"',
            'video/webm; codecs="vp09.00.10.08.01"',
            'video/webm; codecs="vp09.00.51.10"',
            'video/webm; codecs="vp9"; width=99999',
            'audio/webm; channels=99; codecs="opus"',
            'video/webm; codecs="vp9"; framerate=9999',
            'video/webm; codecs="vp9"; codecs="vp8"',
            'video/webm; codecs="vp9"; cryptoblockformat=subsample',
            'video/mp4; codecs="av01.0.04M.08"',
        ];
        console.log(types.map(t=>Number(MediaSource.isTypeSupported(t))).join(''));
        m.onsourceopen=()=>{
            m.addSourceBuffer(types[0]);m.addSourceBuffer(types[1]);
            console.log(m.sourceBuffers.length);
        };
        v.src=URL.createObjectURL(m);
    "#.into()]);
    page.run_timers_with_budget(5, 8);
    assert_eq!(page.js_console().join(" "), "111000000000 2");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn av1_requires_both_media_and_the_installed_decoder() {
    for (enabled, installed) in [(true, None), (false, Some(true)), (true, Some(false)), (true, Some(true))] {
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(enabled);
        if let Some(available) = installed {
            page.set_av1_decoder_probe(if available { || true } else { || false });
        }
        page.execute_js(&[String::from(
            r#"
            const mime = 'video/mp4; codecs="av01.0.01M.08"';
            const video = document.querySelector("video");
            console.log(video.canPlayType(mime) !== "", MediaSource.isTypeSupported(mime));
            console.log(MediaSource.isTypeSupported("video/mp4; codecs=av01.1.01M.08"),
                        MediaSource.isTypeSupported("video/mp4; codecs=av01.0.01M.10"),
                        MediaSource.isTypeSupported("video/mp4; codecs=av01.0.0M.08"),
                        MediaSource.isTypeSupported("video/mp4; codecs=av01.0.99M.08"));
            console.log(MediaSource.isTypeSupported(mime + "; width=2160; height=3840"),
                        MediaSource.isTypeSupported('video/mp4; codecs="av01.0.01M.08,avc1.42001e"'),
                        MediaSource.isTypeSupported('video/mp4; codecs="avc1.42001e,av01.0.01M.08"'));
            navigator.mediaCapabilities.decodingInfo({type:"media-source",
                video:{contentType:mime,width:2160,height:3840,framerate:20,bitrate:250000}
            }).then(v=>console.log(v.supported));
            navigator.mediaCapabilities.decodingInfo({type:"media-source",
                video:{contentType:mime,width:320,height:180,framerate:20,bitrate:250000}
            }).then(v=>console.log(v.supported));
            "#,
        )]);
        let ok = enabled && installed == Some(true);
        assert_eq!(page.js_console().join(" "), alloc::format!("{ok} {ok} false false false false false false false false {ok}"));
    }
}
