//! JavaScript integration for libwebview — native host object approach.
//!
//! All DOM objects (Element, Document, Window) are created as native
//! JsObject instances in Rust, with native function methods — no JS
//! injection.  This mirrors how real browsers (Chromium/Blink, Gecko)
//! expose the DOM to their JavaScript engines.

mod box_scroll;
mod canvas;
mod handler_attributes;
pub mod media;
mod classlist;
mod created;
mod document;
mod node_iterator;
mod tree_walker;
mod element;
pub(crate) use element::WaitingFrame;
mod computed;
pub(crate) mod forced;
pub(crate) mod form_data;
mod measured;
mod measurement;
mod names;
mod realm;
mod mutation_observer;
mod event_target;
mod fetch;
mod referrer;
mod http;
pub(crate) use http::resolve_from_base;
pub(crate) mod frame_svg;
pub(crate) mod selector;
pub use selector::find_first as query_selector;
mod selection;
mod storage;
mod handlers;
mod style_events;
mod wrappers;
use events::*;
use motion::*;
pub(crate) use motion::{is_transform, stays_in_place};
use pairs::*;
use reading::*;
use timers::*;
use wrappers::Wrappers;
mod late;
mod local;
mod transport;
mod errors;
mod edits;
mod events;
mod motion;
mod owner;
mod pairs;
mod reading;
mod scripts;
mod setup;
mod timers;
mod images;
mod lists;
mod page_scroll;
mod transformed;
mod ready;
mod printing;
pub use printing::PrintJob;
mod keyframes;
mod running;
mod webapi;
pub mod websocket;
pub mod event_source;
pub use event_source::PendingEventSourceConnect;
mod window;
pub use window::popups::BrowsingContext;
mod workers;
pub(crate) mod fonts;
mod own_data;
mod performance;
mod interface;
mod intersection;
mod resize;
mod xhr;
mod xhr_async;
pub use xhr_async::{Loaded, XhrJob};

use created::{RealNodes, VirtualNode, VirtualNodes};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::sync::Arc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use libjs::value::{JsArray, JsObject};
use libjs::vm::{native_ctor_fn, native_fn};
use libjs::{JsEngine, JsValue, Vm};

use crate::css::{Declaration, KeyframeSet};
use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{apply_timing, TimingFunction, TransitionDef};

pub(crate) use late::LateReply;
pub(crate) use element::live_frame::same_origin;
pub use storage::{folder as storage_folder, forget_sessions};
pub use transport::{Destination, FirstPartyCookies, Referrer, ReferrerPolicy, ScriptRequest, ScriptResponse};

/// Optional progressive Fetch transport. The callback receives the
/// response head and an immutable, cumulative prefix of the decoded body.
/// A false return requests immediate cancellation and no retry.
pub type StreamTransport = fn(&ScriptRequest, &mut dyn FnMut(ScriptResponse, &[u8]) -> bool) -> Option<ScriptResponse>;

/// Captured by the embedder at navigation, never read from JS.
#[derive(Clone)]
struct HttpTransport {
    first_party: Option<Arc<dyn FirstPartyCookies>>,
    /// From the response of the document. Its meta elements come on top.
    referrer_policy: transport::ReferrerPolicy,
    xhr: Option<xhr_async::Queue>,
    document_url: String,
    load: Option<fn(&str) -> Option<(u16, Vec<u8>)>>,
    cached: Option<fn(&str) -> Option<(u16, Vec<u8>)>>,
    request: Option<fn(&ScriptRequest) -> Option<ScriptResponse>>,
    streaming: Option<StreamTransport>,
}

const MAX_CONSOLE_MESSAGES: usize = 512;
const MAX_PENDING_TIMERS: usize = 1024;
const JS_TRACE: bool = false;
const DEFAULT_TIMER_CALLBACK_STEP_LIMIT: u64 = u64::MAX;
const DEFAULT_SCRIPT_STEP_LIMIT: u64 = u64::MAX;
const DEFAULT_MAX_SCRIPTS: usize = usize::MAX;
const SURF_IMMEDIATE_SCHEDULER_JS: &str = r#"
(function(){
    function patch(s){
      if (!s || s.__surfImmediateScheduler) return;
      var run = function(cb){ if (typeof cb === 'function') return cb(); return cb; };
      var defer = function(cb){
        if (typeof cb !== 'function') return cb;
        var budget = s.__surfImmediateBudget == null ? 0 : s.__surfImmediateBudget;
        if (budget > 0) {
          s.__surfImmediateBudget = budget - 1;
          return cb();
        }
        if (typeof setImmediate === 'function') return setImmediate(cb);
        if (typeof setTimeout === 'function') return setTimeout(cb, 0);
        return cb();
      };
    var runPri = function(_pri, cb){ return run(cb); };
    s.defer = defer;
    s.deferUserBlockingRunAtCurrentPri_DO_NOT_USE = defer;
    s.scheduleImmediatePriCallback = defer;
    s.scheduleLoggingPriCallback = defer;
    s.scheduleNormalPriCallback = defer;
    s.scheduleSpeculativeCallback = defer;
    s.scheduleUserBlockingPriCallback = defer;
    s.scheduleDelayedCallback_DO_NOT_USE = function(_pri, _delay, cb){ return defer(cb); };
    s.cancelCallback = function(){};
    s.cancelDelayedCallback_DO_NOT_USE = function(){};
    s.getCallbackScheduler = function(){ return defer; };
    s.getUserBlockingRunAtCurrentPriCallbackScheduler_DO_NOT_USE = function(){ return defer; };
    s.runWithPriority = runPri;
    s.runWithPriority_DO_NOT_USE = runPri;
    s.shouldYield = function(){ return false; };
    s.__surfImmediateScheduler = true;
  }
  try {
    if (typeof ifRequireable === 'function') {
      ifRequireable('JSScheduler', patch, function(){});
    } else if (typeof require === 'function') {
      patch(require('JSScheduler'));
    }
  } catch (_e) {}
})();
"#;

const SURF_SERVERJS_DEFINE_FAST_PATH_JS: &str = r#"
(function(){
  try {
    if (typeof require !== 'function' || typeof document === 'undefined') return;
    var ServerJSDefine = require('ServerJSDefine');
    if (!ServerJSDefine || typeof ServerJSDefine.handleDefines !== 'function') return;
    var processed = window.__surfProcessedSjsDefineIndexes || (window.__surfProcessedSjsDefineIndexes = {});
    window.__surfSjsDefineCount = window.__surfSjsDefineCount || 0;
    window.__surfSjsDefineErrors = window.__surfSjsDefineErrors || 0;
    window.__surfSjsFirstDefineError = window.__surfSjsFirstDefineError || '';
    window.__surfSjsDefineAttempts = window.__surfSjsDefineAttempts || 0;
    var scripts = document.querySelectorAll('script[data-sjs]');
    Array.from(scripts).forEach(function(el, index){
      if (processed[index]) return;
      var payload;
      try { payload = JSON.parse(el.textContent || ''); } catch (_e) { return; }
      var didWork = false;
      (payload.require || []).forEach(function(req){
        try {
          if (!req || req[0] === 'qplTimingsServerJS') return;
          if ((req[0] === 'ScheduledServerJS' || req[0] === 'ScheduledServerJSWithCSS') && req[1] === 'handle') {
            var args = req[3] || [];
            args.forEach(function(arg){
              var bbox = arg && arg.__bbox;
              if (bbox && bbox.define && bbox.define.length) {
                window.__surfSjsDefineAttempts += bbox.define.length;
                ServerJSDefine.handleDefines(bbox.define);
                window.__surfSjsDefineCount += bbox.define.length;
                didWork = true;
              }
            });
          } else if (req[0] === 'ScheduledServerJSDefine' && req[1] === 'handleDefines') {
            var args = req[3] || [];
            if (args[0] && args[0].length) {
              window.__surfSjsDefineAttempts += args[0].length;
              ServerJSDefine.handleDefines(args[0], args[1]);
              window.__surfSjsDefineCount += args[0].length;
              didWork = true;
            }
          }
        } catch (_e) {
          window.__surfSjsDefineErrors += 1;
          try {
            if (!window.__surfSjsFirstDefineError && _e && _e.message) window.__surfSjsFirstDefineError = _e.message;
          } catch (_ignored) {}
        }
      });
      if (didWork) processed[index] = true;
    });
  } catch (_e) {
    try { window.__surfSjsDefineErrors = (window.__surfSjsDefineErrors || 0) + 1; } catch (_ignored) {}
    try { if (!window.__surfSjsFirstDefineError && _e && _e.message) window.__surfSjsFirstDefineError = _e.message; } catch (_ignored) {}
  }
})();
"#;

const SURF_SERVERJS_ROOT_FAST_PATH_JS: &str = r#"
(function(){
  try {
    if (typeof require !== 'function' || typeof document === 'undefined') return;
    if (window.__surfRanSjsRootRequire) return;
    var scripts = document.querySelectorAll('script[data-sjs]');
    var rootEntries = [];
    Array.from(scripts).forEach(function(el){
      var payload;
      try { payload = JSON.parse(el.textContent || ''); } catch (_e) { return; }
      (payload.require || []).forEach(function(req){
        if (!req || (req[0] !== 'ScheduledServerJS' && req[0] !== 'ScheduledServerJSWithCSS') || req[1] !== 'handle') return;
        (req[3] || []).forEach(function(arg){
          var bbox = arg && arg.__bbox;
          (bbox && bbox.require || []).forEach(function(entry){
            if (entry && entry[0] === 'CometPlatformRootClient' && entry[1] === 'initialize') {
              rootEntries.push(entry);
            }
          });
        });
      });
    });
    rootEntries.forEach(function(entry){
      var mod = require(entry[0]);
      var fn = mod && mod[entry[1]];
      if (typeof fn === 'function') {
        fn.apply(mod, entry[3] || []);
        window.__surfRanSjsRootRequire = true;
      }
    });
  } catch (_e) {}
})();
"#;

#[derive(Clone, Copy)]
pub struct ScriptExecutionLimits {
    pub max_scripts: usize,
    pub max_script_bytes: Option<usize>,
    pub step_limit: Option<u64>,
}

impl ScriptExecutionLimits {
    /// Embedded scripts start on a network worker that nothing can cancel, so
    /// an endless loop has to come to an end by itself. The budget is for that
    /// alone: consent notices and sign-in forms bring programs of several
    /// megabytes, and one that is cut off leaves an empty frame.
    pub fn for_child_document(max_scripts: usize) -> Self {
        Self {
            max_scripts,
            max_script_bytes: None,
            step_limit: Some(2_000_000_000),
        }
    }
}

impl Default for ScriptExecutionLimits {
    fn default() -> Self {
        ScriptExecutionLimits {
            max_scripts: DEFAULT_MAX_SCRIPTS,
            max_script_bytes: None,
            step_limit: None,
        }
    }
}

fn configured_script_step_limit() -> u64 {
    #[cfg(feature = "host")]
    {
        if let Ok(raw) = std::env::var("LIBJS_SCRIPT_STEP_LIMIT") {
            if let Ok(limit) = raw.parse::<u64>() {
                return limit.max(1_000_000);
            }
        }
    }
    DEFAULT_SCRIPT_STEP_LIMIT
}

fn configured_timer_callback_step_limit() -> u64 {
    #[cfg(feature = "host")]
    {
        if let Ok(raw) = std::env::var("LIBJS_TIMER_CALLBACK_STEP_LIMIT") {
            if let Ok(limit) = raw.parse::<u64>() {
                return limit.max(100_000);
            }
        }
    }
    DEFAULT_TIMER_CALLBACK_STEP_LIMIT
}

macro_rules! js_trace {
    ($($arg:tt)*) => {{
        if JS_TRACE {
            anyos_std::println!("{}", crate::url_privacy::diagnostic(&alloc::format!($($arg)*)));
        }
    }};
}
use js_trace;

#[cfg(feature = "host")]
fn debug_class_mutations_enabled() -> bool {
    libjs::debug_flag!("SURF_DEBUG_CLASS_MUTATIONS")
}

#[cfg(feature = "host")]
fn debug_all_class_mutations_enabled() -> bool {
    std::env::var("SURF_DEBUG_CLASS_MUTATIONS")
        .map(|value| value.eq_ignore_ascii_case("all"))
        .unwrap_or(false)
}

#[cfg(feature = "host")]
fn debug_dom_apply_enabled() -> bool {
    libjs::debug_flag!("SURF_DEBUG_DOM_APPLY")
}

#[cfg(not(feature = "host"))]
fn debug_class_mutations_enabled() -> bool {
    false
}

#[cfg(not(feature = "host"))]
fn debug_all_class_mutations_enabled() -> bool {
    false
}

#[cfg(not(feature = "host"))]
fn debug_dom_apply_enabled() -> bool {
    false
}

// ═══════════════════════════════════════════════════════════
// Property write interception
// ═══════════════════════════════════════════════════════════

// Property hooks do not receive a Vm argument. Scope the active DomBridge
// to this execution turn and thread. Restore the outer bridge on reentry,
// including when a host callback unwinds.
thread_slot!(static HOOK_TARGET: usize);

struct HookScope(Option<usize>);

impl HookScope {
    /// The caller must drop this guard before moving or destroying bridge.
    unsafe fn enter(bridge: *mut DomBridge) -> Self {
        Self(HOOK_TARGET.replace(Some(bridge as usize)))
    }
}

impl Drop for HookScope {
    fn drop(&mut self) {
        HOOK_TARGET.replace(self.0);
    }
}

fn hook_target() -> Option<*mut DomBridge> {
    HOOK_TARGET.with_borrow(|slot| slot.map(|addr| addr as *mut DomBridge))
}

/// Hook called by JsObject::set() on DOM element objects.
/// Records DOM mutations when JS writes to properties like
/// textContent, innerHTML, className, value, etc.
fn dom_property_hook(data: *mut u8, key: &str, value: &JsValue) {
    let mutations = unsafe {
        let Some(target) = hook_target() else { return };
        &mut (*target).mutations
    };
    // Decode node_id from pointer (round-trips correctly for negative i64 on 64-bit).
    let node_id = data as usize as i64;

    match key {
        "currentTime" => {
            if let Some(target) = hook_target() {
                let queue = unsafe { &(*target).media };
                queue.borrow_mut().request_seek(node_id, value.to_number());
            }
        }
        key if key.starts_with("on") && key.len() > 2 => {
            if matches!(value, JsValue::Function(_) | JsValue::Object(_)) {
                let listeners = unsafe {
                    let Some(target) = hook_target() else { return };
                    &mut (*target).event_listeners
                };
                listeners.push(EventListener {
                    node_id: event_listener_node_key(node_id),
                    event: String::from(&key[2..]),
                    callback: value.clone(),
                    inline: true,
                    capture: false,
                    once: false,
                    registration: next_registration(),
                });
            }
        }
        key if key.starts_with("__reactProps$") => {
            // React also stores unchanged props on every render. Replaying
            // className here would discard classList updates from a child
            // widget. Only actual attribute and className writes set classes.
            for (prop_name, attr_name) in [
                ("src", "src"),
                ("srcSet", "srcset"),
                ("alt", "alt"),
                ("decoding", "decoding"),
                ("loading", "loading"),
                ("fetchPriority", "fetchpriority"),
                ("href", "href"),
                ("target", "target"),
                ("rel", "rel"),
                ("title", "title"),
                ("width", "width"),
                ("height", "height"),
                ("max", "max"),
                ("viewBox", "viewBox"),
                ("fill", "fill"),
                ("stroke", "stroke"),
                ("strokeWidth", "strokeWidth"),
                ("strokeLinecap", "strokeLinecap"),
                ("strokeLinejoin", "strokeLinejoin"),
                ("xmlns", "xmlns"),
                ("role", "role"),
                ("aria-hidden", "aria-hidden"),
                ("focusable", "focusable"),
            ] {
                let attr_value = value.get_property(prop_name);
                if !matches!(attr_value, JsValue::Undefined | JsValue::Null) {
                    mutations.push(DomMutation::SetAttribute {
                        node_id,
                        name: String::from(attr_name),
                        value: attr_value.to_js_string(),
                    });
                }
            }
            apply_react_motion_final_styles(node_id, value, mutations);
        }
        // CharacterData.data has a dedicated setter. A data property on an
        // ordinary element may hold a component model, never replace its DOM.
        "textContent" | "innerText" | "nodeValue" => {
            mutations.push(DomMutation::SetTextContent {
                node_id,
                text: value.to_js_string(),
            });
        }
        "innerHTML" => {
            mutations.push(DomMutation::SetInnerHTML {
                node_id,
                html: value.to_js_string(),
            });
        }
        "className" => {
            let mut cls = value.to_js_string();
            if cls.contains("client-js") {
                cls = cls.replace("client-js", "client-nojs");
            }
            if debug_class_mutations_enabled()
                && (debug_all_class_mutations_enabled()
                    || cls.contains("max-w-7xl")
                    || cls.contains("text-center")
                    || cls.contains("relative mx-auto")
                    || cls.contains("max-w-4xl"))
            {
                #[cfg(feature = "host")]
                eprintln!(
                    "[js-dom-debug] className property nid={} value={}",
                    node_id, cls
                );
            }
            // Always emit SetAttribute mutation — for virtual nodes,
            // apply_mutations resolves the ID via id_map.
            mutations.push(DomMutation::SetAttribute {
                node_id: node_id,
                name: String::from("class"),
                value: cls,
            });
        }
        "value" | "src" | "href" | "id" | "name" | "type" | "width" | "height" | "max"
        | "viewBox" | "fill" | "stroke" | "strokeWidth" | "strokeLinecap" | "strokeLinejoin"
        | "xmlns" | "role" | "aria-hidden" | "focusable" | "alt" | "decoding" | "loading"
        | "target" | "rel" | "title" | "download" => {
            mutations.push(DomMutation::SetAttribute {
                node_id,
                name: String::from(key),
                value: value.to_js_string(),
            });
        }
        "srcSet" => {
            mutations.push(DomMutation::SetAttribute {
                node_id,
                name: String::from("srcset"),
                value: value.to_js_string(),
            });
        }
        "fetchPriority" => {
            mutations.push(DomMutation::SetAttribute {
                node_id,
                name: String::from("fetchpriority"),
                value: value.to_js_string(),
            });
        }
        // Ignore internal properties and methods.
        _ => {}
    }
}

// A bare global event method call has no explicit receiver.
fn window_event_receiver(vm: &mut Vm) -> bool {
    let window = vm.get_global("window");
    vm.current_this.is_nullish() || vm.current_this.strict_eq(&window)
}

// The Document wrapper has no element __nodeId. Its event path uses the
// root key, including calls made through EventTarget.prototype.
fn event_target_node_id(vm: &mut Vm) -> i64 {
    let id = this_node_id(vm);
    if id == -9999 && vm.current_this.clone().strict_eq(&vm.get_global("document")) {
        0
    } else {
        id
    }
}

fn event_listener_node_key(node_id: i64) -> usize {
    if node_id >= 0 {
        return node_id as usize;
    }

    // Preserve the window and legacy observer sentinel IDs.
    // Synthetic DOM nodes use negative IDs; keep each one addressable so iframe
    // load listeners do not bleed across distinct frame elements.
    let offset = node_id
        .checked_neg()
        .and_then(|n| n.checked_sub(1))
        .unwrap_or(i64::MAX) as usize;
    usize::MAX.saturating_sub(2).saturating_sub(offset)
}

fn dataset_property_hook(data: *mut u8, key: &str, value: &JsValue) {
    let Some(target) = hook_target() else { return };
    let node_id = data as usize as i64;
    let mut attr = String::from("data-");
    for ch in key.chars() {
        if ch.is_ascii_uppercase() {
            attr.push('-');
            attr.push(ch.to_ascii_lowercase());
        } else {
            attr.push(ch);
        }
    }
    let bridge = unsafe { &mut *target };
    let observers = bridge.observers.clone();
    observers.borrow_mut().write(node_id, &attr, || attribute_in(bridge, node_id, &attr));
    element::queue_attribute(bridge, node_id, attr, value.to_js_string());
}

fn apply_react_motion_final_styles(
    node_id: i64,
    props: &JsValue,
    mutations: &mut Vec<DomMutation>,
) {
    let final_style = {
        let while_in_view = props.get_property("whileInView");
        if while_in_view.is_object() {
            #[cfg(feature = "host")]
            if libjs::debug_flag!("SURF_DEBUG_MOTION_PROPS") {
                eprintln!("[js-dom-debug] motion whileInView nid={}", node_id);
            }
            while_in_view
        } else {
            let animate = props.get_property("animate");
            if animate.is_object() {
                #[cfg(feature = "host")]
                if libjs::debug_flag!("SURF_DEBUG_MOTION_PROPS") {
                    eprintln!("[js-dom-debug] motion animate nid={}", node_id);
                }
                animate
            } else {
                return;
            }
        }
    };

    let opacity = final_style.get_property("opacity");
    let final_opacity = if !opacity.is_undefined() && !opacity.is_null() {
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_MOTION_PROPS") {
            eprintln!(
                "[js-dom-debug] motion opacity nid={} value={}",
                node_id,
                opacity.to_js_string()
            );
        }
        let value = opacity.to_js_string();
        mutations.push(DomMutation::SetStyleProperty {
            node_id,
            property: String::from("opacity"),
            value: value.clone(),
        });
        Some(value)
    } else {
        None
    };

    let x = final_style.get_property("x");
    let y = final_style.get_property("y");
    let final_transform =
        if (!x.is_undefined() && !x.is_null()) || (!y.is_undefined() && !y.is_null()) {
            let tx = if x.is_undefined() || x.is_null() {
                0.0
            } else {
                x.to_number()
            };
            let ty = if y.is_undefined() || y.is_null() {
                0.0
            } else {
                y.to_number()
            };
            let value = alloc::format!("translate({}px, {}px)", tx as i32, ty as i32);
            mutations.push(DomMutation::SetStyleProperty {
                node_id,
                property: String::from("transform"),
                value: value.clone(),
            });
            Some(value)
        } else {
            None
        };

    if final_opacity.is_some() || final_transform.is_some() {
        let final_styles = unsafe {
            hook_target().map(|target| &mut (*target).motion_final_styles)
        };
        if let Some(final_styles) = final_styles {
            if let Some(existing) = final_styles
                .iter_mut()
                .find(|entry| entry.node_id == node_id)
            {
                if final_opacity.is_some() {
                    existing.opacity = final_opacity;
                }
                if final_transform.is_some() {
                    existing.transform = final_transform;
                }
            } else {
                final_styles.push(MotionFinalStyle {
                    node_id,
                    opacity: final_opacity,
                    transform: final_transform,
                });
            }
        }
    }
}

pub(super) fn motion_final_style_value(node_id: i64, property: &str) -> Option<String> {
    let final_styles = unsafe {
        &(*hook_target()?).motion_final_styles
    };
    let entry = final_styles.iter().find(|entry| entry.node_id == node_id)?;
    match property {
        "opacity" => entry.opacity.clone(),
        "transform" => entry.transform.clone(),
        _ => None,
    }
}

// ═══════════════════════════════════════════════════════════
// DomBridge — stored in vm.userdata so native fns can reach the DOM
// ═══════════════════════════════════════════════════════════

/// One physical primary mouse per document. Hold arena indices only, so a
/// captured element cannot keep its JS wrapper or a previous document alive.
#[derive(Clone, Copy, Default)]
pub(super) struct MousePointer {
    pub suppress_mouse: bool,
    pub pressed: bool,
    pub capture: Option<usize>,
}

struct DomBridge {
    dom: *const Dom,
    /// Everything that scripts changed since the page took over changes last,
    /// also in earlier callbacks of the same round.
    mutations: Vec<DomMutation>,
    /// The same changes, prepared for queries.
    pending: core::cell::RefCell<alloc::rc::Rc<selector::Pending>>,
    /// Whether the committed document has a `<base>`.
    base: core::cell::OnceCell<bool>,
    event_listeners: Vec<EventListener>,
    installed_event_listeners: *const Vec<EventListener>,
    /// document.activeElement, noted for queries that ask for the focus.
    focus: Option<i64>,
    /// Counter for virtual (createElement'd) node IDs: -1, -2, -3, …
    next_virtual_id: i64,
    /// Virtual nodes created by createElement.
    virtual_nodes: VirtualNodes,
    /// Persistent mapping from JS virtual node IDs to real DOM node IDs.
    real_node_ids: RealNodes,
    // JS identity for script-visible elements. Libraries keep private state
    // and event delegation metadata on the DOM object itself.
    geometry: Arc<Geometry>,
    prepared: computed::Prepared,
    /// Sticky boxes and how far scrolling has moved them.
    stuck: Arc<Vec<(usize, i32)>>,
    measurement: measurement::PendingLayout,
    forced: forced::Turn,
    completed_animations: Vec<(NodeId, String, Vec<Declaration>)>,
    sheet_cache: Option<(usize, Vec<i64>)>,
    pub(super) mouse_pointer: Rc<Cell<MousePointer>>,
    media: Rc<RefCell<media::Queue>>,
    image_sizes: images::Sizes,
    history: Rc<RefCell<History>>,
    abort_links: Rc<RefCell<window::abort::Links>>,
    intersections: Rc<RefCell<intersection::Observers>>,
    observers: Rc<RefCell<mutation_observer::Queue>>,
    canvases: Rc<RefCell<BTreeMap<i64, canvas::Surface>>>,
    workers: Rc<RefCell<workers::Workers>>,
    pub(crate) fonts: Rc<RefCell<fonts::Fonts>>,
    element_wrappers: Wrappers,
    live_frames: BTreeMap<usize, element::live_frame::LiveFrame>,
    popup: Option<window::popups::Page>,
    printing: printing::Requests,
    parent_messages: Option<element::live_frame::messages::Outbox>,
    /// Documents without a browsing context exist.
    has_documents: bool,
    /// Pending HTTP requests from XHR / fetch.
    http_get: Option<HttpTransport>,
    pending_http_requests: Vec<PendingHttpRequest>,
    /// Pending page navigations requested by JavaScript.
    pending_navigation_requests: Vec<PendingNavigationRequest>,
    /// Pending timers (setTimeout / setInterval).
    timers: Vec<PendingTimer>,
    /// Includes IDs scheduled in previous script turns or in this tick's
    /// detached list of due callbacks.
    cancelled_timers: Vec<u32>,
    /// Pending Web Animations started from Element.animate().
    pending_style_animations: Vec<StyleAnimation>,
    /// Final visible styles inferred from React/Framer motion props.
    motion_final_styles: Vec<MotionFinalStyle>,
    /// Next timer ID.
    next_timer_id: u32,
    /// Set by `stopPropagation()` — halts moving to the next node, but
    /// remaining listeners on the *current* node still fire.
    propagation_stopped: bool,
    /// Set by `stopImmediatePropagation()` — halts all further listeners,
    /// including remaining ones on the current node.
    immediate_stopped: bool,
    event_sources: Rc<RefCell<event_source::EventSources>>,
    sockets: Rc<RefCell<websocket::Sockets>>,
    /// Registrations removed in this turn, including those consumed by once.
    remove_listeners: BTreeSet<u64>,
}

impl DomBridge {
    fn dom(&self) -> &Dom {
        unsafe { &*self.dom }
    }

    fn alloc_virtual_id(&mut self) -> i64 {
        // -9999 marks detached wrappers with no backing arena node.
        if self.next_virtual_id == -9999 {
            self.next_virtual_id -= 1;
        }
        let id = self.next_virtual_id;
        self.next_virtual_id -= 1;
        id
    }

    fn get_virtual(&self, id: i64) -> Option<&VirtualNode> {
        self.virtual_nodes.find(id)
    }

    fn get_virtual_mut(&mut self, id: i64) -> Option<&mut VirtualNode> {
        self.virtual_nodes.find_mut(id)
    }

    fn resolve_node_id(&self, id: i64) -> Option<usize> {
        if id >= 0 {
            Some(id as usize)
        } else {
            self.real_node_ids.get(id)
        }
    }

    fn installed_event_listeners(&self) -> &[EventListener] {
        if self.installed_event_listeners.is_null() {
            &[]
        } else {
            unsafe { &*self.installed_event_listeners }
        }
    }
}

fn new_engine() -> JsEngine {
    let mut engine = JsEngine::new();
    engine.vm().microtask_checkpoint = Some(|vm| {
        // Helper scripts also run without a document. Only a bridge that is
        // entered right now is valid.
        if !vm.userdata.is_null() && hook_target() == Some(vm.userdata as *mut DomBridge) {
            element::live_frame::microtask_checkpoint(vm);
        }
    });
    engine
}

/// Retrieve the DomBridge from vm.userdata.
fn get_bridge(vm: &mut Vm) -> Option<&mut DomBridge> {
    let ptr = vm.userdata;
    if ptr.is_null() {
        return None;
    }
    unsafe { Some(&mut *(ptr as *mut DomBridge)) }
}

// ═══════════════════════════════════════════════════════════
// Public types
// ═══════════════════════════════════════════════════════════

/// Keep pending measurement and committed markup on the same tag and
/// attribute representation, including author-defined element names.
fn virtual_element_type(tag: &str, attrs: Vec<(String, String)>) -> NodeType {
    let real_tag = Tag::from_str(tag);
    let mut attrs: Vec<crate::dom::Attr> = attrs.into_iter()
        .map(|(name, value)| crate::dom::Attr { name, value })
        .collect();
    if real_tag == Tag::Unknown && attrs.iter().all(|a| a.name != "\x00") {
        attrs.push(crate::dom::Attr {
            name: String::from("\x00"),
            value: tag.to_ascii_lowercase(),
        });
    }
    NodeType::Element { tag: real_tag, attrs }
}

#[derive(Clone)]
struct MotionFinalStyle {
    node_id: i64,
    opacity: Option<String>,
    transform: Option<String>,
}

/// A recorded DOM mutation from JavaScript.
#[derive(Clone)]
pub enum DomMutation {
    /// A CSSOM edit invalidates the cascade without touching style text nodes.
    StyleSheetChanged,
    PromoteDialog { node_id: i64 },
    RememberRadioFocus { node_id: i64 },
    SetAttribute {
        node_id: i64,
        name: String,
        value: String,
    },
    SetTextContent {
        node_id: i64,
        text: String,
    },
    RemoveAttribute {
        node_id: i64,
        name: String,
    },
    CreateElement {
        virtual_id: i64,
        tag: String,
    },
    CreateComment { virtual_id: i64, text: String },
    CreateTextNode {
        virtual_id: i64,
        text: String,
    },
    AppendChild {
        parent_id: i64,
        child_id: i64,
    },
    RemoveChild {
        parent_id: i64,
        child_id: i64,
    },
    InsertBefore {
        parent_id: i64,
        new_child_id: i64,
        ref_child_id: i64,
    },
    ReplaceChild {
        parent_id: i64,
        new_child_id: i64,
        old_child_id: i64,
    },
    RemoveNode {
        node_id: i64,
    },
    SetInnerHTML {
        node_id: i64,
        html: String,
    },
    /// Replace the element itself with the parsed HTML fragment
    /// (W3C DOM Parsing §3, `outerHTML` setter).
    SetOuterHTML {
        node_id: i64,
        html: String,
    },
    SetStyleProperty {
        node_id: i64,
        property: String,
        value: String,
    },
    /// A `document.cookie = "..."` assignment from JavaScript.
    /// The host application should parse this Set-Cookie string and update its
    /// cookie jar accordingly.
    SetCookie {
        value: String,
    },
    /// Set the vertical scroll offset on an overflow container (JS `element.scrollTop = n`).
    SetScrollTop {
        node_id: i64,
        value: i32,
        smooth: Option<bool>,
    },
    /// Set the horizontal scroll offset on an overflow container (JS `element.scrollLeft = n`).
    SetScrollLeft {
        node_id: i64,
        value: i32,
        smooth: Option<bool>,
    },
    /// JS `form.submit()` — programmatic form submission.
    FormSubmit {
        form_node_id: usize,
    },
    /// A click asks for the files of an `<input type="file">`.
    ChooseFiles {
        node_id: usize,
    },
    /// JS `form.reset()` — programmatic form reset.
    FormReset {
        form_node_id: usize,
    },
}

#[derive(Clone)]
pub struct StyleAnimation {
    handle: JsValue,
    promise: JsValue,
    original_opacity: String,
    original_transform: String,
    pub node_id: i64,
    pub duration_ms: u64,
    pub delay_ms: u64,
    pub elapsed_ms: u64,
    pub iterations: u32,
    pub fill_forwards: bool,
    pub from_opacity: Option<f32>,
    pub to_opacity: Option<f32>,
    pub from_transform: Option<String>,
    pub to_transform: Option<String>,
}

/// A pending HTTP request from XMLHttpRequest / fetch.
#[derive(Clone)]
pub struct PendingHttpRequest {
    pub id: u64,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

mod history;
use history::History;

/// A page navigation requested by JavaScript.
#[derive(Clone)]
pub struct PendingNavigationRequest {
    pub url: String,
    pub replace: bool,
    /// The link asks for a file instead of a page.
    pub download: Option<Download>,
}

/// What a link with a `download` attribute asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// Suggested by the page, may be empty.
    pub name: String,
    /// Content of a `blob:` address. Pages release it right after the click.
    pub data: Option<Vec<u8>>,
}

/// An event listener registered from JavaScript.
///
/// `capture` corresponds to the third argument of `addEventListener()`:
/// - `true`  → listener fires during the capture phase (root → target).
/// - `false` → listener fires during the bubble phase  (target → root).
#[derive(Clone)]
pub struct EventListener {
    pub node_id: usize,
    pub event: String,
    pub callback: JsValue,
    pub inline: bool,
    /// True when registered with `{ capture: true }` or a bare `true` third arg.
    pub capture: bool,
    once: bool,
    registration: u64,
}

// Snapshot identity must survive reentrant dispatch. Re-adding the same
// function during a callback creates a different registration.
fn next_registration() -> u64 {
    use core::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl DomBridge {
    /// The listeners of one node, in the order of their registration.
    fn listeners_of(&self, node_id: usize) -> impl Iterator<Item = &EventListener> {
        self.installed_event_listeners().iter().chain(self.event_listeners.iter())
            .filter(move |l| l.node_id == node_id && !self.remove_listeners.contains(&l.registration))
    }

    /// A dispatch under way still finds the registration among the removed.
    fn remove_listener(&mut self, registration: u64) {
        self.remove_listeners.insert(registration);
        // The newest are removed most often.
        if let Some(at) = self.event_listeners.iter().rposition(|l| l.registration == registration) {
            self.event_listeners.remove(at);
        }
    }

    fn register_listener(&mut self, node_id: usize, event: String, callback: JsValue, capture: bool, once: bool) {
        if !matches!(callback, JsValue::Function(_) | JsValue::Object(_)) ||
            self.listeners_of(node_id).any(|l| l.capture == capture
                && !l.inline && l.event == event && l.callback.strict_eq(&callback))
        {
            return;
        }
        self.event_listeners.push(EventListener {
            node_id, event, callback, capture, once, inline: false,
            registration: next_registration(),
        });
    }
}

impl EventListener {
    fn invoke(&self, vm: &mut Vm, event: &JsValue, target: &JsValue) {
        if let Some(bridge) = get_bridge(vm) {
            if bridge.remove_listeners.contains(&self.registration) {
                return;
            }
            if self.once {
                bridge.remove_listener(self.registration);
            }
        }
        let answer = call_event_listener(vm, &self.callback, event, target);
        // An event handler, unlike a listener, may refuse by its answer.
        if self.inline && matches!(answer, JsValue::Bool(false)) && event.get_property("cancelable").to_boolean() {
            event.set_property("defaultPrevented".into(), JsValue::Bool(true));
        }
    }

    fn on_path(&self, path: &[usize], event: &str) -> bool {
        self.event == event && (self.node_id == usize::MAX || path.contains(&self.node_id))
    }
}

/// Legacy load dispatch uses the document as target even on the window.
/// The already-loaded document delivers these callbacks during registration.
fn call_ready_listener(
    vm: &mut Vm,
    callback: &JsValue,
    name: &str,
    on_window: bool,
    capture: bool,
) {
    let document = vm.get_global("document");
    let current = if on_window { vm.get_global("window") } else { document.clone() };
    let bubbles = name == "DOMContentLoaded";
    let phase = match (on_window && bubbles, capture) {
        (true, true) => 1.,
        (true, false) => 3.,
        _ => 2.,
    };
    let evt = build_event_object(vm, name, &EventData::None, document, bubbles, false);
    if let (JsValue::Object(o), JsValue::Function(ctor)) = (&evt, vm.get_global("Event")) {
        o.borrow_mut().prototype = ctor.borrow().prototype.clone();
    }
    evt.set_property("currentTarget".into(), current.clone());
    evt.set_property("eventPhase".into(), JsValue::Number(phase));
    evt.set_property("composed".into(), JsValue::Bool(false));
    // Keep nested dispatch independent from a surrounding click or key event.
    let saved = get_bridge(vm).map(|b| (b.propagation_stopped, b.immediate_stopped));
    call_event_listener(vm, callback, &evt, &current);
    if let (Some(b), Some(flags)) = (get_bridge(vm), saved) {
        (b.propagation_stopped, b.immediate_stopped) = flags;
    }
    evt.set_property("currentTarget".into(), JsValue::Null);
    evt.set_property("eventPhase".into(), JsValue::Number(0.));
}

fn call_event_listener(vm: &mut Vm, callback: &JsValue, evt: &JsValue, current_target: &JsValue) -> JsValue {
    let answer = match callback {
        JsValue::Function(_) => {
            vm.call_value(callback, &[evt.clone()], current_target.clone())
        }
        JsValue::Object(_) => {
            let handler = callback.get_property("handleEvent");
            if let JsValue::Function(_) = handler {
                vm.call_value(&handler, &[evt.clone()], callback.clone());
            }
            JsValue::Undefined
        }
        _ => JsValue::Undefined,
    };
    errors::settle(vm, "listener");
    answer
}

// ═══════════════════════════════════════════════════════════
// EventData — typed event payload (W3C DOM Events Level 3)
// ═══════════════════════════════════════════════════════════

/// Event-specific properties passed to [`JsRuntime::dispatch_event`].
///
/// Each variant maps directly to the matching W3C interface:
/// - [`EventData::Mouse`]   → [MouseEvent](https://www.w3.org/TR/uievents/#mouseevent)
/// - [`EventData::Keyboard`] → [KeyboardEvent](https://www.w3.org/TR/uievents/#keyboardevent)
/// - [`EventData::Input`]   → [InputEvent](https://www.w3.org/TR/input-events-2/)
/// - [`EventData::Focus`]   → [FocusEvent](https://www.w3.org/TR/uievents/#focusevent)
/// - [`EventData::Wheel`]   → [WheelEvent](https://www.w3.org/TR/uievents/#wheelevent)
/// - [`EventData::Pointer`] → [PointerEvent](https://www.w3.org/TR/pointerevents3/)
#[derive(Clone)]
pub enum EventData {
    /// Local dialog form submission. An implicit submission has no button.
    DialogSubmit { submitter: Option<i64> },
    /// Submission of any other form, with the button that started it.
    Submit { submitter: Option<i64> },
    /// The user moved the focus to a control, or away from it. Fires the
    /// focus events instead of the named one.
    MoveFocus { to: bool },
    /// Plain Event — no extra properties.
    None,
    /// MouseEvent (click, mousedown, mouseup, mousemove, mouseover, mouseout, mouseenter, mouseleave).
    Mouse {
        client_x: f64,
        client_y: f64,
        page_x: f64,
        page_y: f64,
        screen_x: f64,
        screen_y: f64,
        offset_x: f64,
        offset_y: f64,
        /// Where the mouse came from or goes to.
        related: Option<usize>,
        /// 0=main, 1=aux, 2=secondary
        button: u8,
        /// Bitmask of currently pressed buttons.
        buttons: u8,
        ctrl_key: bool,
        shift_key: bool,
        alt_key: bool,
        meta_key: bool,
        /// Number of presses in a row.
        detail: u32,
    },
    /// KeyboardEvent (keydown, keyup, keypress).
    Keyboard {
        /// Printable character or key name per W3C key values spec.
        key: String,
        /// Physical key code (e.g. "KeyA", "ArrowLeft").
        code: String,
        /// Legacy keyCode for compatibility.
        key_code: u32,
        /// Legacy which (same as key_code for most keys).
        which: u32,
        /// Legacy charCode (only meaningful for keypress).
        char_code: u32,
        ctrl_key: bool,
        shift_key: bool,
        alt_key: bool,
        meta_key: bool,
        /// True when the key is held down and auto-repeat fires.
        repeat: bool,
        is_composing: bool,
    },
    /// InputEvent (input, beforeinput).
    Input {
        /// The inserted/deleted characters, or None for non-printable actions.
        data: Option<String>,
        /// W3C inputType (e.g. "insertText", "deleteContentBackward").
        input_type: String,
        is_composing: bool,
    },
    /// FocusEvent (focus, blur, focusin, focusout).
    Focus {
        /// node_id of the element losing/gaining focus, if any.
        related_target_id: Option<usize>,
    },
    /// WheelEvent (wheel).
    Wheel {
        delta_x: f64,
        delta_y: f64,
        delta_z: f64,
        /// 0=pixel, 1=line, 2=page
        delta_mode: u32,
        client_x: f64,
        client_y: f64,
        ctrl_key: bool,
        shift_key: bool,
        alt_key: bool,
        meta_key: bool,
    },
    /// PointerEvent (pointerdown, pointerup, pointermove, etc.).
    Pointer {
        client_x: f64,
        client_y: f64,
        page_x: f64,
        page_y: f64,
        screen_x: f64,
        screen_y: f64,
        pointer_id: i32,
        /// "mouse", "pen", or "touch".
        pointer_type: String,
        pressure: f64,
        tilt_x: f64,
        tilt_y: f64,
        is_primary: bool,
        related: Option<usize>,
        button: i16,
        buttons: u8,
        ctrl_key: bool,
        shift_key: bool,
        alt_key: bool,
        meta_key: bool,
    },
    /// TransitionEvent or AnimationEvent.
    Style { transition: bool, name: String, elapsed_ms: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TimerKind {
    Ordinary,
    AnimationFrame,
    /// Optional timeout in milliseconds (zero means no timeout).
    Idle(u32),
}

impl TimerKind {
    fn idle_timeout(self, elapsed: u64) -> Option<bool> {
        match self {
            Self::Idle(ms) => Some(ms > 0 && elapsed >= ms as u64),
            _ => None,
        }
    }
}

/// A pending timer or scheduled browser callback.
#[derive(Clone)]
pub struct PendingTimer {
    pub id: u32,
    pub callback: JsValue,
    /// `this` value used when invoking the callback.
    pub this_arg: JsValue,
    /// Arguments passed to the callback when the timer fires.
    pub args: Vec<JsValue>,
    pub delay_ms: u64,
    pub repeat: bool,
    /// Accumulated time since creation/last fire.
    pub elapsed_ms: u64,
    pub kind: TimerKind,
}

/// A script entry found in the DOM — either inline text or an external URL.
#[derive(Clone)]
pub enum ScriptMode {
    Blocking,
    Defer,
    Async,
    Module,
}

/// Stands in for the text of a script that could not be fetched. Its element
/// gets `error`. No script consists of this character.
pub const FAILED_SCRIPT: &str = "\0";

#[derive(Clone)]
pub enum ScriptEntry {
    /// Inline `<script>` with text content.
    Inline { text: String, mode: ScriptMode },
    /// External `<script src="url">` — the host must fetch the URL and provide the text.
    External { src: String, mode: ScriptMode },
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn skip_js_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\n' | b'\r' | b'\t' | 0x0c => i += 1,
            _ => break,
        }
    }
    i
}

fn parse_quoted_js_string(bytes: &[u8], mut i: usize) -> Option<(String, usize)> {
    if i >= bytes.len() || (bytes[i] != b'\'' && bytes[i] != b'"') {
        return None;
    }
    let quote = bytes[i];
    i += 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == quote {
            return Some((out, i + 1));
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            out.push(bytes[i] as char);
        } else {
            out.push(b as char);
        }
        i += 1;
    }
    None
}

/// The position after the string that starts at `i`.
fn skip_quoted(bytes: &[u8], mut i: usize) -> usize {
    let quote = bytes[i];
    i += 1;
    while i < bytes.len() && bytes[i] != quote {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    i + 1
}

/// Skip template text up to its end or into the next `${`.
fn skip_template_text(bytes: &[u8], mut i: usize, templates: &mut Vec<usize>) -> usize {
    while i < bytes.len() {
        match bytes[i] {
            b'`' => return i + 1,
            b'$' if bytes.get(i + 1) == Some(&b'{') => {
                templates.push(0);
                return i + 2;
            }
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    i
}

/// Whether a slash follows something that cannot end an operand.
fn regex_may_start(bytes: &[u8], i: usize) -> bool {
    let Some(end) = bytes[..i].iter().rposition(|b| !b.is_ascii_whitespace()) else { return true };
    if !is_ident_byte(bytes[end]) {
        return !matches!(bytes[end], b')' | b']' | b'}' | b'"' | b'\'' | b'`');
    }
    let start = bytes[..end].iter().rposition(|b| !is_ident_byte(*b)).map_or(0, |at| at + 1);
    matches!(&bytes[start..=end], b"return" | b"typeof" | b"case" | b"in" | b"of" | b"void" | b"delete" | b"else" | b"do"
        | b"throw" | b"new" | b"instanceof" | b"yield" | b"await")
}

fn skip_regex(bytes: &[u8], start: usize) -> usize {
    let (mut i, mut class) = (start + 1, false);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return i + 1,
            // Not a regular expression after all.
            b'\n' => return start + 1,
            _ => {}
        }
        i += 1;
    }
    start + 1
}

fn push_unique_spec(specs: &mut Vec<String>, spec: String) {
    if !spec.is_empty() && !specs.iter().any(|s| s == &spec) {
        specs.push(spec);
    }
}

fn bytes_start_with(bytes: &[u8], i: usize, pat: &[u8]) -> bool {
    i + pat.len() <= bytes.len() && &bytes[i..i + pat.len()] == pat
}

fn is_prefetchable_module_specifier(spec: &str) -> bool {
    let s = spec.trim();
    if s.is_empty() {
        return false;
    }
    // All others are names that only an import map can resolve.
    s.starts_with("./")
        || s.starts_with("../")
        || s.starts_with('/')
        || s.starts_with("http://")
        || s.starts_with("https://")
        || s.starts_with("data:")
        || s.starts_with("blob:")
}

/// Extract simple static/dynamic ES module specifiers from a script.
///
/// This is intentionally conservative and string-aware enough for bundled
/// browser code (`import{...}from"chunk.js"`, `import "chunk.js"`,
/// `export{...}from"chunk.js"`). Dynamic `import("chunk.js")` is deliberately
/// handled by [`extract_module_specifiers_for_page_with_page_id`] because large
/// Vite/Vike manifests contain hundreds of lazy route chunks that must not be
/// fetched eagerly. The real parser still
/// owns JS semantics; this helper only lets hosts prefetch module chunks before
/// `__import__()` resolves them.
pub fn extract_module_specifiers(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut specs = Vec::new();
    let mut i = 0usize;
    // Open braces inside of every `${` that is not closed yet.
    let mut templates: Vec<usize> = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => i = skip_quoted(bytes, i),
            b'`' => i = skip_template_text(bytes, i + 1, &mut templates),
            b'{' => {
                if let Some(depth) = templates.last_mut() {
                    *depth += 1;
                }
                i += 1;
            }
            b'}' => match templates.last_mut() {
                // The end of `${`: the text of the template goes on.
                Some(0) => {
                    templates.pop();
                    i = skip_template_text(bytes, i + 1, &mut templates);
                }
                depth => {
                    if let Some(depth) = depth {
                        *depth -= 1;
                    }
                    i += 1;
                }
            },
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = core::cmp::min(i + 2, bytes.len());
            }
            b'/' if regex_may_start(bytes, i) => i = skip_regex(bytes, i),
            b'i' if bytes_start_with(bytes, i, b"import")
                && (i == 0 || !is_ident_byte(bytes[i - 1]))
                && (i + 6 >= bytes.len() || !is_ident_byte(bytes[i + 6])) =>
            {
                let j = skip_js_ws(bytes, i + 6);
                if j < bytes.len() && matches!(bytes[j], b'(' | b'.') {
                    // Dynamic import: runtime-triggered. Do not eagerly
                    // prefetch here; the page-aware scanner below narrows it
                    // to the current route when possible.
                } else if let Some((spec, end)) = parse_quoted_js_string(bytes, j) {
                    push_unique_spec(&mut specs, spec);
                    i = end;
                    continue;
                } else if let Some((spec, end)) = import_source(bytes, j) {
                    push_unique_spec(&mut specs, spec);
                    i = end;
                    continue;
                }
                i += 1;
            }
            b'e' if bytes_start_with(bytes, i, b"export")
                && (i == 0 || !is_ident_byte(bytes[i - 1]))
                && (i + 6 >= bytes.len() || !is_ident_byte(bytes[i + 6])) =>
            {
                let j = skip_js_ws(bytes, i + 6);
                if let Some((spec, end)) = import_source(bytes, j).filter(|_| matches!(bytes[j], b'{' | b'*')) {
                    push_unique_spec(&mut specs, spec);
                    i = end;
                    continue;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    specs
}

/// The module after `from`, where `at` is the start of the names in front of
/// it. They may take several lines.
fn import_source(bytes: &[u8], mut at: usize) -> Option<(String, usize)> {
    loop {
        at = skip_js_ws(bytes, at);
        match *bytes.get(at)? {
            b'{' | b'}' | b',' | b'*' => at += 1,
            b'\'' | b'"' => at = skip_quoted(bytes, at),
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at += bytes[at..].iter().position(|&byte| byte == b'\n')?;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at += 4 + bytes[at + 2..].windows(2).position(|end| end == b"*/")?;
            }
            byte if is_ident_byte(byte) || byte >= 0x80 || byte == b'\\' => {
                let start = at;
                while bytes.get(at).is_some_and(|&byte| is_ident_byte(byte) || byte >= 0x80 || byte == b'\\') {
                    at += 1;
                }
                if bytes[start..at] == *b"from" {
                    if let Some(found) = parse_quoted_js_string(bytes, skip_js_ws(bytes, at)) {
                        return Some(found);
                    }
                }
            }
            _ => return None,
        }
    }
}

/// Extract module specifiers for a concrete page load.
///
/// This includes the conservative static scan plus a contextual dynamic import
/// fallback for generated route bundles. We intentionally avoid returning every
/// lazy route chunk from large Vite/Vike manifests because that blocks Surf on
/// hundreds of unrelated downloads before the page can hydrate.
pub fn extract_module_specifiers_for_page(source: &str, page_url: &str) -> Vec<String> {
    extract_module_specifiers_for_page_with_page_id(source, page_url, None)
}

pub fn extract_module_specifiers_for_page_with_page_id(
    source: &str,
    page_url: &str,
    current_page_id: Option<&str>,
) -> Vec<String> {
    let mut specs = extract_module_specifiers(source);
    let bytes = source.as_bytes();
    let _ = page_url;
    let page_module_key = current_page_id.and_then(page_id_module_key);
    let mut dynamic_specs = Vec::new();
    let mut j = 0usize;
    while j < bytes.len() {
        if bytes_start_with(bytes, j, b"import")
            && (j == 0 || !is_ident_byte(bytes[j - 1]))
            && (j + 6 >= bytes.len() || !is_ident_byte(bytes[j + 6]))
        {
            let mut k = skip_js_ws(bytes, j + 6);
            if k < bytes.len() && bytes[k] == b'(' {
                k = skip_js_ws(bytes, k + 1);
                if let Some((spec, end)) = parse_quoted_js_string(bytes, k) {
                    if is_prefetchable_module_specifier(&spec)
                        && !dynamic_specs.iter().any(|s| s == &spec)
                    {
                        dynamic_specs.push(spec);
                    }
                    j = end;
                    continue;
                }
            }
        }
        j += 1;
    }

    if let Some(page_module_key) = page_module_key {
        for spec in dynamic_specs {
            if spec.contains(&page_module_key) {
                push_unique_spec(&mut specs, spec);
            }
        }
    } else if dynamic_specs.len() <= 32 {
        for spec in dynamic_specs {
            push_unique_spec(&mut specs, spec);
        }
    } else {
        // Large Vite/Vike manifests list every lazy route as `import(...)`.
        // Browsers do not prefetch those blindly; they use `modulepreload`
        // links plus the runtime-selected route. If we cannot determine the
        // current page id, keep dynamic imports lazy instead of flooding the
        // network/JS queues with hundreds of unrelated route chunks.
    }
    specs
}

pub fn extract_modulepreload_links_from_dom(dom: &crate::dom::Dom) -> Vec<String> {
    let mut links = Vec::new();
    for (node_id, _) in dom.nodes.iter().enumerate() {
        if !dom.has_tag_name(node_id, "link") {
            continue;
        }
        let rel = dom.attr(node_id, "rel").unwrap_or("");
        if !rel
            .split_ascii_whitespace()
            .any(|token| token.eq_ignore_ascii_case("modulepreload"))
        {
            continue;
        }
        let Some(href) = dom.attr(node_id, "href") else {
            continue;
        };
        if href.is_empty() || links.iter().any(|existing| existing == href) {
            continue;
        }
        links.push(String::from(href));
    }
    links
}

pub fn extract_vike_page_id_from_dom(dom: &crate::dom::Dom) -> Option<String> {
    for (node_id, _) in dom.nodes.iter().enumerate() {
        if !dom.has_tag_name(node_id, "script") {
            continue;
        }
        if dom.attr(node_id, "id") != Some("vike_pageContext") {
            continue;
        }
        let text = dom.text_content(node_id);
        if let Some(page_id) = extract_json_string_field(&text, "pageId") {
            return Some(page_id.replace("\\/", "/"));
        }
    }
    None
}

fn extract_json_string_field(source: &str, key: &str) -> Option<String> {
    let needle = alloc::format!("\"{}\"", key);
    let key_pos = source.find(&needle)?;
    let after_key = &source[key_pos + needle.len()..];
    let colon = after_key.find(':')?;
    let mut rest = after_key[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    rest = &rest[1..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push('\\');
                    out.push(next);
                }
            }
            _ => out.push(ch),
        }
    }
    None
}

fn page_id_module_key(page_id: &str) -> Option<String> {
    let page_id = page_id.trim().trim_start_matches('/');
    if page_id.is_empty()
        || page_id
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_')))
    {
        return None;
    }
    Some(page_id.replace('/', "_"))
}

// ═══════════════════════════════════════════════════════════
// JsRuntime — public API
// ═══════════════════════════════════════════════════════════

/// A running CSS `@keyframes` animation for one DOM node.
pub struct ActiveAnimation {
    pub node_id: NodeId,
    /// Name of the `@keyframes` block.
    pub keyframe_name: String,
    pub duration_ms: u32,
    pub timing: TimingFunction,
    pub delay_ms: u32,
    /// 0 = infinite.
    pub iteration_count: u32,
    pub alternate: bool,
    pub reverse: bool,
    pub fill_backwards: bool,
    pub fill_forwards: bool,
    /// Elapsed time since the animation was registered, including delay.
    pub elapsed_ms: u64,
    /// Current iteration number (0-based).
    pub current_iteration: u32,
    /// Whether the delay is over and the start was reported.
    pub started: bool,
}

/// A running CSS transition for one property on one DOM node.
#[derive(Clone)]
pub struct ActiveTransition {
    pub node_id: NodeId,
    /// CSS property name (e.g. `"opacity"`, `"color"`).
    pub property: String,
    pub duration_ms: u32,
    pub timing: TimingFunction,
    pub delay_ms: u32,
    pub elapsed_ms: u64,
    pub started: bool,
    /// Declarations that represent the *from* state of the property.
    pub from_decl: Option<Declaration>,
    /// Declarations that represent the *to* state of the property.
    pub to_decl: Declaration,
}

#[derive(Default)]
struct Arrivals {
    /// Name and text of each module.
    modules: Vec<(String, String)>,
    /// Link, address, kind and success of each loaded link.
    sheets: Vec<(usize, String, &'static str, bool)>,
}

pub struct JsRuntime {
    pub(crate) storages: storage::Areas,
    stand_in: Option<Arrivals>,
    // Worker handoff installs a temporary empty runtime. Do not initialize
    // hundreds of builtins each time the UI pumps a timer callback.
    engine: core::cell::LazyCell<JsEngine>,
    pub console: Vec<String>,
    pub mutations: Vec<DomMutation>,
    /// Virtual DOM nodes created by JS but not yet inserted into real DOM.
    virtual_nodes: VirtualNodes,
    next_virtual_id: i64,
    real_node_ids: RealNodes,
    // JS identity for script-visible elements. Libraries keep private state
    // and event delegation metadata on the DOM object itself.
    pub(super) geometry: Arc<Geometry>,
    /// Notes about the boxes `geometry` was made from.
    measured: measured::Measured,
    prepared: computed::Prepared,
    pub(crate) stuck: Arc<Vec<(usize, i32)>>,
    measurement_css: Option<Arc<crate::style::PreparedStylesheets>>,
    layout_owner: Option<forced::Owner>,
    layout_seed: Option<Arc<forced::Seed>>,
    /// The document a copy for scripts takes the adopted style sheets from.
    sheet_document: Option<JsValue>,
    layout_copy: forced::Slot,
    pub(super) layout_stale: bool,
    commits: u64,
    pub(super) mouse_pointer: Rc<Cell<MousePointer>>,
    media: Rc<RefCell<media::Queue>>,
    history: Rc<RefCell<History>>,
    abort_links: Rc<RefCell<window::abort::Links>>,
    intersections: Rc<RefCell<intersection::Observers>>,
    observers: Rc<RefCell<mutation_observer::Queue>>,
    canvases: Rc<RefCell<BTreeMap<i64, canvas::Surface>>>,
    workers: Rc<RefCell<workers::Workers>>,
    pub(crate) fonts: Rc<RefCell<fonts::Fonts>>,
    element_wrappers: Wrappers,
    live_frames: BTreeMap<usize, element::live_frame::LiveFrame>,
    popup: Option<window::popups::Page>,
    printing: printing::Requests,
    parent_messages: Option<element::live_frame::messages::Outbox>,
    /// Documents without a browsing context exist.
    has_documents: bool,
    pub event_listeners: Vec<EventListener>,
    loading: bool,
    /// Offset of the page in its view, and whether scripts know it.
    page_scroll: i32,
    page_scroll_pending: bool,
    document_ready_pending: bool,
    window_load_pending: bool,
    window_load_fired: bool,
    pub(super) video_events: alloc::collections::VecDeque<media::VideoUpdate>,
    pub(super) scroll_events: BTreeMap<usize, (i32, i32)>,
    image_events: alloc::collections::VecDeque<usize>,
    style_events: alloc::collections::VecDeque<style_events::StyleEvent>,
    image_outcomes: BTreeMap<usize, (String, &'static str)>,
    image_sizes: images::Sizes,
    late: late::Late,
    http_get: Option<HttpTransport>,
    pub pending_http_requests: Vec<PendingHttpRequest>,
    pub pending_navigation_requests: Vec<PendingNavigationRequest>,
    pub timers: Vec<PendingTimer>,
    next_timer_id: u32,
    /// Cookie string for the current page (e.g. `"name=value; n2=v2"`).
    /// Set by the host before calling `execute_scripts`.
    pub cookies: String,
    event_sources: Rc<RefCell<event_source::EventSources>>,
    sockets: Rc<RefCell<websocket::Sockets>>,
    /// Currently running `@keyframes` animations.
    pub active_animations: Vec<ActiveAnimation>,
    /// The last step finished an animation or a transition.
    pub(crate) animation_ended: bool,
    /// Avoid restarting a finite animation on each restyle. Only forward
    /// fills contribute declarations after the active interval.
    pub(crate) completed_animations: Vec<(NodeId, String, Vec<Declaration>)>,
    /// Currently running CSS transitions.
    pub active_transitions: Vec<ActiveTransition>,
    /// Native Web Animations API animations driven by the browser tick.
    pub active_style_animations: Vec<StyleAnimation>,
    /// Total elapsed time since page load (ms) — used as DOMHighResTimeStamp for rAF callbacks.
    total_elapsed_ms: u64,
    /// Viewport dimensions exposed to `window`.
    viewport_width: u32,
    /// The viewport without the scrollbar of the page, as last laid out.
    pub(crate) page_width: i32,
    viewport_height: u32,
    owns_realm: bool,
    native_api_initialized: bool,
    native_api_url: String,
    /// The document's own scripts by number, as `collect_script_entries` saw them.
    script_slots: Vec<(usize, ScriptMode)>,
    /// Has to be dropped after everything that belongs to the engine.
    shelf: libjs::library::Shelf,
}

/// WHATWG MIME Sniffing §4.6 JavaScript MIME type essence match.
/// HTTP Content-Type parameters must be removed by the caller. A script
/// element's type attribute instead has to match the whole essence.
fn javascript_mime_essence(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "application/ecmascript"
            | "application/javascript"
            | "application/x-ecmascript"
            | "application/x-javascript"
            | "text/ecmascript"
            | "text/javascript"
            | "text/javascript1.0"
            | "text/javascript1.1"
            | "text/javascript1.2"
            | "text/javascript1.3"
            | "text/javascript1.4"
            | "text/javascript1.5"
            | "text/jscript"
            | "text/livescript"
            | "text/x-ecmascript"
            | "text/x-javascript"
    )
}

fn js_exception_summary(exc: &JsValue) -> String {
    match exc {
        JsValue::String(s) => s.clone().into(),
        JsValue::Object(obj) => {
            let o = obj.borrow();
            let name = match o.get("name") {
                JsValue::String(s) => s,
                _ => String::from("Error").into(),
            };
            let msg = match o.get("message") {
                JsValue::String(s) => s,
                _ => String::from("(no message)").into(),
            };
            if let JsValue::String(stack) = o.get("stack") {
                let mut frames = Vec::new();
                for line in stack.lines().skip(1).take(4) {
                    let line = line.trim();
                    if !line.is_empty() {
                        frames.push(String::from(line));
                    }
                }
                if !frames.is_empty() {
                    return format!("{}: {} [{}]", name, msg, frames.join(" <- "));
                }
            }
            format!("{}: {}", name, msg)
        }
        other => format!("{:?}", other),
    }
}

/// Where styles come from: the number of the pass, what it replaced, and which
/// nodes have values of animations on top.
#[derive(Default)]
pub(crate) struct StyleBasis<'a> {
    pub pass: u64,
    pub replaced: Option<&'a [(usize, crate::style::ComputedStyle)]>,
    pub altered: Vec<usize>,
}

impl<'a> StyleBasis<'a> {
    /// Nothing is known unless the styles are those of the last pass.
    pub fn new(last: &'a crate::style::StyleReuse, known: bool, altered: Vec<usize>) -> Self {
        let (pass, replaced) = last.last_pass();
        if known { Self { pass, replaced, altered } } else { Self::default() }
    }
}

/// The style pass of kept values, 0 if unknown, and the nodes with values of
/// animations on top. Equal values may come from different passes.
#[derive(Clone, Debug, Default)]
struct Source {
    pass: u64,
    altered: Vec<usize>,
    /// See `measured::Measured::pass`, 0 before the first one.
    measured: u64,
}

impl PartialEq for Source {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Source {}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Generated(pub(super) BTreeMap<(usize, bool), Arc<crate::style::ComputedStyle>>);

impl Eq for Generated {}

impl core::fmt::Debug for Generated {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// Keep the inexpensive per-node CSS display values with the corresponding
/// bounds so that worker handoff and frame history cannot mix revisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Geometry {
    rects: Vec<Option<[i32; 4]>>,
    pub(crate) fixed: Vec<bool>,
    displays: Vec<crate::style::Display>,
    table_parts: Vec<crate::style::TablePart>,
    controls: Vec<computed::QueryStyle>,
    /// Entries of `controls` with values of the layout.
    used: Vec<bool>,
    source: Source,
    pub(super) variables: Vec<crate::style::Variables>,
    /// Styles of `::before` and, with the flag set, `::after`.
    pub(super) generated: Generated,
    /// Width and height in the style. Nodes without a box report them (e.g.
    /// behind display:none), never as bounds for offset* or hit testing.
    dimensions: Vec<[Option<i32>; 2]>,
    /// [client width, client height, scroll width, scroll height] in CSS px.
    /// Boxes where all sizes match their border box need no extra storage.
    scroll_sizes: BTreeMap<usize, [i32; 4]>,
    /// Left and top offsets of scrolled boxes.
    scrolled: BTreeMap<usize, [i32; 2]>,
    /// Column and row sizes of grids.
    grid_tracks: BTreeMap<usize, Arc<[Vec<i32>; 2]>>,
    /// Bounds of rotated and scaled elements in 1/64 px.
    transformed: BTreeMap<usize, [i32; 4]>,
    /// How far the contents of the document reach, right and down.
    extent: [i32; 2],
    /// The viewport without the scrollbar of the page.
    page_width: i32,
    /// Lines of texts and other boxes in lines, by node.
    fragments: Vec<Fragment>,
}

/// A piece of a node in one line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fragment {
    id: usize,
    rect: [i32; 4],
    fixed: bool,
    /// Bytes of the text, 0 for other boxes.
    len: u32,
    /// The text starts with a space.
    spaced: bool,
    font: u32,
    size: crate::style::FontSize,
    bold: bool,
    italic: bool,
}

impl Fragment {
    fn width_of(&self, text: &str) -> i32 {
        crate::layout::measure_text(text, self.size, self.font, self.bold, self.italic).0
    }
}

impl core::ops::Deref for Geometry {
    type Target = [Option<[i32; 4]>];
    fn deref(&self) -> &Self::Target { &self.rects }
}

impl Geometry {
    /// Take over the styles. After a pass that built on the last one, only
    /// its changes have to be looked at.
    fn set_styles(&mut self, styles: &[crate::style::ComputedStyle], basis: StyleBasis) {
        let known = self.controls.len();
        let changed = match basis.replaced {
            _ if basis.pass == 0 || self.source.pass == 0 || known > styles.len() => None,
            _ if basis.pass == self.source.pass => Some(&[][..]),
            Some(replaced) if basis.pass == self.source.pass + 1 => Some(replaced),
            _ => None,
        };
        self.source.pass = basis.pass;
        let old = core::mem::replace(&mut self.source.altered, basis.altered);
        let from = if let Some(changed) = changed {
            let ids = changed.iter().map(|(id, _)| *id).chain(old).chain(self.source.altered.iter().copied());
            for id in ids.filter(|&id| id < known) {
                let style = &styles[id];
                self.table_parts[id] = style.table_part;
                self.displays[id] = style.display;
                self.dimensions[id] = [style.width, style.height];
                let last = core::mem::replace(&mut self.controls[id], computed::QueryStyle::new(style));
                // The next measurement may find the box unchanged.
                if self.used.get(id) == Some(&true) {
                    self.controls[id].keep_used(&last);
                }
            }
            known
        } else {
            self.table_parts.clear();
            self.displays.clear();
            self.dimensions.clear();
            0
        };
        let new = &styles[from..];
        self.table_parts.extend(new.iter().map(|style| style.table_part));
        self.displays.extend(new.iter().map(|style| style.display));
        self.dimensions.extend(new.iter().map(|style| [style.width, style.height]));
        let last = if from == 0 { core::mem::take(&mut self.controls) } else { Vec::new() };
        self.controls.extend(new.iter().map(computed::QueryStyle::new));
        for (id, (style, last)) in self.controls.iter_mut().zip(&last).enumerate() {
            if self.used.get(id) == Some(&true) {
                style.keep_used(last);
            }
        }
    }

    fn set_generated(&mut self, pseudo: &crate::style::PseudoStyles) {
        let generated = &mut self.generated.0;
        generated.clone_from(&pseudo.hidden);
        for (after, made) in [(false, &pseudo.before), (true, &pseudo.after)] {
            let made = made.iter().enumerate().filter_map(|(id, style)| Some(((id, after), style.clone()?)));
            generated.extend(made);
        }
    }

    /// The dimensions in the style of a node without a box.
    fn unboxed_size(&self, id: usize) -> Option<[Option<i32>; 2]> {
        let size = *self.dimensions.get(id)?;
        (self.rects.get(id)?.is_none() && size != [None; 2]).then_some(size)
    }

    /// An inline element has no box of its own. It covers what its text and
    /// its inline descendants cover (CSSOM View, 6: getBoundingClientRect).
    /// The pieces of a node in the order of its text.
    pub(super) fn fragments(&self, id: usize) -> &[Fragment] {
        let start = self.fragments.partition_point(|fragment| fragment.id < id);
        let count = self.fragments[start..].iter().take_while(|fragment| fragment.id == id).count();
        &self.fragments[start..start + count]
    }

    fn join_fragments(&mut self, dom: &Dom, fragments: &[Fragment]) {
        let mut joined = alloc::collections::BTreeSet::new();
        for &Fragment { id, rect: [x, y, w, h], fixed, .. } in fragments {
            let mut parent = dom.nodes.get(id).and_then(|node| node.parent);
            while let Some(id) = parent.filter(|&id| id < self.rects.len()) {
                parent = dom.nodes[id].parent;
                if self.displays.get(id) == Some(&crate::style::Display::Contents) {
                    continue;
                }
                match &mut self.rects[id] {
                    Some([left, top, width, height]) if joined.contains(&id) => {
                        let (right, bottom) = ((*left + *width).max(x + w), (*top + *height).max(y + h));
                        (*left, *top) = ((*left).min(x), (*top).min(y));
                        (*width, *height) = (right - *left, bottom - *top);
                    }
                    Some(_) => break,
                    empty => {
                        *empty = Some([x, y, w, h]);
                        self.fixed[id] = fixed;
                        joined.insert(id);
                    }
                }
            }
        }
    }
}

/// How far sticky boxes around a node carry it along.
pub(crate) fn stuck_by(stuck: &[(usize, i32)], dom: &Dom, id: usize) -> i32 {
    if stuck.is_empty() {
        return 0;
    }
    let mut by = 0;
    let mut next = Some(id);
    while let Some(id) = next {
        by += stuck.iter().find(|(node, _)| *node == id).map_or(0, |(_, by)| *by);
        next = dom.nodes.get(id).and_then(|node| node.parent);
    }
    by
}

impl JsRuntime {
    pub(crate) fn set_stuck(&mut self, stuck: Vec<(usize, i32)>) {
        if *self.stuck != stuck {
            self.stuck = Arc::new(stuck);
        }
    }

    /// Set the text of a control from outside of its scripts.
    pub(crate) fn value_entered(&self, dom: &mut Dom, node_id: usize, value: &str) {
        let default = dom.attr(node_id, "value").map_or(JsValue::Null, |text| JsValue::String(text.into()));
        dom.set_attr(node_id, "value", value);
        let Some(control) = self.element_wrappers.get(&(node_id as i64)) else { return };
        if dom.tag(node_id) == Some(Tag::Input) {
            element::detach_value(control, default);
        }
        control.set_hidden_property(element::reflected_storage_name("value"), JsValue::String(value.into()));
    }

    /// Give a control its default value back.
    pub(crate) fn reset_value(&self, dom: &mut Dom, node_id: usize) {
        self.reset_input_selection(node_id);
        let Some(control) = self.element_wrappers.get(&(node_id as i64)) else { return };
        match control.get_property(element::DEFAULT_VALUE) {
            JsValue::Undefined => {}
            JsValue::Null => dom.remove_attr(node_id, "value"),
            text => dom.set_attr(node_id, "value", &text.to_js_string()),
        }
        control.delete_property(element::DEFAULT_VALUE);
        control.delete_property(&element::reflected_storage_name("value"));
    }

    /// The last layout no longer describes the document.
    pub(crate) fn document_changed(&mut self) {
        self.commits += 1;
        self.layout_stale = true;
    }

    /// Let scripts of the page read styles and sizes that include their own
    /// changes. A frame has its page at hand.
    pub(crate) fn offer_layout(&mut self, page: forced::Page, incomplete: bool) {
        self.layout_owner = Some(forced::Owner::Page(Arc::new(page)));
        self.layout_stale |= incomplete;
    }

    /// Only the first layout for scripts has nothing to build on.
    pub(crate) fn wants_seed(&self) -> bool {
        self.layout_copy.try_borrow().is_ok_and(|copy| copy.is_none())
    }

    pub(crate) fn offer_seed(&mut self, seed: forced::Seed) {
        self.layout_seed = Some(Arc::new(seed));
    }

    pub(crate) fn withdraw_seed(&mut self) {
        self.layout_seed = None;
    }

    pub(crate) fn lays_out_frame(&self) -> bool {
        matches!(self.layout_owner, Some(forced::Owner::Frame(_)))
    }

    /// Keep a compact geometry snapshot with the JS worker. Layout trees are
    /// owned by the UI and can be replaced while a script is running.
    fn forced_turn(&mut self) -> forced::Turn {
        forced::Turn {
            owner: self.layout_owner.clone(),
            seed: self.layout_seed.clone(),
            document: Some(self.engine.get_global("document")),
            slot: self.layout_copy.clone(),
            stale: self.layout_stale,
            commit: self.commits,
            ..Default::default()
        }
    }

    pub(crate) fn update_geometry(&mut self, root: &crate::LayoutBox, dom: &Dom, styles: &[crate::style::ComputedStyle], basis: StyleBasis, variables: &[crate::style::Variables], pseudo: &crate::style::PseudoStyles, css: Option<Arc<crate::style::PreparedStylesheets>>) {
        self.measurement_css = css;
        self.layout_stale = false;
        self.intersections.borrow_mut().invalidate();
        let snapshot = Arc::make_mut(&mut self.geometry);
        snapshot.variables.clear();
        snapshot.variables.extend_from_slice(variables);
        snapshot.set_styles(styles, basis);
        snapshot.set_generated(pseudo);
        snapshot.measure(&mut self.measured, root, dom, styles, (self.page_width, self.viewport_height as i32));
        #[cfg(feature = "host")]
        self.verify_geometry(root, dom, styles, false);
    }

    /// Compare with a complete measurement. Frames of animations leave the
    /// kept styles alone.
    #[cfg(feature = "host")]
    fn verify_geometry(&self, root: &crate::LayoutBox, dom: &Dom, styles: &[crate::style::ComputedStyle], moved: bool) {
        if !cfg!(test) && !libjs::debug_flag!("LIBWEBVIEW_VERIFY_LAYOUT") {
            return;
        }
        let known = &*self.geometry;
        let mut fresh = Geometry::default();
        if moved {
            fresh = known.clone();
            fresh.used.clear();
        } else {
            fresh.set_styles(styles, StyleBasis::default());
        }
        fresh.measure(&mut Default::default(), root, dom, styles, (self.page_width, self.viewport_height as i32));
        assert!(known.controls == fresh.controls && known.displays == fresh.displays
            && known.table_parts == fresh.table_parts && known.dimensions == fresh.dimensions,
            "kept styles of the page differ from the cascade");
        assert!(*known == Geometry { variables: known.variables.clone(), generated: known.generated.clone(), ..fresh },
            "kept places of boxes differ from the layout");
    }

    /// Whether the last layout shows a node or something inside of it.
    pub(crate) fn has_boxes(&self, dom: &Dom, node: usize) -> bool {
        let mut open = alloc::vec![node];
        while let Some(id) = open.pop() {
            // What a slot shows belongs to another part of the tree.
            if self.geometry.rects.get(id).is_none_or(Option::is_some) || dom.raw_tag_name(id) == Some("slot") {
                return true;
            }
            open.extend_from_slice(&dom.nodes[id].children);
        }
        false
    }

    /// Boxes moved without a layout, everything else is as before.
    pub(crate) fn move_geometry(&mut self, root: &crate::LayoutBox, dom: &Dom, styles: &[crate::style::ComputedStyle]) {
        self.intersections.borrow_mut().invalidate();
        Arc::make_mut(&mut self.geometry)
            .measure(&mut self.measured, root, dom, styles, (self.page_width, self.viewport_height as i32));
        #[cfg(feature = "host")]
        self.verify_geometry(root, dom, styles, true);
    }

    pub fn push_console_line(&mut self, msg: String) {
        push_console_message(&mut self.console, msg);
    }

    fn collect_engine_console(&mut self) {
        let messages: Vec<String> = self.engine.console_output().iter().cloned().collect();
        for msg in messages {
            push_console_message(&mut self.console, msg);
        }
        self.engine.clear_console();
    }

    fn install_immediate_scheduler_fast_path(&mut self) {
        let _ = self.engine.eval(SURF_IMMEDIATE_SCHEDULER_JS);
        self.engine.vm().last_exception = None;
        self.engine.vm().pending_exception = None;
        self.engine.vm().frames.clear();
        self.engine.vm().stack.clear();
        self.engine.clear_console();
    }

    fn install_serverjs_define_fast_path(&mut self) {
        let _ = self.engine.eval(SURF_SERVERJS_DEFINE_FAST_PATH_JS);
        self.engine.vm().last_exception = None;
        self.engine.vm().pending_exception = None;
        self.engine.vm().frames.clear();
        self.engine.vm().stack.clear();
        self.engine.clear_console();
    }

    fn install_serverjs_root_fast_path(&mut self) {
        let _ = self.engine.eval(SURF_SERVERJS_ROOT_FAST_PATH_JS);
        self.engine.vm().last_exception = None;
        self.engine.vm().pending_exception = None;
        self.engine.vm().frames.clear();
        self.engine.vm().stack.clear();
        self.engine.clear_console();
    }

    pub fn new() -> Self {
        let engine: core::cell::LazyCell<JsEngine> = core::cell::LazyCell::new(new_engine);
        let runtime = Self {
            engine,
            console: Vec::new(),
            mutations: Vec::new(),
            virtual_nodes: Default::default(),
            next_virtual_id: -1,
            real_node_ids: RealNodes::default(),
            geometry: Arc::new(Geometry::default()), measured: Default::default(), prepared: Default::default(),
            stuck: Arc::default(),
            measurement_css: None,
            layout_owner: None,
            layout_seed: None,
            sheet_document: None,
            layout_copy: Default::default(),
            layout_stale: false,
            commits: 0,
            mouse_pointer: Rc::default(),
            media: Rc::default(),
            history: Rc::default(),
            abort_links: Rc::default(),
            intersections: Rc::default(),
            observers: Rc::default(),
            canvases: Rc::default(),
            workers: Rc::default(),
            fonts: Rc::default(),
            element_wrappers: Wrappers::new(),
            live_frames: BTreeMap::new(),
            popup: None,
            printing: Default::default(),
            parent_messages: None,
            has_documents: false,
            event_listeners: Vec::new(),
            loading: false,
            document_ready_pending: false,
            page_scroll: 0,
            page_scroll_pending: false,
            window_load_pending: false,
            window_load_fired: false,
            video_events: Default::default(),
            scroll_events: BTreeMap::new(),
            image_events: Default::default(),
            style_events: Default::default(),
            image_outcomes: BTreeMap::new(),
            image_sizes: images::Sizes::default(),
            http_get: None,
            late: Default::default(),
            stand_in: None,
            storages: Default::default(),
            pending_http_requests: Vec::new(),
            pending_navigation_requests: Vec::new(),
            timers: Vec::new(),
            next_timer_id: 1,
            cookies: String::new(),
            event_sources: Rc::default(),
            sockets: Rc::default(),
            active_animations: Vec::new(),
            animation_ended: false,
            completed_animations: Vec::new(),
            active_transitions: Vec::new(),
            active_style_animations: Vec::new(),
            total_elapsed_ms: 0,
            viewport_width: 1024,
            page_width: 1024,
            viewport_height: 768,
            owns_realm: false,
            native_api_initialized: false,
            native_api_url: String::new(),
            script_slots: Vec::new(),
            shelf: Default::default(),
        };
        // Tests drop hundreds of these; the embedder decides otherwise.
        #[cfg(test)]
        let runtime = {
            let mut runtime = runtime;
            runtime.own_document_realm();
            runtime
        };
        runtime
    }

    pub fn set_viewport(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        if (w, h) == (self.viewport_width, self.viewport_height) {
            return;
        }
        self.viewport_width = w;
        self.page_width = w as i32;
        self.viewport_height = h;
        self.intersections.borrow_mut().invalidate();
        if !self.native_api_initialized {
            return;
        }
        let vm = self.engine.vm();
        let win = vm.get_global("window");
        for (key, value) in [("innerWidth", w), ("innerHeight", h)] {
            win.set_property(key.into(), JsValue::Number(value as f64));
            vm.set_global(key, JsValue::Number(value as f64));
        }
        // Layout may still have the document borrowed. Invoke handlers on
        // the next timer turn with the new geometry available.
        if self.timers.len() < MAX_PENDING_TIMERS {
            let id = self.next_timer_id;
            self.next_timer_id += 1;
            self.timers.push(PendingTimer {
                id, callback: native_fn("viewportResize", dispatch_resize),
                this_arg: win, args: Vec::new(), delay_ms: 0, repeat: false,
                elapsed_ms: 0, kind: TimerKind::Ordinary,
            });
        }
    }

    /// Deliver stylesheet completion on the document's event loop. A link
    /// created by a script may have changed again before this task runs.
    pub(crate) fn queue_stylesheet_event(&mut self, node: usize, href: &str, loaded: bool) {
        self.queue_link_event(node, href, "stylesheet", loaded);
    }

    /// Whether a script knows this link, or its markup has a handler.
    pub(crate) fn link_is_watched(&self, dom: &Dom, node: usize) -> bool {
        self.element_wrappers.get(&(node as i64)).is_some()
            || dom.attr(node, "onload").is_some() || dom.attr(node, "onerror").is_some()
    }

    /// The same for a link of this kind (`rel`).
    pub(crate) fn queue_link_event(&mut self, node: usize, href: &str, rel: &'static str, loaded: bool) {
        if let Some(arrivals) = &mut self.stand_in {
            arrivals.sheets.push((node, String::from(href), rel, loaded));
            return;
        }
        fn deliver(vm: &mut Vm, args: &[JsValue]) -> JsValue {
            let [JsValue::String(href), JsValue::String(event), JsValue::String(rel), JsValue::Number(node)] = args else { return JsValue::Undefined };
            let Some(bridge) = get_bridge(vm) else { return JsValue::Undefined };
            let dom = bridge.dom();
            let node = *node as usize;
            if node >= dom.nodes.len() || dom.tag(node) != Some(Tag::Link)
                || dom.attr(node, "href") != Some(href.as_str())
                || !dom.attr(node, "rel").unwrap_or("").split_ascii_whitespace()
                    .any(|token| token.eq_ignore_ascii_case(rel))
            {
                return JsValue::Undefined;
            }
            let mut parent = node;
            while parent != 0 {
                let Some(next) = dom.get(parent).parent else { return JsValue::Undefined };
                parent = next;
            }
            let known = bridge.element_wrappers.get(&(node as i64)).is_some();
            if !known && dom.attr(node, "onload").is_none() && dom.attr(node, "onerror").is_none() {
                return JsValue::Undefined;
            }
            let link = element::make_element(vm, node as i64);
            vm.current_this = link.clone();
            let evt = build_event_object(vm, event, &EventData::None, link, false, false);
            element::dispatch_synthetic_event(vm, node, event, Some(evt));
            JsValue::Undefined
        }
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        let event = if loaded { "load" } else { "error" };
        push_pending_timer(&mut self.timers, PendingTimer {
            id,
            callback: native_fn("stylesheetEvent", deliver),
            this_arg: JsValue::Undefined,
            args: alloc::vec![
                JsValue::String(String::from(href).into()), JsValue::String(String::from(event).into()), JsValue::String(rel.into()),
                JsValue::Number(node as f64),
            ],
            delay_ms: 0,
            repeat: false,
            elapsed_ms: 0,
            kind: TimerKind::Ordinary,
        });
    }

    /// Set the cookie string that will be exposed as `document.cookie` during
    /// the next `execute_scripts` call.  The value should be in the same format
    /// as the `Cookie` HTTP request header: `"name=value; name2=value2"`.
    pub fn set_cookies(&mut self, cookies: &str) {
        self.cookies = String::from(cookies);
        if self.native_api_initialized && self.http_get.as_ref().is_none_or(|h| h.first_party.is_none()) {
            let doc = self.engine.vm().get_global("document");
            if !doc.is_undefined() && self.http_get.as_ref().is_none_or(|h| h.first_party.is_none()) {
                doc.set_property(
                    String::from("cookie"),
                    JsValue::String(self.cookies.clone().into()),
                );
            }
        }
    }

    /// What a host resolves against the module at `referrer` that imports
    /// `specifier`: the address in the page's import map, or the specifier.
    /// None for a name that stands for nothing.
    pub fn mapped_module(&mut self, dom: &Dom, page_url: &str, referrer: &str, specifier: &str) -> Option<String> {
        let vm = self.engine.vm();
        if vm.import_map.is_none() {
            let mut map = libjs::vm::modules::ImportMap::default();
            for id in 0..dom.nodes.len() {
                if dom.tag(id) == Some(Tag::Script)
                    && dom.attr(id, "type").is_some_and(|kind| kind.trim().eq_ignore_ascii_case("importmap"))
                {
                    map.read(vm, &dom.text_content(id), page_url);
                }
            }
            vm.import_map = Some(map);
        }
        vm.import_map.as_ref()?.find(referrer, specifier)
            .or_else(|| is_prefetchable_module_specifier(specifier).then(|| String::from(specifier)))
            // The address itself holds the script.
            .filter(|address| !address.starts_with("data:"))
    }

    /// The runtime that remains in the view while a worker has the real one.
    pub(crate) fn stand_in() -> Self {
        let mut runtime = Self::new();
        runtime.stand_in = Some(Default::default());
        runtime
    }

    /// Hand over what the network delivered during a script.
    pub(crate) fn take_arrivals(&mut self, stand_in: &mut Self) {
        let Some(arrivals) = stand_in.stand_in.take() else { return };
        for (specifier, source) in arrivals.modules {
            self.register_module_source(&specifier, &source);
        }
        for (node, href, rel, loaded) in arrivals.sheets {
            self.queue_link_event(node, &href, rel, loaded);
        }
    }

    pub fn register_module_source(&mut self, specifier: &str, source: &str) {
        if let Some(arrivals) = &mut self.stand_in {
            arrivals.modules.push((String::from(specifier), String::from(source)));
            return;
        }
        self.engine.register_module_source(specifier, source);
    }

    /// The console also works in documents without any script.
    pub fn prepare_console(&mut self, dom: &Dom, url: &str) {
        if self.engine.vm().get_global("document").is_undefined() {
            self.execute_script_sources(dom, url, &[String::from(";")]);
        }
    }

    pub fn eval(&mut self, source: &str) -> JsValue {
        let result = self.engine.eval(source);
        self.collect_engine_console();
        result
    }

    pub fn eval_with_dom(&mut self, source: &str, dom: &Dom) -> JsValue {
        self.run_with_dom(dom, |engine| engine.eval(source))
    }

    pub(super) fn run_with_dom(
        &mut self,
        dom: &Dom,
        action: impl FnOnce(&mut JsEngine) -> JsValue,
    ) -> JsValue {
        let mut bridge = DomBridge {
            dom: dom as *const Dom,
            mutations: core::mem::take(&mut self.mutations), pending: Default::default(), base: Default::default(),
            event_listeners: Vec::new(),
            focus: None,
            installed_event_listeners: &self.event_listeners as *const Vec<EventListener>,
            next_virtual_id: self.next_virtual_id,
            virtual_nodes: core::mem::take(&mut self.virtual_nodes),
            real_node_ids: core::mem::take(&mut self.real_node_ids),
            geometry: self.geometry.clone(), prepared: self.prepared.clone(),
            stuck: self.stuck.clone(),
            measurement: measurement::PendingLayout::new(self),
            forced: self.forced_turn(),
            completed_animations: self.completed_animations.clone(),
            sheet_cache: None,
            mouse_pointer: self.mouse_pointer.clone(),
            media: self.media.clone(),
            image_sizes: self.image_sizes.clone(),
            history: self.history.clone(),
            abort_links: self.abort_links.clone(),
            intersections: self.intersections.clone(),
            observers: self.observers.clone(),
            canvases: self.canvases.clone(), workers: self.workers.clone(), fonts: self.fonts.clone(),
            element_wrappers: core::mem::take(&mut self.element_wrappers),
            popup: self.popup.clone(),
            printing: self.printing.clone(),
            parent_messages: self.parent_messages.clone(),
            live_frames: core::mem::take(&mut self.live_frames),
            has_documents: self.has_documents,
            http_get: self.http_get.clone(),
            pending_http_requests: Vec::new(),
            pending_navigation_requests: Vec::new(),
            timers: Vec::new(),
            cancelled_timers: Vec::new(),
            next_timer_id: self.next_timer_id,
            propagation_stopped: false,
            immediate_stopped: false,
            event_sources: self.event_sources.clone(),
            sockets: self.sockets.clone(),
            remove_listeners: BTreeSet::new(),
            pending_style_animations: Vec::new(),
            motion_final_styles: Vec::new(),
        };
        self.engine.vm().userdata = &mut bridge as *mut DomBridge as *mut u8;

        let hooks = unsafe { HookScope::enter(core::ptr::addr_of_mut!(bridge)) };
        let result = action(&mut self.engine);
        errors::settle(self.engine.vm(), "exception");
        // Reactions follow the task that caused them, before anything else.
        self.engine.vm().drain_microtasks();
        errors::settle(self.engine.vm(), "exception");
        drop(hooks);

        self.collect_engine_console();
        self.mutations = bridge.mutations;
        self.virtual_nodes = bridge.virtual_nodes;
        self.next_virtual_id = bridge.next_virtual_id;
        self.real_node_ids = bridge.real_node_ids;
        self.element_wrappers = bridge.element_wrappers;
        self.live_frames = bridge.live_frames;
        self.has_documents = bridge.has_documents;
        self.event_listeners.extend(bridge.event_listeners);
        self.apply_remove_listeners(&bridge.remove_listeners);
        self.pending_http_requests
            .extend(bridge.pending_http_requests);
        self.pending_navigation_requests
            .extend(bridge.pending_navigation_requests);
        self.next_timer_id = bridge.next_timer_id;
        if !bridge.cancelled_timers.is_empty() {
            self.timers.retain(|t| !bridge.cancelled_timers.contains(&t.id));
        }
        extend_pending_timers(&mut self.timers, bridge.timers);
        self.active_style_animations
            .extend(bridge.pending_style_animations);
        self.engine.vm().userdata = core::ptr::null_mut();
        self.storages.save();
        result
    }

    pub fn get_console(&self) -> &[String] {
        &self.console
    }
    pub fn clear_console(&mut self) {
        self.console.clear();
    }

    /// Reset the entire JS runtime for a new page navigation.
    /// Creates a fresh JS engine and clears all accumulated state
    /// (timers, event listeners, WebSocket connections, animations).
    pub fn reset(&mut self) {
        self.storages.close();
        self.release_document_realm();
        // A script of the previous page may still run on its own copy.
        self.stand_in = None;
        self.engine = core::cell::LazyCell::new(new_engine);
        self.total_elapsed_ms = 0;
        self.console.clear();
        self.mutations.clear();
        self.virtual_nodes = Default::default();
        self.next_virtual_id = -1;
        self.real_node_ids.clear();
        self.geometry = Arc::new(Geometry::default());
        self.document_changed();
        self.layout_copy = Default::default();
        self.layout_seed = None;
        self.measurement_css = None;
        self.mouse_pointer.set(MousePointer::default());
        self.canvases.borrow_mut().clear();
        self.workers = Rc::default();
        self.fonts = Rc::default();
        self.element_wrappers.clear();
        self.live_frames.clear();
        self.late = Default::default();
        self.parent_messages = None;
        self.popup = None;
        self.printing = Default::default();
        self.has_documents = false;
        self.event_listeners.clear();
        self.loading = false;
        self.document_ready_pending = false;
        self.window_load_pending = false;
        self.window_load_fired = false;
        self.video_events.clear();
        self.scroll_events.clear();
        self.media.borrow_mut().reset();
        self.history = Rc::default();
        self.abort_links = Rc::default();
        self.intersections = Rc::default();
        self.observers = Rc::default();
        self.image_events.clear();
        self.style_events.clear();
        self.image_outcomes.clear();
        self.image_sizes = Default::default();
        self.http_get = None;
        self.pending_http_requests.clear();
        self.pending_navigation_requests.clear();
        self.timers.clear();
        self.next_timer_id = 1;
        self.cookies.clear();
        self.event_sources = Rc::default();
        self.sockets = Rc::default();
        self.active_animations.clear();
        self.completed_animations.clear();
        self.active_transitions.clear();
        self.active_style_animations.clear();
        self.native_api_initialized = false;
        self.native_api_url.clear();
    }

    pub fn take_mutations(&mut self) -> Vec<DomMutation> {
        core::mem::take(&mut self.mutations)
    }

    pub fn take_event_listeners(&mut self) -> Vec<EventListener> {
        core::mem::take(&mut self.event_listeners)
    }

    /// Register the embedder's GET transport for the current document.
    /// The transport must also enforce the origin on each redirect.
    pub fn set_same_origin_get(&mut self, document_url: &str, load: fn(&str) -> Option<(u16, Vec<u8>)>) {
        self.http_get = Some(HttpTransport {
            first_party: None,
            referrer_policy: Default::default(),
            streaming: None,
            xhr: None,
            document_url: String::from(document_url),
            load: Some(load),
            cached: None,
            request: None,
        });
    }

    /// Optional transport for default GETs without caller-provided headers.
    /// Custom requests keep using the normal loader, including cache bypasses.
    pub fn set_cacheable_same_origin_get(&mut self, load: fn(&str) -> Option<(u16, Vec<u8>)>) {
        if let Some(handler) = &mut self.http_get {
            handler.cached = Some(load);
        }
    }

    /// Optional credential-free transport for Fetch and XHR. This
    /// callback must issue exactly one request without following redirects.
    /// Origin and response visibility are enforced by the shared bridge.
    pub fn set_script_transport(
        &mut self,
        document_url: &str,
        request: fn(&ScriptRequest) -> Option<ScriptResponse>,
    ) {
        if let Some(handler) = self.http_get.as_mut() {
            if handler.document_url == document_url {
                handler.referrer_policy = Default::default();
                handler.first_party = None;
                handler.request = Some(request);
                handler.streaming = None;
                return;
            }
        }
        self.http_get = Some(HttpTransport {
            first_party: None,
            referrer_policy: Default::default(),
            streaming: None,
            xhr: None,
            document_url: String::from(document_url),
            load: None,
            cached: None,
            request: Some(request),
        });
    }

    /// Whether the page brings the reader back to the old place itself
    /// (`history.scrollRestoration`).
    pub fn restores_scrolling(&mut self) -> bool {
        let history = self.engine.vm().get_global("history");
        matches!(history.get_property("scrollRestoration"), JsValue::String(mode) if &*mode == "manual")
    }

    /// Opt the current top-level HTTP(S) document into the host's session.
    /// No cookie handle is inherited by a replacement transport.
    pub fn set_first_party_cookies(&mut self, jar: Arc<dyn FirstPartyCookies>) {
        if let Some(handler) = &mut self.http_get {
            if handler.request.is_some() && http::serialized_origin(&handler.document_url).is_some() {
                handler.first_party = Some(jar);
            }
        }
    }

    /// Install after set_script_transport. Only async Fetch uses streaming.
    pub fn set_stream_transport(&mut self, stream: StreamTransport) {
        if let Some(handler) = &mut self.http_get {
            handler.streaming = Some(stream);
        }
    }

    /// Optional worker dispatch for asynchronous XMLHttpRequest. Install
    /// after setting the transport. Delivery stays on this document's JS loop.
    pub fn set_xhr_worker(&mut self, submit: fn(XhrJob)) {
        if let Some(handler) = &mut self.http_get {
            handler.xhr = Some(xhr_async::Queue::new(submit));
        }
    }

    fn xhr_queue(&self) -> Option<&xhr_async::Queue> {
        self.http_get.as_ref()?.xhr.as_ref()
    }

    pub fn take_pending_http_requests(&mut self) -> Vec<PendingHttpRequest> {
        core::mem::take(&mut self.pending_http_requests)
    }

    pub(crate) fn take_history_changes(&mut self) -> Vec<PendingNavigationRequest> {
        let changes = core::mem::take(&mut self.history.borrow_mut().changes);
        if let Some(last) = changes.last() {
            self.native_api_url.clone_from(&last.url);
        }
        changes
    }

    pub fn take_pending_navigation_requests(&mut self) -> Vec<PendingNavigationRequest> {
        core::mem::take(&mut self.pending_navigation_requests)
    }

    pub fn take_timers(&mut self) -> Vec<PendingTimer> {
        core::mem::take(&mut self.timers)
    }

    pub(crate) fn resolve_style_node(&self, id: i64) -> Option<usize> {
        usize::try_from(id).ok().or_else(|| self.real_node_ids.get(id))
    }

    pub fn has_pending_microtasks(&self) -> bool {
        core::cell::LazyCell::get(&self.engine).is_some_and(JsEngine::has_pending_microtasks)
    }

    /// Record what a source decoded to, before its events run.
    pub(super) fn image_decoded(&mut self, src: &str, size: (u32, u32)) {
        self.image_sizes.borrow_mut().insert(src.into(), size);
    }

    // A detached new Image() still receives completion events. Match direct
    // handlers by the selected URL, not by whether the element has layout.
    pub(super) fn notify_images(&mut self, dom: &Dom, outcome: impl Fn(&str) -> Option<bool>) {
        for listener in &self.event_listeners {
            let id = listener.node_id;
            if id >= dom.nodes.len() || !matches!(listener.event.as_str(), "load" | "error") {
                continue;
            }
            let Some(source) = dom.requested_image_source(id) else { continue };
            // Revocation prevents a fresh load, even if another node still
            // displays the decoded pixels. Do not undo that node's load.
            let ok = if source.url.starts_with("blob:") && !self.has_image_blob(source.url) {
                if self.image_outcomes.get(&id).is_some_and(|(url, _)| url == source.url) {
                    continue;
                }
                false
            } else {
                let Some(ok) = outcome(source.url) else { continue };
                ok
            };
            let event = if ok { "load" } else { "error" };
            if listener.event == event
                && !self.image_outcomes.get(&id).is_some_and(|(url, kind)| {
                    url == source.url && *kind == event
                })
            {
                self.image_outcomes.insert(id, (String::from(source.url), event));
                if !self.image_events.contains(&id) {
                    self.image_events.push_back(id);
                }
            }
        }
    }

    fn invalidate_image_outcome(&mut self, id: usize, attr: &str) -> bool {
        if attr.eq_ignore_ascii_case("src") || attr.eq_ignore_ascii_case("srcset") {
            self.image_outcomes.remove(&id);
            return true;
        }
        false
    }

    // Update retained element references after layout actually scrolled.
    pub(super) fn record_scroll(&mut self, node: usize, top: i32, left: i32) {
        if let Some(element) = self.element_wrappers.get(&(node as i64)) {
            box_scroll::keep(element, [left as f64, top as f64]);
        }
        self.scroll_events.insert(node, (top, left));
    }

    fn has_pending_media_events(&self) -> bool {
        !self.video_events.is_empty() || !self.media.borrow().volume_events.is_empty()
            || self.media.borrow().metadata_pending() || self.media.borrow().opening_pending()
    }

    pub(crate) fn has_style_events(&self) -> bool {
        !self.style_events.is_empty()
    }

    pub fn has_pending_js_work(&self) -> bool {
        self.intersections.borrow().dirty || self.late.pending() || self.xhr_queue().is_some_and(|queue| queue.pending())
            || !self.scroll_events.is_empty() || self.has_style_events()
            || self.document_ready_pending || self.page_scroll_pending || self.window_load_pending || self.has_pending_media_events() || !self.image_events.is_empty() || !self.timers.is_empty() || self.has_pending_microtasks()
            || self.live_frames.values().any(|frame| frame.has_pending_js_work()) || self.workers_pending() || self.popup_pending()
    }

    pub fn engine(&mut self) -> &mut JsEngine {
        &mut self.engine
    }

}

// ═══════════════════════════════════════════════════════════
// Shared helpers (used by sub-modules via super::)
// ═══════════════════════════════════════════════════════════

/// Get __nodeId from vm.current_this.
fn this_node_id(vm: &Vm) -> i64 {
    if let JsValue::Object(obj) = &vm.current_this {
        if let Some(prop) = obj.borrow().properties.get("__nodeId") {
            return prop.value.to_number() as i64;
        }
    }
    -9999
}

/// The argument at `index` as a DOMString, empty when missing.
/// https://webidl.spec.whatwg.org/#es-DOMString
fn arg_string(vm: &mut Vm, args: &[JsValue], index: usize) -> String {
    args.get(index).and_then(|value| vm.string_of(value)).unwrap_or_default()
}

/// Create a JS array from a Vec.
fn make_array(elements: Vec<JsValue>) -> JsValue {
    JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(elements))))
}

#[allow(dead_code)]
/// Escape a string for use in JS string literals.
fn js_escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

/// Resolve a (possibly virtual) node ID to a real DOM NodeId.
fn resolve_id(
    id: i64,
    map: &BTreeMap<i64, usize>,
    persistent_map: &RealNodes,
) -> Option<usize> {
    if id >= 0 {
        Some(id as usize)
    } else {
        map.get(&id)
            .copied()
            .or_else(|| persistent_map.get(id))
    }
}

/// Build a CloseEvent-like JS object for `onclose` callbacks.
// ═══════════════════════════════════════════════════════════
// URL helpers
// ═══════════════════════════════════════════════════════════

/// Extract the origin (`scheme://host[:port]`) from a full URL string.
///
/// Returns an empty string for malformed URLs so the caller can silently
/// skip persistence (the storage still works, just in-memory only).
fn extract_origin(url: &str) -> String {
    // Find "://"
    let after_scheme = match url.find("://") {
        Some(pos) => pos + 3,
        None => return String::new(),
    };
    let scheme = &url[..after_scheme - 3];
    let rest = &url[after_scheme..];
    // Host ends at '/', '?', '#' or end of string.
    let host_end = rest
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(rest.len());
    let host = &rest[..host_end];
    let mut origin = String::from(scheme);
    origin.push_str("://");
    origin.push_str(host);
    origin
}

/// Methods of a class live once on its prototype. Links `object` to it and
/// answers where to put the methods while it does not have them yet.
fn shared_methods(vm: &mut Vm, object: &JsValue, class: &str, method: &str) -> Option<JsValue> {
    let JsValue::Function(constructor) = vm.get_global(class) else { return Some(object.clone()) };
    let Some(proto) = constructor.borrow().prototype.clone() else { return Some(object.clone()) };
    if let JsValue::Object(object) = object {
        object.borrow_mut().prototype = Some(proto.clone());
    }
    if proto.borrow().properties.contains_key(method) {
        return None;
    }
    if proto.borrow().prototype.is_none() {
        proto.borrow_mut().prototype = Some(vm.object_proto.clone());
    }
    proto.borrow_mut().properties.insert(
        libjs::vm::native_symbol::WELL_KNOWN_TO_STRING_TAG.into(),
        libjs::value::Property::class_name(class),
    );
    let proto = JsValue::Object(proto);
    proto.set_hidden_property("constructor".into(), JsValue::Function(constructor));
    Some(proto)
}

#[cfg(test)]
mod tests;

fn push_console_message(console: &mut Vec<String>, msg: String) {
    if console.len() >= MAX_CONSOLE_MESSAGES {
        let overflow = console.len() + 1 - MAX_CONSOLE_MESSAGES;
        console.drain(0..overflow);
    }
    console.push(msg);
}
