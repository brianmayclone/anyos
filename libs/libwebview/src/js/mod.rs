//! JavaScript integration for libwebview — native host object approach.
//!
//! All DOM objects (Element, Document, Window) are created as native
//! JsObject instances in Rust, with native function methods — no JS
//! injection.  This mirrors how real browsers (Chromium/Blink, Gecko)
//! expose the DOM to their JavaScript engines.

mod canvas;
mod handler_attributes;
pub mod media;
mod classlist;
mod created;
mod document;
mod node_iterator;
mod tree_walker;
mod element;
mod computed;
pub(crate) mod forced;
mod measurement;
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
use wrappers::Wrappers;
mod late;
mod local;
mod transport;
mod errors;
mod images;
mod lists;
mod page_scroll;
mod transformed;
mod ready;
mod running;
mod webapi;
pub mod websocket;
pub mod event_source;
pub use event_source::PendingEventSourceConnect;
mod window;
mod workers;
pub(crate) mod fonts;
mod own_data;
mod performance;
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
    /// Keep a finite budget for embedded scripts in both Surf and surf-host.
    /// Editor and chart bundles perform substantial initialization before
    /// registering their first event handlers.
    pub fn for_child_document(max_scripts: usize) -> Self {
        Self {
            max_scripts,
            max_script_bytes: None,
            step_limit: Some(32_000_000),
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

#[cfg(feature = "host")]
fn debug_class_mutations_enabled() -> bool {
    std::env::var_os("SURF_DEBUG_CLASS_MUTATIONS").is_some()
}

#[cfg(feature = "host")]
fn debug_all_class_mutations_enabled() -> bool {
    std::env::var("SURF_DEBUG_CLASS_MUTATIONS")
        .map(|value| value.eq_ignore_ascii_case("all"))
        .unwrap_or(false)
}

#[cfg(feature = "host")]
fn debug_dom_apply_enabled() -> bool {
    std::env::var_os("SURF_DEBUG_DOM_APPLY").is_some()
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
        "scrollTop" => {
            if node_id >= 0 {
                let n = match value {
                    JsValue::Number(f) => *f as i32,
                    _ => 0,
                };
                mutations.push(DomMutation::SetScrollTop {
                    node_id: node_id as usize,
                    value: n.max(0),
                    smooth: None,
                });
            }
        }
        "scrollLeft" => {
            if node_id >= 0 {
                let n = match value {
                    JsValue::Number(f) => *f as i32,
                    _ => 0,
                };
                mutations.push(DomMutation::SetScrollLeft {
                    node_id: node_id as usize,
                    value: n.max(0),
                    smooth: None,
                });
            }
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
    element::queue_attribute(unsafe { &mut *target }, node_id, attr, value.to_js_string());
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
            if std::env::var_os("SURF_DEBUG_MOTION_PROPS").is_some() {
                eprintln!("[js-dom-debug] motion whileInView nid={}", node_id);
            }
            while_in_view
        } else {
            let animate = props.get_property("animate");
            if animate.is_object() {
                #[cfg(feature = "host")]
                if std::env::var_os("SURF_DEBUG_MOTION_PROPS").is_some() {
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
        if std::env::var_os("SURF_DEBUG_MOTION_PROPS").is_some() {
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
    pub pressed: bool,
    pub capture: Option<usize>,
}

struct DomBridge {
    dom: *const Dom,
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
        node_id: usize,
        value: i32,
        smooth: Option<bool>,
    },
    /// Set the horizontal scroll offset on an overflow container (JS `element.scrollLeft = n`).
    SetScrollLeft {
        node_id: usize,
        value: i32,
        smooth: Option<bool>,
    },
    /// JS `form.submit()` — programmatic form submission.
    FormSubmit {
        form_node_id: usize,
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
    if is_prefetchable_module_specifier(&spec) && !specs.iter().any(|s| s == &spec) {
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
    // Host-side module prefetch can only resolve URL-like module specifiers.
    // Bare specifiers need import-map/package resolution, and one-character
    // punctuation strings show up in heavily minified bundles near `import`
    // tokens even though they are not fetchable chunks.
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
                let mut j = skip_js_ws(bytes, i + 6);
                if j < bytes.len() && matches!(bytes[j], b'(' | b'.') {
                    // Dynamic import: runtime-triggered. Do not eagerly
                    // prefetch here; the page-aware scanner below narrows it
                    // to the current route when possible.
                } else if let Some((spec, end)) = parse_quoted_js_string(bytes, j) {
                    push_unique_spec(&mut specs, spec);
                    i = end;
                    continue;
                } else {
                    while j + 4 <= bytes.len() {
                        if bytes_start_with(bytes, j, b"from")
                            && (j == 0 || !is_ident_byte(bytes[j - 1]))
                            && (j + 4 >= bytes.len() || !is_ident_byte(bytes[j + 4]))
                        {
                            let k = skip_js_ws(bytes, j + 4);
                            if let Some((spec, end)) = parse_quoted_js_string(bytes, k) {
                                push_unique_spec(&mut specs, spec);
                                i = end;
                                break;
                            }
                        }
                        if matches!(bytes[j], b';' | b'\n' | b'\r') {
                            break;
                        }
                        j += 1;
                    }
                }
                i += 1;
            }
            b'e' if bytes_start_with(bytes, i, b"export")
                && (i == 0 || !is_ident_byte(bytes[i - 1]))
                && (i + 6 >= bytes.len() || !is_ident_byte(bytes[i + 6])) =>
            {
                let mut j = i + 6;
                while j + 4 <= bytes.len() {
                    if bytes_start_with(bytes, j, b"from")
                        && (j == 0 || !is_ident_byte(bytes[j - 1]))
                        && (j + 4 >= bytes.len() || !is_ident_byte(bytes[j + 4]))
                    {
                        let k = skip_js_ws(bytes, j + 4);
                        if let Some((spec, end)) = parse_quoted_js_string(bytes, k) {
                            push_unique_spec(&mut specs, spec);
                            i = end;
                            break;
                        }
                    }
                    if matches!(bytes[j], b';' | b'\n' | b'\r') {
                        break;
                    }
                    j += 1;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    specs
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
    prepared: computed::Prepared,
    pub(crate) stuck: Arc<Vec<(usize, i32)>>,
    measurement_css: Option<Arc<crate::style::PreparedStylesheets>>,
    layout_owner: Option<forced::Owner>,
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
    fn measure(&mut self, root: &crate::LayoutBox, dom: &Dom, styles: &[crate::style::ComputedStyle], viewport: (i32, i32)) {
        type Fragments = Vec<Fragment>;
        use transformed::Matrix;
        fn visit(b: &crate::LayoutBox, ox: i32, oy: i32, fixed: bool, outer: Option<&Matrix>, out: &mut Geometry, inline: &mut Fragments, turned: &mut Vec<(usize, Matrix)>) -> (i32, i32) {
            let fixed = fixed || b.is_fixed;
            let x = if b.is_fixed { b.x } else { ox.saturating_add(b.x) };
            let y = if b.is_fixed { b.y } else { oy.saturating_add(b.y) };
            let own = transformed::of(b, x, y, outer.unwrap_or(&transformed::SAME));
            let matrix = own.as_ref().or(outer);
            let replaced = matches!(b.box_type, crate::layout::BoxType::Inline | crate::layout::BoxType::InlineBlock);
            if let Some(id) = b.text_node.or(b.node_id.filter(|_| replaced)) {
                let text = b.text.as_deref().filter(|_| b.text_node.is_some()).unwrap_or("");
                // The text itself lies elsewhere in memory.
                #[cfg(test)]
                assert_eq!(b.spaced && b.text_node.is_some(), text.starts_with([' ', '\t', '\n']), "{text:?}");
                inline.push(Fragment {
                    id, rect: [x, y, b.width.max(0), b.height.max(0)], fixed,
                    len: text.len() as u32, spaced: b.spaced && b.text_node.is_some(),
                    font: b.custom_font_id, size: b.font_size, bold: b.bold, italic: b.italic,
                });
            }
            let first = b.node_id
                .filter(|&id| id < out.rects.len() && out.rects[id].is_none() && !b.effects.is_backdrop);
            if let Some(id) = first {
                out.rects[id] = Some([x, y, b.width.max(0), b.height.max(0)]);
                out.fixed[id] = fixed;
                if let Some(matrix) = matrix {
                    turned.push((id, *matrix));
                }
                if let Some(tracks) = &b.grid_tracks {
                    out.grid_tracks.insert(id, tracks.clone());
                }
                if let Some(style) = out.controls.get_mut(id).filter(|_| b.box_type != crate::layout::BoxType::Inline) {
                    style.take_used(b);
                    out.used[id] = true;
                }
            }
            let width = b.width.saturating_sub(b.border_left_width).saturating_sub(b.border_right_width).max(0);
            let height = b.height.saturating_sub(b.border_top_width).saturating_sub(b.border_bottom_width).max(0);
            let (mut sw, mut sh) = (width, height);
            for child in &b.children {
                let (right, bottom) = visit(child, x.saturating_sub(b.scroll_left),
                    y.saturating_sub(b.scroll_top), fixed, matrix, out, inline, turned);
                // Extents are local to the unscrolled padding box. A nested
                // scroller clips its own contents, and fixed layers escape.
                if !child.is_fixed {
                    sw = sw.max(child.x.saturating_add(right).saturating_sub(b.border_left_width));
                    sh = sh.max(child.y.saturating_add(bottom).saturating_sub(b.border_top_width));
                }
            }
            if let Some(id) = first {
                if (width, height) != (b.width, b.height) || (sw, sh) != (width, height) {
                    out.scroll_sizes.insert(id, [width, height, sw, sh]);
                }
            }
            if b.overflow_hidden {
                (b.width, b.height)
            } else {
                (b.width.max(sw.saturating_add(b.border_left_width)),
                 b.height.max(sh.saturating_add(b.border_top_width)))
            }
        }
        let node_count = dom.nodes.len();
        let out = &mut self.rects;
        out.clear();
        out.resize(node_count, None);
        self.fixed.clear();
        self.scroll_sizes.clear();
        self.grid_tracks.clear();
        self.fixed.resize(node_count, false);
        let mut inline = core::mem::take(&mut self.fragments);
        inline.clear();
        let before = core::mem::replace(&mut self.used, alloc::vec![false; node_count]);
        let mut turned = Vec::new();
        let (right, bottom) = visit(root, 0, 0, false, None, self, &mut inline, &mut turned);
        for id in (0..before.len().min(node_count)).filter(|&id| before[id] && !self.used[id]) {
            if let Some((control, style)) = self.controls.get_mut(id).zip(styles.get(id)) {
                control.forget_used(style);
            }
        }
        self.join_fragments(dom, &inline);
        inline.sort_by_key(|fragment| fragment.id);
        // An inline element with a box on each of its lines covers all of them.
        for lines in inline.chunk_by(|a, b| a.id == b.id).filter(|lines| lines.len() > 1) {
            let id = lines[0].id;
            if self.displays.get(id) != Some(&crate::style::Display::Inline) || !matches!(dom.nodes[id].node_type, crate::dom::NodeType::Element { .. }) {
                continue;
            }
            let edges = lines.iter().map(|&Fragment { rect: [x, y, w, h], .. }| [x, y, x + w, y + h])
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
            self.rects[id] = edges.map(|[left, top, right, bottom]| [left, top, right - left, bottom - top]);
        }
        self.fragments = inline;
        self.transformed = turned.into_iter()
            .filter_map(|(id, matrix)| Some((id, transformed::around(&matrix, self.rects[id]?)))).collect();
        self.extent = [root.x.saturating_add(right), root.y.saturating_add(bottom)];
        self.page_width = viewport.0;
        // The layout starts from the body. The root element contains it.
        if let (Some(first @ None), Some(style)) = (self.rects.first_mut(), styles.first()) {
            let [x, y, width, below] = crate::layout::html_border_box(style, viewport.0);
            // What stands next to the body comes last and has no node.
            let beside = root.children.last().filter(|group| group.node_id.is_none() && group.box_type == crate::layout::BoxType::Block)
                .map_or(0, |group| root.y + group.y + group.height);
            let end = (root.y + root.height + root.margin.bottom - below).max(beside);
            let share = |pct: i32| (viewport.1 as i64 * pct as i64 / 10000) as i32;
            let height = style.height.or(style.height_pct.map(share)).unwrap_or(end - y)
                .max(style.min_height.max(0));
            *first = Some([x, y, width, height.max(0)]);
        }
    }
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
                self.controls[id] = computed::QueryStyle::new(style);
            }
            known
        } else {
            self.table_parts.clear();
            self.displays.clear();
            self.dimensions.clear();
            self.controls.clear();
            0
        };
        let new = &styles[from..];
        self.table_parts.extend(new.iter().map(|style| style.table_part));
        self.displays.extend(new.iter().map(|style| style.display));
        self.dimensions.extend(new.iter().map(|style| [style.width, style.height]));
        self.controls.extend(new.iter().map(computed::QueryStyle::new));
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

    pub(crate) fn lays_out_frame(&self) -> bool {
        matches!(self.layout_owner, Some(forced::Owner::Frame(_)))
    }

    /// Keep a compact geometry snapshot with the JS worker. Layout trees are
    /// owned by the UI and can be replaced while a script is running.
    fn forced_turn(&mut self) -> forced::Turn {
        forced::Turn {
            owner: self.layout_owner.clone(),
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
        snapshot.measure(root, dom, styles, (self.page_width, self.viewport_height as i32));
        #[cfg(test)]
        {
            let mut fresh = Geometry::default();
            fresh.set_styles(styles, StyleBasis::default());
            fresh.measure(root, dom, styles, (self.page_width, self.viewport_height as i32));
            assert!(snapshot.controls == fresh.controls && snapshot.displays == fresh.displays
                && snapshot.table_parts == fresh.table_parts && snapshot.dimensions == fresh.dimensions,
                "kept styles of the page differ from the cascade");
        }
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
            .measure(root, dom, styles, (self.page_width, self.viewport_height as i32));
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
            geometry: Arc::new(Geometry::default()), prepared: Default::default(),
            stuck: Arc::default(),
            measurement_css: None,
            layout_owner: None,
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

    /// The address the page's import map gives a module specifier. Hosts ask
    /// before they resolve a specifier against the importing module.
    pub fn mapped_module(&mut self, dom: &Dom, page_url: &str, specifier: &str) -> Option<String> {
        use libjs::vm::modules;
        let vm = self.engine.vm();
        if vm.import_map.is_none() {
            let mut map = Vec::new();
            for id in 0..dom.nodes.len() {
                if dom.tag(id) == Some(Tag::Script)
                    && dom.attr(id, "type").is_some_and(|kind| kind.trim().eq_ignore_ascii_case("importmap"))
                {
                    map.extend(modules::read_import_map(vm, &dom.text_content(id), page_url));
                }
            }
            vm.import_map = Some(map);
        }
        modules::map_specifier(vm.import_map.as_deref()?, specifier)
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

    /// Collect all `<script>` entries from the DOM in document order.
    ///
    /// Returns a list of [`ScriptEntry`] — either inline text or external URLs.
    /// The host can then fetch external scripts and pass the resolved texts to
    /// [`execute_script_sources`].
    pub fn collect_script_entries(dom: &Dom) -> Vec<ScriptEntry> {
        let mut entries: Vec<_> = Self::script_nodes(dom).into_iter().map(|(i, mode, src)| {
            if let Some(url) = src {
                ScriptEntry::External { src: String::from(url), mode }
            } else {
                ScriptEntry::Inline { text: dom.text_content(i), mode }
            }
        }).collect();
        // An event attribute can be the document's only script. Run a
        // setup slot so the normal worker instantiates its Window and
        // delivers load after the stylesheet gate.
        if entries.is_empty() && !handler_attributes::of_window(dom).is_empty() {
            entries.push(ScriptEntry::Inline {
                text: String::from(";"),
                mode: ScriptMode::Blocking,
            });
        }
        entries
    }

    fn script_nodes(dom: &Dom) -> Vec<(usize, ScriptMode, Option<&str>)> {
        let mut entries = Vec::new();
        for i in 0..dom.nodes.len() {
            if let NodeType::Element {
                tag: Tag::Script,
                attrs,
            } = &dom.nodes[i].node_type
            {
                // The contents of a template belong to an inert document.
                let mut parent = dom.nodes[i].parent;
                while let Some(id) = parent.filter(|&id| dom.tag(id) != Some(Tag::Template)) {
                    parent = dom.nodes[id].parent;
                }
                if parent.is_some() {
                    continue;
                }
                // Check type attribute — skip non-JS types.
                let kind = attrs.iter().find(|a| a.name == "type")
                    .map(|t| t.value.trim_ascii()).unwrap_or("");
                let is_module = kind.eq_ignore_ascii_case("module");
                if !kind.is_empty() && !is_module && !javascript_mime_essence(kind) {
                    continue;
                }
                // Surf loads modules. Legacy classic-script fallbacks
                // must be excluded before fetching and assigning indices.
                if !is_module && attrs.iter().any(|a| a.name.eq_ignore_ascii_case("nomodule")) {
                    continue;
                }
                let src = attrs
                    .iter()
                    .find(|a| a.name == "src")
                    .map(|a| a.value.as_str());
                let has_async = attrs.iter().any(|a| a.name == "async");
                let has_defer = attrs.iter().any(|a| a.name == "defer");
                // Without src both attributes have no effect on a classic script.
                let mode = if is_module {
                    // Module scripts are deferred by default and must execute
                    // through the module loader so imports, exports, and
                    // once-per-module evaluation semantics are preserved.
                    ScriptMode::Module
                } else if has_async && src.is_some() {
                    ScriptMode::Async
                } else if has_defer && src.is_some() {
                    ScriptMode::Defer
                } else {
                    ScriptMode::Blocking
                };
                if src.is_some_and(str::is_empty)
                    || (src.is_none() && dom.get(i).children.is_empty()) {
                    continue;
                }
                entries.push((i, mode, src));
            }
        }
        // Parser-blocking scripts run first, then the deferred ones, each
        // group in document order. Async scripts depend on nobody.
        entries.sort_by_key(|(_, mode, _)| match mode {
            ScriptMode::Blocking => 0,
            ScriptMode::Defer | ScriptMode::Module => 1,
            ScriptMode::Async => 2,
        });
        entries
    }

    /// Execute pre-resolved script sources (inline or fetched external).
    ///
    /// Call this after the host has resolved all [`ScriptEntry::External`] URLs
    /// into actual source text.  Pass each script's text in the `scripts` slice
    /// (in document order).
    ///
    /// * `url` — the current page URL, used to populate `window.location` /
    ///   `document.location` inside the JS environment.
    pub fn execute_script_sources(&mut self, dom: &Dom, url: &str, scripts: &[String]) {
        self.execute_script_sources_with_limits(
            dom,
            url,
            scripts,
            ScriptExecutionLimits::default(),
        );
    }

    pub fn execute_script_sources_with_limits(
        &mut self,
        dom: &Dom,
        url: &str,
        scripts: &[String],
        limits: ScriptExecutionLimits,
    ) {
        self.execute_indexed_sources(dom, url, scripts, limits, &[]);
    }

    /// Set up the window before the first script. Element objects made
    /// earlier would lack the DOM interfaces for the life of the page.
    pub(crate) fn prepare_window(&mut self, dom: &Dom, url: &str) {
        if !self.native_api_initialized || self.native_api_url != url {
            self.execute_indexed_sources(dom, url, &[String::from(";")], ScriptExecutionLimits::default(), &[None]);
        }
    }

    /// Keep a link to the original script node when asynchronous fetches
    /// run out of order or a failed fetch was skipped by the host.
    pub(crate) fn execute_indexed_sources(
        &mut self,
        dom: &Dom,
        url: &str,
        scripts: &[String],
        limits: ScriptExecutionLimits,
        slots: &[Option<usize>],
    ) {
        self.execute_with_hook(dom, url, scripts, limits, slots, None);
    }

    pub(crate) fn execute_with_hook(
        &mut self,
        dom: &Dom,
        url: &str,
        scripts: &[String],
        limits: ScriptExecutionLimits,
        slots: &[Option<usize>],
        mut hook: Option<libjs::StatementHook>,
    ) {
        if scripts.is_empty() {
            return;
        }

        let total_bytes: usize = scripts.iter().map(|s| s.len()).sum();
        js_trace!(
            "[js] {} script(s) to execute, {} bytes total",
            scripts.len(),
            total_bytes
        );

        // Browsers do not reject large application bundles after a fixed VM
        // instruction count. Surf runs page JavaScript on a worker, so the
        // default budget is effectively unbounded; host tests may still set a
        // diagnostic limit via LIBJS_SCRIPT_STEP_LIMIT.
        let script_step_limit = limits
            .step_limit
            .unwrap_or_else(configured_script_step_limit);
        self.engine.set_step_limit(script_step_limit);

        // Set up DOM bridge via userdata.
        js_trace!(
            "[js] setup begin: url={} scripts={} next_timer_id={} cookies_len={}",
            url,
            scripts.len(),
            self.next_timer_id,
            self.cookies.len()
        );
        let mut bridge = DomBridge {
            dom: dom as *const Dom,
            mutations: Vec::new(), pending: Default::default(), base: Default::default(),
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
        js_trace!(
            "[js] setup bridge ready: mutations={} listeners={} pending_http={} timers={}",
            bridge.mutations.len(),
            bridge.event_listeners.len(),
            bridge.pending_http_requests.len(),
            bridge.timers.len()
        );
        self.engine.vm().userdata = &mut bridge as *mut DomBridge as *mut u8;
        js_trace!(
            "[js] setup userdata installed: frames={} stack={} vm_userdata_set=true",
            self.engine.vm().frames.len(),
            self.engine.vm().stack.len()
        );

        // Set up native host objects (document, window, etc.) once per navigation.
        if !self.native_api_initialized || self.native_api_url != url {
            js_trace!("[js] setup native api begin");
            self.setup_native_api(dom, url, &self.cookies.clone());
            self.native_api_initialized = true;
            self.native_api_url = String::from(url);
            js_trace!(
                "[js] setup native api done: console_msgs={} engine_logs={}",
                self.engine.console_output().len(),
                self.engine.vm().engine_log.len()
            );
        } else {
            js_trace!("[js] setup native api reuse: url={}", url);
            let doc = self.engine.vm().get_global("document");
            if !doc.is_undefined() && self.http_get.as_ref().is_none_or(|h| h.first_party.is_none()) {
                doc.set_property(
                    String::from("cookie"),
                    JsValue::String(self.cookies.clone().into()),
                );
            }
        }

        // Enable property-write interception.
        js_trace!("[js] setup mutation interception begin");
        let hooks = unsafe { HookScope::enter(core::ptr::addr_of_mut!(bridge)) };
        js_trace!(
            "[js] setup mutation interception done: mutation_target=true virtual_nodes_target=true"
        );

        self.shelf.open(self.engine.vm(), &extract_origin(url));

        // Execute each script (with limits to keep UI responsive).
        let nodes = Self::script_nodes(dom);
        let script_count = scripts.len().min(limits.max_scripts);
        for (idx, script) in scripts.iter().take(script_count).enumerate() {
            #[cfg(feature = "host")]
            if std::env::var_os("LIBWEBVIEW_DEBUG_SCRIPT_GLOBALS").is_some() {
                let d = self.engine.vm().get_global("__d").type_of();
                let d_stub = self.engine.vm().get_global("__d_stub").type_of();
                let require_lazy = self.engine.vm().get_global("requireLazy").type_of();
                anyos_std::println!(
                    "[js-debug] before #{}: __d={} __d_stub={} requireLazy={}",
                    idx,
                    d,
                    d_stub,
                    require_lazy
                );
            }
            if limits
                .max_script_bytes
                .map(|max| script.len() > max)
                .unwrap_or(false)
            {
                anyos_std::println!(
                    "[js] skipping script #{} ({} bytes — too large)",
                    idx,
                    script.len()
                );
                continue;
            }
            // Reset step counter and engine state before each script.
            js_trace!(
                "[js] prepare #{} begin: bytes={} frames={} stack={} last_exc={} pending_exc={}",
                idx,
                script.len(),
                self.engine.vm().frames.len(),
                self.engine.vm().stack.len(),
                self.engine.vm().last_exception.is_some(),
                self.engine.vm().pending_exception.is_some()
            );
            self.engine.vm().steps = 0;
            self.engine.vm().last_exception = None;
            self.engine.set_step_limit(script_step_limit);
            // Clear any leftover call frames from an aborted script.
            self.engine.vm().frames.clear();
            self.engine.vm().stack.clear();
            js_trace!(
                "[js] prepare #{} reset done: frames={} stack={} step_limit={}",
                idx,
                self.engine.vm().frames.len(),
                self.engine.vm().stack.len(),
                self.engine.vm().step_limit
            );
            js_trace!(
                "[js] eval #{}: {} bytes (frames={} stack={})",
                idx,
                script.len(),
                self.engine.vm().frames.len(),
                self.engine.vm().stack.len()
            );
            let slot = slots.get(idx).copied().unwrap_or(Some(idx));
            let doc = self.engine.vm().get_global("document");
            let current = match slot.and_then(|slot| nodes.get(slot)) {
                Some((id, mode, _)) if !matches!(mode, ScriptMode::Module) => {
                    element::make_element(self.engine.vm(), *id as i64)
                }
                _ => JsValue::Null,
            };
            if let Some((_, mode, _)) = slot.and_then(|slot| nodes.get(slot)) {
                ready::before_script(self.engine.vm(), mode);
            }
            // Only a script the parser waits for can add to the source text.
            let blocking = matches!(slot.and_then(|slot| nodes.get(slot)), Some((_, ScriptMode::Blocking, _)));
            doc.set_hidden_property("__parserScript".into(), if blocking { current.clone() } else { JsValue::Null });
            doc.set_property(String::from("currentScript"), current);
            let result = match (hook.take(), slot) {
                (Some(callback), Some(index)) => self.engine.eval_debug(script, index as u32, callback),
                _ => self.engine.eval_shared(script),
            };
            doc.set_property(String::from("currentScript"), JsValue::Null);
            let finish = self.engine.vm().get_property_with_proto(&doc, "__endWrite");
            if blocking && finish.is_function() {
                self.engine.vm().call_value(&finish, &[], doc.clone());
            }
            doc.set_hidden_property("__parserScript".into(), JsValue::Null);

            // --- Per-script diagnostics ---
            let steps_used = self.engine.vm().steps;
            let hit_limit = steps_used > self.engine.vm().step_limit;
            if hit_limit {
                anyos_std::println!(
                    "[js] !! script #{} HIT STEP LIMIT ({}/{}) — execution aborted",
                    idx,
                    steps_used,
                    self.engine.vm().step_limit
                );
            } else {
                js_trace!(
                    "[js] script #{} completed: {} steps (limit {})",
                    idx,
                    steps_used,
                    self.engine.vm().step_limit
                );
            }

            // Check for unhandled exceptions.
            if self.engine.vm().last_exception.is_some() {
                anyos_std::println!("[js] !! script #{} EXCEPTION", idx);
                // The next script runs fresh, also after a failing handler.
                self.engine.vm().steps = 0;
                errors::settle(self.engine.vm(), "script");
            }

            // Print engine log messages from this script.
            {
                let logs = &self.engine.vm().engine_log;
                if !logs.is_empty() {
                    for log_msg in logs.iter() {
                        js_trace!("[js] engine #{}: {}", idx, log_msg);
                    }
                    self.engine.vm().engine_log.clear();
                }
            }

            // Flush console output after each script.
            for msg in self.engine.console_output() {
                js_trace!("[js] console #{}: {}", idx, msg);
                push_console_message(&mut self.console, msg.clone());
            }
            self.engine.clear_console();

            // Print first 80 chars of result if not undefined.
            if !matches!(result, JsValue::Undefined) {
                let r = alloc::format!("{:?}", result);
                let truncated = if r.len() > 80 { &r[..80] } else { &r };
                js_trace!("[js] result #{}: {}", idx, truncated);
            }

            self.install_immediate_scheduler_fast_path();
            self.install_serverjs_define_fast_path();

            #[cfg(feature = "host")]
            if std::env::var_os("LIBWEBVIEW_DEBUG_SCRIPT_EVAL").is_some() {
                let module_count = self.engine.eval(
                    "try{typeof require==='function'&&typeof require('__debug')==='object'?Object.keys(require('__debug').modulesMap||{}).length:-1}catch(e){-2}",
                );
                self.engine.vm().last_exception = None;
                self.engine.vm().pending_exception = None;
                self.engine.vm().frames.clear();
                self.engine.vm().stack.clear();

                let pending_sjs = self.engine.eval(
                    "try{document.querySelectorAll('script[data-sjs]:not([data-processed])').length}catch(e){-1}",
                );
                self.engine.vm().last_exception = None;
                self.engine.vm().pending_exception = None;
                self.engine.vm().frames.clear();
                self.engine.vm().stack.clear();

                let step_limit = self.engine.vm().step_limit;
                let last_exc = self.engine.vm().last_exception.is_some();
                let pending_exc = self.engine.vm().pending_exception.is_some();
                anyos_std::println!(
                    "[js-debug] after #{}: bytes={} steps={} limit={} last_exc={} pending_exc={} modules={:?} pending_sjs={:?}",
                    idx,
                    script.len(),
                    steps_used,
                    step_limit,
                    last_exc,
                    pending_exc,
                    module_count,
                    pending_sjs
                );
            }
        }
        if scripts.len() > script_count {
            anyos_std::println!(
                "[js] skipped {} script(s) (limit={})",
                scripts.len() - script_count,
                limits.max_scripts
            );
        }

        self.install_serverjs_define_fast_path();
        self.install_serverjs_root_fast_path();

        // Disable interception.
        drop(hooks);

        self.mutations = bridge.mutations;
        self.virtual_nodes = bridge.virtual_nodes;
        self.next_virtual_id = bridge.next_virtual_id;
        self.real_node_ids = bridge.real_node_ids;
        self.element_wrappers = bridge.element_wrappers;
        self.live_frames = bridge.live_frames;
        self.has_documents = bridge.has_documents;
        // Scripts share one document. Keep handlers registered by earlier slots.
        self.event_listeners.extend(bridge.event_listeners);
        self.apply_remove_listeners(&bridge.remove_listeners);
        self.pending_http_requests = bridge.pending_http_requests;
        self.pending_navigation_requests = bridge.pending_navigation_requests;
        self.next_timer_id = bridge.next_timer_id;
        if !bridge.cancelled_timers.is_empty() {
            self.timers.retain(|t| !bridge.cancelled_timers.contains(&t.id));
        }
        extend_pending_timers(&mut self.timers, bridge.timers);
        self.active_style_animations
            .extend(bridge.pending_style_animations);
        self.engine.vm().userdata = core::ptr::null_mut();
        crate::debug_surf!(
            "[js] execute_script_sources complete: {} mutations, {} listeners",
            self.mutations.len(),
            self.event_listeners.len()
        );
    }

    /// Execute all `<script>` tags in the DOM (inline only, skips external).
    ///
    /// This is the legacy method — prefer [`execute_script_sources`] with
    /// [`collect_script_entries`] for full external script support.
    ///
    /// * `url` — the current page URL, used to populate `window.location` /
    ///   `document.location` inside the JS environment.
    pub fn execute_scripts(&mut self, dom: &Dom, url: &str) {
        let entries = Self::collect_script_entries(dom);
        let scripts: Vec<String> = entries
            .into_iter()
            .filter_map(|e| match e {
                ScriptEntry::Inline { text, .. } => Some(text),
                ScriptEntry::External { .. } => None,
            })
            .collect();
        self.execute_script_sources(dom, url, &scripts);
    }

    /// The console also works in documents without any script.
    pub fn prepare_console(&mut self, dom: &Dom, url: &str) {
        if self.engine.vm().get_global("document").is_undefined() {
            self.execute_script_sources(dom, url, &[String::from(";")]);
        }
    }

    /// Set up all native host objects — zero JS injection.
    ///
    /// * `url`     — current page URL (populates `window.location`).
    /// * `cookies` — cookie string for this domain (populates `document.cookie`).
    fn setup_native_api(&mut self, dom: &Dom, url: &str, cookies: &str) {
        *self.history.borrow_mut() = History::new(url);
        let vm = self.engine.vm();
        js_trace!("[js] setup native api: event-callbacks begin");

        // Event callback storage (only tiny bit of eval for array init).
        vm.set_global(
            "__eventCallbacks",
            JsValue::Array(Rc::new(RefCell::new(JsArray::new()))),
        );
        js_trace!("[js] setup native api: event-callbacks done");

        // Create document object natively.
        js_trace!("[js] setup native api: document make begin");
        let doc = document::make_document(vm, dom, url, cookies);
        if self.http_get.as_ref().is_some_and(|h| h.first_party.is_some()) {
            document::install_session_cookie(&doc);
        }
        js_trace!("[js] setup native api: document make done");
        js_trace!("[js] setup native api: document global begin");
        vm.set_global("document", doc.clone());
        self.install_stage();
        let vm = self.engine.vm();
        js_trace!("[js] setup native api: document global done");

        // Extract origin (scheme + "://" + host) for localStorage key isolation.
        js_trace!("[js] setup native api: origin extract begin");
        let origin = extract_origin(url);
        js_trace!("[js] setup native api: origin extract done: {}", origin);

        // Create window object natively.
        js_trace!("[js] setup native api: window make begin");
        let win = window::make_window(vm, doc, &origin, self.viewport_width, self.viewport_height);
        // Keep the original realm prototype even if the page replaces
        // window.DOMException before play() or before an output reply.
        self.media.borrow_mut().exception_proto = Some(
            vm.get_property_with_proto(&win.get_property("DOMException"), "prototype")
        );
        js_trace!("[js] setup native api: window make done");
        js_trace!("[js] setup native api: global window begin");
        // The global bindings and their Window properties must refer to the
        // same realm. UMD loaders often detect the host via self.self.
        for key in ["window", "self", "globalThis"] {
            win.set_hidden_property(String::from(key), win.clone());
        }
        if self.parent_messages.is_some() {
            element::live_frame::messages::install_parent(vm, &win);
        }
        vm.set_global("window", win.clone());
        js_trace!("[js] setup native api: global window done");
        js_trace!("[js] setup native api: global self begin");
        vm.set_global("self", win.clone());
        js_trace!("[js] setup native api: global self done");
        js_trace!("[js] setup native api: global globalThis begin");
        vm.set_global("globalThis", win.clone());
        js_trace!("[js] setup native api: global globalThis done");


        // Browser semantics: `globalThis` is the Window object, so built-in
        // constructors and namespaces must also be visible as window properties.
        // Many modern bundles intentionally read `globalThis.Object`,
        // `globalThis.Symbol`, or typed-array constructors instead of bare
        // globals.  Keep these in sync before page scripts start.
        for key in &[
            "Object",
            "Array",
            "String",
            "Number",
            "Boolean",
            "Function",
            "Error",
            "TypeError",
            "RangeError",
            "ReferenceError",
            "SyntaxError",
            "URIError",
            "EvalError",
            "AggregateError",
            "Promise",
            "Map",
            "Set",
            "WeakMap",
            "WeakSet",
            "WeakRef",
            "FinalizationRegistry",
            "Date",
            "RegExp",
            "Symbol",
            "Proxy",
            "Reflect",
            "BigInt",
            "ArrayBuffer",
            "DataView",
            "Int8Array",
            "Uint8Array",
            "Uint8ClampedArray",
            "Int16Array",
            "Uint16Array",
            "Int32Array",
            "Uint32Array",
            "Float32Array",
            "Float64Array",
            "BigInt64Array",
            "BigUint64Array",
            "Math",
            "Intl",
            "JSON",
            "console",
            "parseInt",
            "parseFloat",
            "isNaN",
            "isFinite",
            "eval",
            "encodeURIComponent",
            "decodeURIComponent",
            "encodeURI",
            "decodeURI",
            "escape",
            "unescape",
            "Iterator",
            "Infinity",
            "NaN",
            "undefined",
        ] {
            let val = vm.get_global(key);
            if !val.is_undefined() || *key == "undefined" {
                win.set_property(String::from(*key), val);
            }
        }
        // Interfaces and namespaces are not enumerable on the global object.
        if let JsValue::Object(win) = &win {
            for (name, property) in win.borrow_mut().properties.iter_mut() {
                if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    property.enumerable = false;
                }
            }
        }

        // In browsers, window IS the global object — properties on window are directly
        // accessible as global variables (e.g. `MutationObserver` === `window.MutationObserver`).
        // Explicitly mirror all window constructors/functions as top-level globals so that
        // modern bundlers (Vite/React) that reference them without the `window.` prefix work.
        let names = [
            "Node",
            "Window",
            "Document",
            "HTMLDocument",
            "XMLDocument",
            "DocumentFragment",
            "Range",
            "ShadowRoot",
            "CharacterData",
            "CDATASection",
            "ProcessingInstruction",
            "DocumentType",
            "Text",
            "Comment",
            "Element",
            "HTMLElement",
            "NodeList",
            "HTMLCollection",
            "HTMLAnchorElement",
            "HTMLAreaElement",
            "HTMLBodyElement",
            "HTMLBRElement",
            "HTMLButtonElement",
            "HTMLCanvasElement",
            "HTMLDivElement",
            "HTMLFormElement",
            "HTMLHeadElement",
            "HTMLHeadingElement",
            "HTMLHtmlElement",
            "HTMLIFrameElement",
            "HTMLImageElement",
            "HTMLInputElement",
            "HTMLLabelElement",
            "HTMLLIElement",
            "HTMLLinkElement",
            "HTMLMediaElement",
            "HTMLMetaElement",
            "HTMLAudioElement",
            "HTMLVideoElement",
            "HTMLSourceElement",
            "HTMLPictureElement",
            "HTMLOptionElement",
            "HTMLTitleElement",
            "HTMLParagraphElement",
            "HTMLScriptElement",
            "HTMLSelectElement",
            "HTMLSlotElement",
            "HTMLSpanElement",
            "HTMLStyleElement",
            "HTMLTableElement",
            "HTMLTemplateElement",
            "HTMLTextAreaElement",
            "HTMLUListElement",
            "HTMLUnknownElement",
            "SVGElement",
            "SVGSVGElement",
            "SVGGraphicsElement",
            "SVGGeometryElement",
            "SVGTextContentElement",
            "Attr",
            "NodeFilter",
            "CustomElementRegistry",
            "customElements",
            "CSSStyleSheet",
            "CSSStyleDeclaration",
            "MutationObserver",
            "ResizeObserver",
            "IntersectionObserver",
            "AbortController",
            "AbortSignal",
            "Blob",
            "DOMStringMap",
            "DOMTokenList",
            "ReadableStream",
            "ReadableStreamDefaultReader",
            "ReadableStreamDefaultController",
            "queueMicrotask",
            "TextEncoder",
            "TextDecoder",
            "URL",
            "URLSearchParams",
            "EventTarget",
            "CustomEvent",
            "MessageEvent",
            "PopStateEvent",
            "UIEvent",
            "Event",
            "AnimationEvent",
            "Animation",
            "KeyframeEffect",
            "TransitionEvent",
            "MouseEvent",
            "KeyboardEvent",
            "InputEvent",
            "FocusEvent",
            "WheelEvent",
            "PointerEvent",
            "MessageChannel",
            "MessagePort",
            "IdleDeadline",
            "DOMException",
            "requestIdleCallback",
            "cancelIdleCallback",
            "structuredClone",
            "DOMParser",
            "performance",
            "Performance",
            "PerformanceEntry",
            "PerformanceMark",
            "PerformanceMeasure",
            "PerformanceTiming",
            "PerformanceNavigation",
            "PerformanceResourceTiming",
            "PerformanceNavigationTiming",
            "history",
            "location",
            "localStorage",
            "sessionStorage",
            "navigator",
            "Navigator",
            "PluginArray",
            "MimeTypeArray",
            "screen",
            "visualViewport",
            "matchMedia",
            "CSS",
            "getSelection",
            "scrollTo",
            "scrollBy",
            "addEventListener",
            "removeEventListener",
            "dispatchEvent",
            "__shady_native_addEventListener",
            "__shady_native_removeEventListener",
            "__shady_native_dispatchEvent",
            "setTimeout",
            "setInterval",
            "clearTimeout",
            "clearInterval",
            "requestAnimationFrame",
            "cancelAnimationFrame",
            "atob",
            "btoa",
            "fetch",
            "XMLHttpRequest",
            "XMLHttpRequestEventTarget",
            "XMLHttpRequestUpload",
            "Headers",
            "Request",
            "Response",
            "confirm",
            "prompt",
            "Crypto",
            "crypto",
        ];
        for key in names.iter().chain(&window::SVG_SHAPES) {
            js_trace!("[js] setup native api: mirror {} begin", key);
            let val = win.get_property(key);
            if !val.is_undefined() {
                vm.set_global(key, val);
                js_trace!("[js] setup native api: mirror {} done", key);
            } else {
                js_trace!("[js] setup native api: mirror {} skipped(undefined)", key);
            }
        }

        // Top-level constructors/functions from window.
        js_trace!("[js] setup native api: top-level globals begin");
        vm.set_global("alert", native_fn("alert", window::native_alert));
        vm.set_global("fetch", native_fn("fetch", fetch::native_fetch));
        let web_socket = websocket::constructor(vm);
        win.set_property("WebSocket".into(), web_socket.clone());
        vm.set_global("WebSocket", web_socket);
        let event_source = event_source::constructor(vm);
        win.set_property("EventSource".into(), event_source.clone());
        vm.set_global("EventSource", event_source);
        let headers = win.get_property("Headers");
        vm.set_global("Headers", headers);
        let request = win.get_property("Request");
        vm.set_global("Request", request);
        vm.set_global(
            "Image",
            native_ctor_fn("Image", document::native_image_ctor),
        );
        let form_data = window::make_native_constructor(vm, "FormData", native_formdata_ctor, None);
        win.set_property("FormData".into(), form_data.clone());
        vm.set_global("FormData", form_data);
        // The first object of each kind fills the shared prototype.
        for name in ["URLSearchParams", "Headers", "FormData"] {
            let JsValue::Function(constructor) = vm.get_global(name) else { continue };
            let kind = constructor.borrow().kind.clone();
            if let libjs::value::FnKind::Native(create) = kind {
                create(vm, &[]);
            }
        }
        own_data::install(vm, &win);
        js_trace!("[js] setup native api: top-level globals done");

        // Timer globals.
        js_trace!("[js] setup native api: timer globals begin");
        vm.set_global("setTimeout", native_fn("setTimeout", native_set_timeout));
        vm.set_global("setInterval", native_fn("setInterval", native_set_interval));
        vm.set_global(
            "setImmediate",
            native_fn("setImmediate", native_set_immediate),
        );
        vm.set_global(
            "clearTimeout",
            native_fn("clearTimeout", native_clear_timeout),
        );
        vm.set_global(
            "clearInterval",
            native_fn("clearInterval", native_clear_interval),
        );
        vm.set_global(
            "clearImmediate",
            native_fn("clearImmediate", native_clear_timeout),
        );
        vm.set_global(
            "requestAnimationFrame",
            native_fn("requestAnimationFrame", native_request_animation_frame),
        );
        vm.set_global(
            "cancelAnimationFrame",
            native_fn("cancelAnimationFrame", native_clear_timeout),
        );
        js_trace!("[js] setup native api: timer globals done");

        // HTML forwards some handlers of body to the window. Install
        // it before author scripts so assigning or clearing window.onload
        // replaces it. Compile the attribute without running it here.
        for (name, source) in handler_attributes::of_window(dom) {
            let vm = self.engine.vm();
            let ctor = vm.get_global("Function");
            let args = [JsValue::String("event".into()), JsValue::String(source.into())];
            let handler = vm.call_value(&ctor, &args, JsValue::Undefined);
            if let Some(error) = vm.last_exception.take().or(vm.pending_exception.take()) {
                self.push_console_line(alloc::format!("[body {name}] {}", js_exception_summary(&error)));
            } else if matches!(handler, JsValue::Function(_)) {
                win.set_property(name.into(), handler);
            }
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
            mutations: Vec::new(), pending: Default::default(), base: Default::default(),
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
        drop(hooks);

        self.collect_engine_console();
        self.mutations.extend(bridge.mutations);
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
        self.measurement_css = None;
        self.mouse_pointer.set(MousePointer::default());
        self.canvases.borrow_mut().clear();
        self.workers = Rc::default();
        self.fonts = Rc::default();
        self.element_wrappers.clear();
        self.live_frames.clear();
        self.late = Default::default();
        self.parent_messages = None;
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

    /// Replacing markup detaches an entire subtree. Drop the cache's
    /// ownership of those wrappers together, then restore entries that
    /// remain reachable (e.g. references in scripts or pending events).
    /// The detached DOM nodes themselves remain valid for reinsertion.
    fn release_replaced_wrappers(&mut self, dom: &Dom, roots: &[usize]) {
        if roots.is_empty() || self.element_wrappers.is_empty() {
            return;
        }
        let mut pending = roots.to_vec();
        let mut released = Vec::new();
        let mut remaining = dom.nodes.len();
        while let Some(id) = pending.pop() {
            if remaining == 0 {
                break;
            }
            remaining -= 1;
            if let Some(node) = dom.nodes.get(id) {
                pending.extend_from_slice(&node.children);
            }
            if let Some(JsValue::Object(wrapper)) = self.element_wrappers.remove(&(id as i64)) {
                released.push((id as i64, Rc::downgrade(&wrapper)));
            }
        }
        for (id, weak) in released {
            if let Some(wrapper) = weak.upgrade() {
                self.element_wrappers.insert(id, JsValue::Object(wrapper));
            }
        }
    }

    /// Apply recorded mutations to the real DOM.
    /// Returns a map from virtual_id → real NodeId for newly created elements.
    pub fn apply_mutations(&mut self, dom: &mut Dom) -> BTreeMap<i64, usize> {
        self.document_changed();
        let mut mutations = core::mem::take(&mut self.mutations);
        let host_side_effects: Vec<DomMutation> = mutations
            .iter()
            .filter(|m| {
                matches!(
                    m,
                    DomMutation::SetCookie { .. }
                        | DomMutation::FormSubmit { .. }
                        | DomMutation::FormReset { .. }
                )
            })
            .cloned()
            .collect();
        let mut id_map: BTreeMap<i64, usize> = BTreeMap::new();
        let first_new = dom.nodes.len();
        let mut changed_images = Vec::new();

        for m in &mut mutations {
            let is_comment = matches!(m, DomMutation::CreateComment { .. });
            match m {
                DomMutation::CreateElement { virtual_id, tag } => {
                    // From here on the attributes are read from the document.
                    let attrs = self.virtual_nodes.find_mut(*virtual_id).map(|node| core::mem::take(&mut node.attrs));
                    let node = virtual_element_type(tag, attrs.unwrap_or_default());
                    let real_id = dom.add_node(node, None);
                    id_map.insert(*virtual_id, real_id);
                    self.real_node_ids.insert(*virtual_id, real_id);
                }
                DomMutation::CreateTextNode { virtual_id, text }
                | DomMutation::CreateComment { virtual_id, text } => {
                    let text = core::mem::take(text);
                    let kind = if is_comment { NodeType::Comment(text) } else { NodeType::Text(text) };
                    let real_id = dom.add_node(kind, None);
                    id_map.insert(*virtual_id, real_id);
                    self.real_node_ids.insert(*virtual_id, real_id);
                }
                _ => {}
            }
        }

        // A virtual element becomes a real arena node at commit. Keep its
        // object identity and update the dispatch ID, including any listeners
        // installed by the creating script before the DOM was flushed.
        if !self.canvases.borrow().is_empty() {
            let mut store=self.canvases.borrow_mut();
            for (&virtual_id, &real_id) in &id_map {
                if let Some(canvas) = store.remove(&virtual_id) {
                    store.insert(real_id as i64, canvas);
                }
            }
        }
        if !id_map.is_empty() {
            self.media.borrow_mut().nodes_committed(&id_map);
        }
        for (&virtual_id, &real_id) in &id_map {
            if let Some(JsValue::Object(element)) = self.element_wrappers.remove(&virtual_id) {
                {
                    let mut obj = element.borrow_mut();
                    obj.set_hook_data = real_id as *mut u8;
                    obj.set(String::from("__nodeId"), JsValue::Number(real_id as f64));
                }
                self.element_wrappers.insert(real_id as i64, JsValue::Object(element));
            }
        }
        for listener in &mut self.event_listeners {
            if let Some(offset) = (usize::MAX - 2).checked_sub(listener.node_id) {
                if let Ok(index) = i64::try_from(offset) {
                    if let Some(id) = id_map.get(&(-1 - index)) {
                        listener.node_id = *id;
                    }
                }
            }
        }

        for m in &mutations {
            match m {
                DomMutation::CreateElement { .. } | DomMutation::CreateTextNode { .. } | DomMutation::CreateComment { .. } => {}
                DomMutation::PromoteDialog { node_id } => {
                    if let Some(id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if dom.tag(id) == Some(crate::dom::Tag::Dialog) && dom.attr(id, "open").is_some() {
                            dom.modal_dialogs.retain(|&other| other != id);
                            dom.modal_dialogs.push(id);
                        }
                    }
                }
                DomMutation::SetAttribute {
                    node_id,
                    name,
                    value,
                } => {
                    if debug_class_mutations_enabled()
                        && name.eq_ignore_ascii_case("class")
                        && (debug_all_class_mutations_enabled()
                            || value.contains("max-w-7xl")
                            || value.contains("text-center")
                            || value.contains("relative mx-auto")
                            || value.contains("max-w-4xl"))
                    {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-debug] apply SetAttribute class node_id={} value={}",
                            node_id, value
                        );
                    }
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if real_id < first_new && self.invalidate_image_outcome(real_id, name) {
                            changed_images.push(real_id);
                        }
                        dom.set_attr(real_id, name, value);
                    } else if *node_id < 0 {
                        if let Some(vn) = self.virtual_nodes.find_mut(*node_id)
                        {
                            if let Some((_, existing)) =
                                vn.attrs.iter_mut().find(|(k, _)| k == name)
                            {
                                *existing = value.clone();
                            } else {
                                vn.attrs.push((name.clone(), value.clone()));
                            }
                        }
                    }
                }
                DomMutation::RemoveAttribute { node_id, name } => {
                    if debug_class_mutations_enabled() && name.eq_ignore_ascii_case("class") {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-debug] apply RemoveAttribute class node_id={}",
                            node_id
                        );
                    }
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if real_id < first_new && self.invalidate_image_outcome(real_id, name) {
                            changed_images.push(real_id);
                        }
                        dom.remove_attr(real_id, name);
                    } else if *node_id < 0 {
                        if let Some(vn) = self.virtual_nodes.find_mut(*node_id)
                        {
                            vn.attrs.retain(|(k, _)| k != name);
                        }
                    }
                }
                DomMutation::StyleSheetChanged => {}
                DomMutation::SetTextContent { node_id, text } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if let Some(node) = dom.nodes.get(real_id) {
                            self.release_replaced_wrappers(dom, &node.children);
                        }
                        dom.set_text(real_id, text);
                    } else if *node_id < 0 {
                        if let Some(vn) = self.virtual_nodes.find_mut(*node_id)
                        {
                            vn.text_content = text.clone();
                        }
                    }
                }
                DomMutation::AppendChild {
                    parent_id,
                    child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_child = resolve_id(*child_id, &id_map, &self.real_node_ids);
                    if debug_dom_apply_enabled() {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-apply] AppendChild parent={} child={} -> parent={:?} child={:?}",
                            parent_id, child_id, real_parent, real_child
                        );
                    }
                    if let (Some(p), Some(c)) = (real_parent, real_child) {
                        dom.append_child(p, c);
                    }
                }
                DomMutation::RemoveChild {
                    parent_id,
                    child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_child = resolve_id(*child_id, &id_map, &self.real_node_ids);
                    if let (Some(p), Some(c)) = (real_parent, real_child) {
                        dom.remove_child(p, c);
                    }
                }
                DomMutation::InsertBefore {
                    parent_id,
                    new_child_id,
                    ref_child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_new = resolve_id(*new_child_id, &id_map, &self.real_node_ids);
                    let real_ref = resolve_id(*ref_child_id, &id_map, &self.real_node_ids);
                    if debug_dom_apply_enabled() {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-apply] InsertBefore parent={} new={} ref={} -> parent={:?} new={:?} ref={:?}",
                            parent_id, new_child_id, ref_child_id, real_parent, real_new, real_ref
                        );
                    }
                    if let (Some(p), Some(n)) = (real_parent, real_new) {
                        if let Some(r) = real_ref {
                            dom.insert_before(p, n, r);
                        } else {
                            dom.append_child(p, n);
                        }
                    }
                }
                DomMutation::ReplaceChild {
                    parent_id,
                    new_child_id,
                    old_child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_new = resolve_id(*new_child_id, &id_map, &self.real_node_ids);
                    let real_old = resolve_id(*old_child_id, &id_map, &self.real_node_ids);
                    if let (Some(p), Some(n), Some(o)) = (real_parent, real_new, real_old) {
                        if n != o && dom.get(o).parent == Some(p) {
                            dom.insert_before(p, n, o);
                            // A cyclic insertion is rejected by the DOM. Keep
                            // the original node when the move did not happen.
                            if dom.get(n).parent == Some(p) {
                                dom.remove_child(p, o);
                            }
                        }
                    }
                }
                DomMutation::RemoveNode { node_id } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        // Remove from parent.
                        if let Some(pid) = dom.nodes.get(real_id).and_then(|n| n.parent) {
                            dom.remove_child(pid, real_id);
                        }
                    }
                }
                DomMutation::SetInnerHTML { node_id, html } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        // Remove old children.
                        let children: Vec<usize> = dom
                            .nodes
                            .get(real_id)
                            .map(|n| n.children.clone())
                            .unwrap_or_default();
                        if let Some(JsValue::Object(parent)) = self.element_wrappers.get(&(real_id as i64)) {
                            element::defer_children(&mut parent.borrow_mut());
                        }
                        self.release_replaced_wrappers(dom, &children);
                        for cid in children {
                            dom.remove_child(real_id, cid);
                        }
                        // Parse HTML fragment and adopt new children.
                        if !html.is_empty() {
                            let fragment = crate::html::parse_fragment(html);
                            dom.adopt_children_from(real_id, &fragment);
                        }
                    }
                }
                DomMutation::SetOuterHTML { node_id, html } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        let Some(parent_id) = dom.nodes.get(real_id).and_then(|n| n.parent) else {
                            continue;
                        };
                        // Position of the node among its siblings.
                        let pos = dom
                            .nodes
                            .get(parent_id)
                            .and_then(|p| p.children.iter().position(|&c| c == real_id));
                        self.release_replaced_wrappers(dom, &[real_id]);
                        dom.remove_child(parent_id, real_id);
                        if !html.is_empty() {
                            let fragment = crate::html::parse_fragment(html);
                            let before_len =
                                dom.nodes.get(parent_id).map(|p| p.children.len()).unwrap_or(0);
                            dom.adopt_children_from(parent_id, &fragment);
                            // adopt_children_from appends; move the new nodes to
                            // the original position to preserve sibling order.
                            if let (Some(pos), Some(parent)) =
                                (pos, dom.nodes.get_mut(parent_id))
                            {
                                let appended: Vec<usize> =
                                    parent.children.split_off(before_len);
                                for (offset, cid) in appended.into_iter().enumerate() {
                                    let insert_at =
                                        (pos + offset).min(parent.children.len());
                                    parent.children.insert(insert_at, cid);
                                }
                            }
                        }
                    }
                }
                DomMutation::SetStyleProperty {
                    node_id,
                    property,
                    value,
                } => {
                    // Store style as a `style` attribute for now.
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        let existing = dom.attr(real_id, "style").unwrap_or("");
                        let new_style = crate::css::update_inline_style(existing, property, value);
                        dom.set_attr(real_id, "style", &new_style);
                    }
                }
                DomMutation::SetCookie { .. } => {
                    // Cookie mutations do not modify the DOM tree.
                    // The host application (e.g. surf) reads these via
                    // `take_mutations()` and updates its cookie jar.
                }
                DomMutation::SetScrollTop { .. } | DomMutation::SetScrollLeft { .. } => {
                    // Scroll offset mutations do not modify the DOM tree.
                    // They are consumed by WebView::apply_scroll_offsets()
                    // and applied to LayoutBox.scroll_top/scroll_left before rendering.
                }
                DomMutation::FormSubmit { .. } | DomMutation::FormReset { .. } => {
                    // Form actions do not modify the DOM tree.
                    // They are consumed by WebView::drain_form_submits/resets().
                }
            }
        }
        // The DOM maintains parent links on each operation. Replaying earlier
        // appends here would resurrect children removed by a later textContent,
        // innerHTML or replaceChildren in the same commit.
        for id in changed_images.into_iter().chain(first_new..dom.nodes.len()) {
            if dom.tag(id) != Some(crate::dom::Tag::Img) && !dom.has_tag_name(id, "a-img") {
                continue;
            }
            dom.blob_sources.remove(&id);
            if let Some(src) = dom.requested_image_source(id) {
                if src.url.starts_with("blob:") && self.has_image_blob(src.url) {
                    let url = String::from(src.url);
                    dom.blob_sources.insert(id, url);
                }
            }
        }
        if dom.html_clicks {
            let written = mutations.iter().filter_map(|change| match change {
                DomMutation::SetAttribute { node_id, name, .. } if handler_attributes::is_handler(name) =>
                    resolve_id(*node_id, &id_map, &self.real_node_ids),
                _ => None,
            }).collect::<Vec<_>>();
            self.adopt_handler_attributes(dom, written.into_iter().chain(first_new..dom.nodes.len()));
        }
        self.mutations.extend(host_side_effects);
        id_map
    }

    /// Resolve script focus after any virtual node ids have been committed.
    pub fn keyboard_target(&mut self, dom: &Dom) -> Option<usize> {
        let doc = self.engine.get_global("document");
        let active = doc.get_property("__activeElement");
        let id = element::extract_node_id_pub(&active);
        let resolved = usize::try_from(id).ok().or_else(|| self.real_node_ids.get(id));
        if let Some(dialog) = dom.active_modal() {
            return Some(resolved.filter(|&target| dom.within(target, dialog)).unwrap_or(dialog));
        }
        if let Some(target) = resolved {
            let mut cursor = Some(target);
            while let Some(index) = cursor {
                let node = dom.nodes.get(index)?;
                if index == 0 {
                    return Some(target);
                }
                cursor = node.parent;
            }
            doc.set_hidden_property("__activeElement".into(), JsValue::Null);
        }
        dom.find_body()
    }

    /// Dispatch an event per the W3C DOM Events Level 3 algorithm (§10.3).
    ///
    /// Three phases in order:
    /// 1. **Capture** (eventPhase=1) — listeners registered with `capture:true`,
    ///    fired from the document root down to the parent of `node_id`.
    /// 2. **At-target** (eventPhase=2) — all listeners on `node_id` itself,
    ///    regardless of the capture flag.
    /// 3. **Bubble** (eventPhase=3) — listeners registered with `capture:false`,
    ///    fired from the parent of `node_id` up to the root.
    ///    Skipped when `bubbles` is false (focus, blur, scroll, load, …).
    ///
    /// Returns `true` when the default action should proceed (`preventDefault()`
    /// was not called), `false` when it was cancelled.
    pub fn dispatch_event(
        &mut self,
        dom: &Dom,
        node_id: usize,
        event_name: &str,
        data: &EventData,
    ) -> bool {
        // Build the event path root-first: [root, …, parent, target].
        // Per spec §10.3 step 3 this is the "event path" used for all three phases.
        let path: Vec<usize> = {
            let mut chain = Vec::new();
            let mut cur = Some(node_id);
            while let Some(id) = cur {
                chain.push(id);
                cur = dom.nodes.get(id).and_then(|n| n.parent);
            }
            chain.reverse(); // now root → target
            chain
        };

        // Installed listeners stay immutable throughout dispatch, while the
        // bridge collects additions and removals. Filter in registration
        // order once instead of rescanning every unrelated handler for every
        // ancestor during both capture and bubbling.
        let forced = self.forced_turn();
        let listeners: Vec<_> = self.event_listeners.iter()
            .filter(|listener| listener.on_path(&path, event_name))
            // The load of an element never visits the window.
            .filter(|listener| event_name != "load" || listener.node_id != usize::MAX)
            .collect();
        let escape = matches!(data, EventData::Keyboard { key_code: 27, .. });
        let dismiss = if event_name == "keydown" && escape { dom.active_modal() } else { None };
        let popovers = self.native_api_initialized && element::popover::concerned(dom, &path, event_name, escape);
        if !popovers && listeners.is_empty() && dismiss.is_none() && !matches!(data, EventData::DialogSubmit { .. } | EventData::MoveFocus { .. }) {
            return true;
        }

        // Whether this event type bubbles by default.
        // (focus/blur/scroll/load do not bubble — they have focused-capture semantics.)
        let bubbles = !matches!(
            event_name,
            "focus" | "blur" | "scroll" | "load" | "unload" | "error" | "volumechange" | "mouseenter" | "mouseleave"
                | "pointerenter" | "pointerleave"
        );
        let cancelable = !matches!(event_name, "scroll" | "load" | "unload" | "volumechange");

        // A standalone event gets its own execution budget. The preceding
        // script and older events may already have consumed theirs.
        self.engine.vm().steps = 0;
        // Set up bridge so DOM-access and event-control native functions work.
        let mut bridge = DomBridge {
            dom: dom as *const Dom,
            mutations: Vec::new(), pending: Default::default(), base: Default::default(),
            event_listeners: Vec::new(),
            focus: None,
            installed_event_listeners: &self.event_listeners as *const Vec<EventListener>,
            next_virtual_id: self.next_virtual_id,
            virtual_nodes: core::mem::take(&mut self.virtual_nodes),
            real_node_ids: core::mem::take(&mut self.real_node_ids),
            geometry: self.geometry.clone(), prepared: self.prepared.clone(),
            stuck: self.stuck.clone(),
            measurement: measurement::PendingLayout::new(self),
            forced,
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

        // Build the event object with full W3C properties.
        let target_el = element::make_element(self.engine.vm(), node_id as i64);
        let entries = element::live_event_path(self.engine.vm(), &target_el, node_id, true);
        if popovers && !escape {
            element::popover::input(self.engine.vm(), "beside", &target_el);
        }
        let evt = build_event_object(self.engine.vm(), event_name, data, target_el.clone(), bubbles, cancelable);
        evt.set_property("composedPath".into(), native_fn("composedPath", element::composed_path));
        // Capture runs from the window down. The target receives both sets of
        // listeners. Each ancestor sees a view scoped to its shadow boundary.
        let mut deliver = |entry: &element::EventPathEntry, phase: u8| {
            let mut matching = listeners.iter().filter(|listener| {
                listener.node_id == entry.key && (phase == 2 || listener.capture == (phase == 1))
            }).peekable();
            if !bridge.immediate_stopped && matching.peek().is_some() {
                element::expose_event_path(&evt, &entries, entry, phase as f64);
                for listener in matching {
                    listener.invoke(self.engine.vm(), &evt, &entry.node);
                    if bridge.immediate_stopped {
                        break;
                    }
                }
            }
            !bridge.propagation_stopped && !bridge.immediate_stopped
        };
        if let EventData::MoveFocus { to } = data {
            element::move_focus(self.engine.vm(), entries[0].node.clone(), *to);
        } else if entries.iter().skip(1).rev().all(|entry| deliver(entry, 1))
            && deliver(&entries[0], 2) && bubbles
        {
            for entry in entries.iter().skip(1) {
                if !deliver(entry, 3) {
                    break;
                }
            }
        }
        element::clear_event_path(&evt, &entries);
        let allowed = !evt.get_property("defaultPrevented").to_boolean();

        if let EventData::DialogSubmit { submitter } = data {
            if allowed {
                element::finish_dialog_form(self.engine.vm(), node_id as i64, *submitter);
            }
        }
        let used = popovers && allowed
            && element::popover::input(self.engine.vm(), if escape { "escape" } else { "click" }, &target_el);
        if let Some(id) = dismiss.filter(|_| allowed && !used) {
            element::cancel_dialog(self.engine.vm(), id);
        }

        // Preserve the child bridge through the microtask checkpoint.
        self.engine.vm().drain_microtasks();
        drop(hooks);

        // Collect all side-effects from the dispatch.
        self.active_style_animations.extend(bridge.pending_style_animations);
        self.collect_engine_console();
        self.mutations.extend(bridge.mutations);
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
        self.engine.vm().userdata = core::ptr::null_mut();

        allowed
    }

    pub fn has_event_listener_for_node_path(
        &self,
        dom: &Dom,
        node_id: usize,
        event_name: &str,
    ) -> bool {
        let mut path = Vec::new();
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            path.push(id);
            cur = dom.nodes.get(id).and_then(|n| n.parent);
        }
        self.event_listeners.iter().any(|listener| listener.on_path(&path, event_name))
    }

    /// Advance timers by `delta_ms` and execute any that are due.
    /// Returns the number of timers fired.
    pub fn tick(&mut self, dom: &Dom, delta_ms: u64) -> usize {
        self.tick_with_budget(dom, delta_ms, usize::MAX)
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
    // Mutating existing data values avoids invoking the JS setter hook and
    // feeding the movement back to the renderer as another request.
    pub(super) fn record_scroll(&mut self, node: usize, top: i32, left: i32) {
        if let Some(JsValue::Object(element)) = self.element_wrappers.get(&(node as i64)) {
            let mut element = element.borrow_mut();
            for (name, value) in [("scrollTop", top), ("scrollLeft", left)] {
                let value = JsValue::Number(value as f64);
                if let Some(prop) = element.properties.get_mut(name) {
                    if prop.getter().is_none() && prop.setter().is_none() && prop.writable {
                        prop.value = value;
                    }
                } else {
                    element.properties.insert(name.into(), libjs::value::Property::hidden(value));
                    element.invalidate_shape();
                }
            }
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
            || self.live_frames.values().any(|frame| frame.has_pending_js_work()) || self.workers_pending()
    }

    fn run_microtask_checkpoint(&mut self, dom: &Dom) -> bool {
        if !self.has_pending_microtasks() {
            return false;
        }

        #[cfg(feature = "host")]
        if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
            eprintln!("[js-dom-debug] drain microtasks");
        }

        let mut bridge = DomBridge {
            dom: dom as *const Dom,
            mutations: Vec::new(), pending: Default::default(), base: Default::default(),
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

        self.engine
            .set_step_limit(configured_timer_callback_step_limit());
        self.engine.vm().steps = 0;
        self.engine.vm().drain_microtasks();

        #[cfg(feature = "host")]
        if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
            if let Some(ref exc) = self.engine.vm().last_exception {
                eprintln!(
                    "[js-dom-debug] microtask exception: {}",
                    js_exception_summary(exc)
                );
            }
            if let Some(ref exc) = self.engine.vm().pending_exception {
                eprintln!(
                    "[js-dom-debug] microtask pending exception: {}",
                    js_exception_summary(exc)
                );
            }
        }

        self.engine.vm().last_exception = None;
        self.engine.vm().pending_exception = None;
        self.engine.vm().frames.clear();
        self.engine.vm().stack.clear();

        drop(hooks);
        self.collect_engine_console();
        for log_msg in self.engine.vm().engine_log.iter() {
            js_trace!("[js] microtask: {}", log_msg);
        }
        self.engine.vm().engine_log.clear();

        let produced_work = !bridge.mutations.is_empty()
            || !bridge.event_listeners.is_empty()
            || !bridge.remove_listeners.is_empty()
            || !bridge.pending_http_requests.is_empty()
            || !bridge.pending_navigation_requests.is_empty()
            || bridge.sockets.borrow().requests() != 0
            || !bridge.pending_style_animations.is_empty()
            || !bridge.motion_final_styles.is_empty()
            || !bridge.timers.is_empty();

        self.mutations.extend(bridge.mutations);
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
        self.active_style_animations
            .extend(bridge.pending_style_animations);
        if !bridge.cancelled_timers.is_empty() {
            self.timers.retain(|t| !bridge.cancelled_timers.contains(&t.id));
        }
        extend_pending_timers(&mut self.timers, bridge.timers);
        self.engine.vm().userdata = core::ptr::null_mut();

        produced_work
    }

    /// Advance timers by `delta_ms`, executing at most `max_callbacks` due
    /// callbacks. Due timers beyond the budget remain queued for the next host
    /// tick so timer-heavy pages cannot monopolize the UI thread.
    pub fn tick_with_budget(&mut self, dom: &Dom, delta_ms: u64, max_callbacks: usize) -> usize {
        self.tick_with_http_burst(dom, delta_ms, max_callbacks, 0)
    }

    /// The detached worker can spend spare transport slots on overdue
    /// timers. Ordinary foreground ticks keep their strict callback cap.
    pub(crate) fn tick_with_http_burst(
        &mut self, dom: &Dom, delta_ms: u64, max_callbacks: usize, extra_http: usize,
    ) -> usize {
        self.total_elapsed_ms = self.total_elapsed_ms.saturating_add(delta_ms);
        let document = self.engine.vm().get_global("document");
        document.get_property("timeline").set_property(
            "currentTime".into(), JsValue::Number(self.total_elapsed_ms as f64),
        );
        self.submit_late(dom);
        for frame in self.live_frames.values_mut() {
            if frame.has_pending_js_work() {
                frame.run_timers(delta_ms, max_callbacks);
            }
        }

        self.drain_frame_messages(dom);
        self.run_workers(dom, delta_ms, max_callbacks);

        // Event handlers run on the JS worker, never in the network or UI
        // callback. Ignore an obsolete completion after a source change.
        let mut fired = 0usize;
        // A burst of completed HTTP requests must leave time for timers and images.
        let extra = if max_callbacks > 2 { extra_http } else { 0 };
        let burst_limit = max_callbacks.saturating_add(extra);
        let start = if extra > 0 { anyos_std::sys::uptime_ms() } else { 0 };
        if let Some(queue) = self.xhr_queue().filter(|queue| queue.pending()).cloned() {
            while fired < max_callbacks.min(2) + extra {
                if fired >= 2 && anyos_std::sys::uptime_ms().wrapping_sub(start) >= 8 {
                    break;
                }
                let Some((target, reply)) = queue.next() else { break };
                if let xhr_async::Target::Late(serial) = target {
                    self.late.finish(serial, reply);
                    fired += 1;
                    continue;
                }
                self.run_with_dom(dom, |engine| target.complete(engine.vm(), reply));
                fired += 1;
            }
        }
        let http_extra = fired.saturating_sub(2);
        let max_callbacks = max_callbacks.saturating_add(http_extra);
        // A stream of completed images can fill every worker turn. Leave
        // one slot for an already-due timer, while still allowing media
        // callbacks to advance. Untimed idle work does not reserve a slot.
        let reserve_timer = max_callbacks.saturating_sub(fired) > 1
            && (!self.image_events.is_empty() || self.has_pending_media_events() || !self.scroll_events.is_empty())
            && self.timers.iter().any(|timer| {
                let elapsed = timer.elapsed_ms.saturating_add(delta_ms);
                elapsed >= timer.delay_ms && timer.kind.idle_timeout(elapsed) != Some(false)
            });
        let event_budget = max_callbacks - usize::from(reserve_timer);
        while fired < event_budget && self.dispatch_opening(dom) {
            fired += 1;
        }
        while fired < event_budget && self.dispatch_metadata(dom) {
            fired += 1;
        }
        while fired < event_budget {
            let Some(event) = self.video_events.pop_front() else { break };
            self.dispatch_video_update(dom, event);
            fired += 1;
        }
        // Events queued from a listener belong to the next task turn.
        let volume_count = self.media.borrow().volume_events.len();
        for _ in 0..volume_count.min(event_budget.saturating_sub(fired)) {
            let Some(key) = self.media.borrow_mut().volume_events.pop_front() else { break };
            if let Some(id) = self.resolve_style_node(key).filter(|&id| id < dom.nodes.len()) {
                self.dispatch_event(dom, id, "volumechange", &EventData::None);
            }
            fired += 1;
        }
        while fired < event_budget {
            let Some((id, _)) = self.scroll_events.pop_first() else { break };
            if id < dom.nodes.len() && self.has_event_listener_for_node_path(dom, id, "scroll") {
                self.dispatch_event(dom, id, "scroll", &EventData::None);
                fired += 1;
            }
        }
        // Events queued by a listener belong to the next turn.
        for _ in 0..self.style_events.len().min(event_budget.saturating_sub(fired)) {
            fired += usize::from(self.deliver_style_event(dom));
        }
        if fired < event_budget && self.deliver_page_scroll(dom) {
            fired += 1;
        }
        // Share the detached worker's short burst with image completions.
        // Coalescing their DOM writes saves full style and layout passes.
        let image_limit = event_budget.saturating_add(extra - http_extra);
        while fired < image_limit && !self.image_events.is_empty() {
            if fired >= event_budget && anyos_std::sys::uptime_ms().wrapping_sub(start) >= 8 {
                break;
            }
            let Some(id) = self.image_events.pop_front() else { break };
            let Some((url, event)) = self.image_outcomes.get(&id) else { continue };
            if id < dom.nodes.len() && dom.requested_image_source(id).is_some_and(|s| s.url == url) {
                let event = *event;
                self.dispatch_event(dom, id, event, &EventData::None);
                fired += 1;
            }
        }
        let max_callbacks = max_callbacks.saturating_add(fired.saturating_sub(event_budget));
        if fired < event_budget && self.intersections.borrow().dirty {
            let viewport = [self.viewport_width, self.viewport_height];
            let time = self.total_elapsed_ms;
            self.run_with_dom(dom, |engine| intersection::sample(engine.vm(), viewport, time));
            fired += 1;
        }
        while fired < event_budget && self.deliver_stage(dom) {
            fired += 1;
        }
        if self.timers.is_empty() {
            self.run_microtask_checkpoint(dom);
            return fired;
        }

        let mut keep = Vec::new();
        let timers = core::mem::take(&mut self.timers);

        // Advance elapsed time for every timer first, then run due timers in
        // order of how overdue they are. Processing in registration order
        // starved late-registered timers (e.g. a news ticker registered after
        // dozens of analytics intervals) whenever the per-tick callback
        // budget was exhausted: the same early timers won every tick.
        let mut slots: Vec<Option<PendingTimer>> = timers
            .into_iter()
            .map(|mut t| {
                t.elapsed_ms = t.elapsed_ms.saturating_add(delta_ms);
                Some(t)
            })
            .collect();
        let mut order: Vec<usize> = (0..slots.len()).collect();
        let mut idle_end = None;
        order.sort_by_key(|&i| match &slots[i] {
            Some(t) if t.elapsed_ms >= t.delay_ms => {
                // Pending idle work follows ordinary tasks. Once a timeout
                // expires, order it by how long that timeout is overdue.
                let due = match t.kind {
                    TimerKind::Idle(ms) if ms == 0 || t.elapsed_ms < ms as u64 => return i64::MAX - 1,
                    TimerKind::Idle(ms) => ms as u64,
                    _ => t.delay_ms,
                };
                -(t.elapsed_ms.saturating_sub(due).min(i64::MAX as u64) as i64)
            }
            _ => i64::MAX,
        });

        let mut catch_up_start = None;
        for idx in order {
            let Some(mut t) = slots[idx].take() else {
                continue;
            };
            if t.elapsed_ms >= t.delay_ms {
                let idle = t.kind.idle_timeout(t.elapsed_ms);
                // A video workload can consume most of a turn in HTTP and
                // media events. Use only remaining burst slots for overdue
                // ordinary tasks, preserving deadline order and snapshot
                // semantics. Don't chain expensive callbacks indefinitely.
                let catch_up = fired >= max_callbacks && fired < burst_limit
                    && t.kind == TimerKind::Ordinary
                    && t.elapsed_ms.saturating_sub(t.delay_ms) >= 100
                    && {
                        let now = anyos_std::sys::uptime_ms();
                        now.wrapping_sub(*catch_up_start.get_or_insert(now)) < 4
                    };
                if (fired >= max_callbacks && !catch_up) || (idle == Some(false)
                    && window::idle::exhausted(*idle_end.get_or_insert_with(window::idle::turn_end))) {
                    keep.push(t);
                    continue;
                }
                // Timer is due — execute callback.
                #[cfg(feature = "host")]
                if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
                    eprintln!(
                        "[js-dom-debug] fire timer id={} delay={} raf={} elapsed={}",
                        t.id, t.delay_ms, t.kind == TimerKind::AnimationFrame, t.elapsed_ms
                    );
                }
                let mut bridge = DomBridge {
                    dom: dom as *const Dom,
                    mutations: Vec::new(), pending: Default::default(), base: Default::default(),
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

                // Use the same browser-like default as scripts. Host tests may
                // still set LIBJS_TIMER_CALLBACK_STEP_LIMIT for diagnostics.
                self.engine
                    .set_step_limit(configured_timer_callback_step_limit());
                self.engine.vm().steps = 0;
                // Native rendering steps (e.g. Animation.finished) may have
                // settled promises between tasks. Run their reactions with a
                // live DOM bridge before the next task can dispatch events.
                self.engine.vm().drain_microtasks();
                // rAF callbacks receive a DOMHighResTimeStamp (W3C spec).
                let frame_time = [JsValue::Number(self.total_elapsed_ms as f64)];
                if option_env!("SURF_TRACE_FRAMES").is_some() && !bridge.live_frames.is_empty() {
                    anyos_std::println!("[js-timer] id={} raf={}",t.id,t.kind == TimerKind::AnimationFrame);
                }
                let deadline;
                let cb_args = if let Some(expired) = idle {
                    deadline = [window::idle::deadline(self.engine.vm(), idle_end.unwrap_or(0.), expired)];
                    &deadline[..]
                } else if t.kind == TimerKind::AnimationFrame {
                    &frame_time[..]
                } else {
                    t.args.as_slice()
                };
                self.engine
                    .vm()
                    .call_value(&t.callback, cb_args, t.this_arg.clone());

                // Drain microtask queue after each macrotask (ECMAScript spec:
                // all microtasks run to completion before the next macrotask).
                self.engine.vm().drain_microtasks();

                #[cfg(feature = "host")]
                if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
                    if let Some(ref exc) = self.engine.vm().last_exception {
                        eprintln!(
                            "[js-dom-debug] timer id={} exception: {}",
                            t.id,
                            js_exception_summary(exc)
                        );
                    }
                    if let Some(ref exc) = self.engine.vm().pending_exception {
                        eprintln!(
                            "[js-dom-debug] timer id={} pending exception: {}",
                            t.id,
                            js_exception_summary(exc)
                        );
                    }
                }

                // Report uncaught callback errors before the next timer resets
                // the execution stack. Do not lose errors on the guest worker.
                errors::settle(self.engine.vm(), &alloc::format!("timer {}", t.id));
                self.engine.vm().frames.clear();
                self.engine.vm().stack.clear();

                drop(hooks);
                self.collect_engine_console();
                // Print engine log from timer callback for diagnostics
                for log_msg in self.engine.vm().engine_log.iter() {
                    js_trace!("[js] timer: {}", log_msg);
                }
                self.engine.vm().engine_log.clear();
                // The embedding event loop knows whether this document is
                // visible. Keep callback deadlines intact here: the same
                // function may schedule successive chunks of foreground work.
                // New timers run in a later tick, never in the current snapshot.
                self.mutations.extend(bridge.mutations);
                self.virtual_nodes = bridge.virtual_nodes;
                self.next_virtual_id = bridge.next_virtual_id;
                self.real_node_ids = bridge.real_node_ids;
                self.element_wrappers = bridge.element_wrappers;
                self.live_frames = bridge.live_frames;
                self.has_documents = bridge.has_documents;
                self.event_listeners.extend(bridge.event_listeners);
                self.pending_http_requests
                    .extend(bridge.pending_http_requests);
                self.pending_navigation_requests
                    .extend(bridge.pending_navigation_requests);
                self.next_timer_id = bridge.next_timer_id;
                self.active_style_animations
                    .extend(bridge.pending_style_animations);
                self.apply_remove_listeners(&bridge.remove_listeners);
                // clearInterval may cancel the current callback or another
                // one already in this tick's snapshot.
                if !bridge.cancelled_timers.is_empty() {
                    let ids = &bridge.cancelled_timers;
                    t.repeat &= !ids.contains(&t.id);
                    keep.retain(|timer| !ids.contains(&timer.id));
                    for slot in &mut slots {
                        if slot.as_ref().is_some_and(|timer| ids.contains(&timer.id)) {
                            *slot = None;
                        }
                    }
                }
                // New timers created during callback.
                extend_pending_timers(&mut keep, bridge.timers);
                self.engine.vm().userdata = core::ptr::null_mut();

                fired += 1;

                if t.repeat {
                    t.elapsed_ms = 0;
                    keep.push(t);
                }
            } else {
                keep.push(t);
            }
        }
        // A navigation detaches the old contentDocument synchronously.
        // Destroy its JS heap on the worker before handing state to the UI.
        if self.live_frames.values().any(|frame|!frame.is_current()) {
            let start=anyos_std::sys::uptime_ms();
            if option_env!("SURF_TRACE_FRAMES").is_some() {
                anyos_std::println!("[js-frame] releasing detached frame");
            }
            self.live_frames.retain(|_,frame|frame.is_current());
            if option_env!("SURF_TRACE_FRAMES").is_some() {
                anyos_std::println!("[js-frame] release elapsed={}ms",anyos_std::sys::uptime_ms().wrapping_sub(start));
            }
        }
        self.timers = keep;
        self.run_microtask_checkpoint(dom);
        fired
    }

    /// Whether observers wait for the next layout.
    pub(crate) fn awaits_layout(&self) -> bool {
        self.intersections.borrow().dirty
    }

    /// Whether the next turn follows at once.
    pub(crate) fn has_due_task(&self) -> bool {
        self.has_pending_microtasks() || self.next_timer_delay_ms().is_some_and(|delay| delay <= 1)
    }

    pub fn next_timer_delay_ms(&self) -> Option<u64> {
        if self.intersections.borrow().dirty || self.late.pending() || self.window_load_pending || self.has_pending_media_events()
            || !self.image_events.is_empty() || !self.scroll_events.is_empty() || self.has_style_events() {
            return Some(0);
        }
        self.timers
            .iter()
            .map(|timer| timer.delay_ms.saturating_sub(timer.elapsed_ms))
            .chain(self.live_frames.values().filter_map(|frame| frame.next_timer_delay_ms()))
            .chain(self.workers_delay_ms())
            .chain(self.xhr_queue().filter(|queue| queue.pending()).map(|queue| if queue.ready() { 0 } else { 16 }))
            .min()
    }

    /// Apply pending removeEventListener requests collected during JS execution.
    fn apply_remove_listeners(&mut self, removals: &BTreeSet<u64>) {
        if !removals.is_empty() {
            self.event_listeners.retain(|l| !removals.contains(&l.registration));
        }
    }

    pub fn engine(&mut self) -> &mut JsEngine {
        &mut self.engine
    }

    /// Detect CSS property changes between old and new computed styles and
    /// start `ActiveTransition` entries for properties that have a
    /// `transition` definition and whose values changed.
    ///
    /// Call this after re-resolving styles. `nodes` are those that may differ.
    pub(crate) fn start_transitions(
        &mut self,
        dom: &Dom,
        nodes: impl Iterator<Item = usize>,
        before: crate::transitions::Look,
        after: crate::transitions::Look,
    ) {
        // Only elements that are shown before and after have transitions.
        let shown = |node: usize, both: bool| {
            core::iter::successors(Some(node), |&id| dom.nodes.get(id)?.parent)
                .all(|id| after.displays(id) && (!both || before.displays(id)))
        };
        for old in core::mem::take(&mut self.active_transitions) {
            if shown(old.node_id, false) {
                self.active_transitions.push(old);
            } else {
                let elapsed = old.elapsed_ms.saturating_sub(u64::from(old.delay_ms));
                self.note_style_event(old.node_id, "transitioncancel", || style_events::css_name(&old.to_decl.property), elapsed);
            }
        }
        for node_id in nodes {
            let Some(new_s) = after.style(node_id) else { continue };
            if new_s.effects.transitions.iter().all(|known| known.duration_ms == 0) || !shown(node_id, true) {
                continue;
            }
            let Some(old_s) = before.style(node_id) else { continue };

            // For each transition definition on this node, check if the
            // corresponding property changed between old and new styles.
            for tdef in &new_s.effects.transitions {
                if tdef.duration_ms == 0 {
                    continue;
                }

                // "all" means every animatable property.
                let props: Vec<Property> = if tdef.property == "all" {
                    ANIMATABLE_PROPERTIES.to_vec()
                } else if let Some(p) = crate::css::parse_property(&tdef.property) {
                    vec![p]
                } else {
                    continue;
                };

                for prop in &props {
                    // Both must exist and differ.
                    let (Some(from), Some(to)) = (computed_style_to_decl(old_s, prop), computed_style_to_decl(new_s, prop))
                        else { continue };
                    if from.value != to.value {
                        self.start_transition(ActiveTransition {
                            node_id,
                            property: tdef.property.clone(),
                            duration_ms: tdef.duration_ms,
                            timing: tdef.timing,
                            delay_ms: tdef.delay_ms,
                            elapsed_ms: 0,
                            started: false,
                            from_decl: Some(from),
                            to_decl: to,
                        });
                    }
                }
            }
        }
    }

    /// Interrupt an in-flight transition at its current value. Keeping the
    /// previous endpoint would let a rapid second state change finish on the
    /// wrong side of a fade.
    pub(crate) fn start_transition(&mut self, mut new: ActiveTransition) {
        let node = new.node_id;
        let property = new.to_decl.property.clone();
        let same = core::mem::discriminant(&property);
        let active = self.active_transitions.iter()
            .position(|tr| tr.node_id == node && core::mem::discriminant(&tr.to_decl.property) == same);
        if let Some(index) = active {
            if self.active_transitions[index].to_decl.value == new.to_decl.value {
                return;
            }
            let old = self.active_transitions.remove(index);
            let elapsed = old.elapsed_ms.saturating_sub(u64::from(old.delay_ms));
            self.note_style_event(node, "transitioncancel", || style_events::css_name(&property), elapsed);
            let duration = u64::from(old.duration_ms.max(1));
            let fraction = (elapsed.min(duration) * 1000 / duration) as i32;
            let t = apply_timing(old.timing, fraction).clamp(0, 1000);
            if let Some(current) = interpolate_decl(old.from_decl.as_ref(), &old.to_decl, t) {
                new.from_decl = Some(current);
            }
            if new.from_decl.as_ref().is_some_and(|from| from.value == new.to_decl.value) {
                return;
            }
        }
        self.note_style_event(node, "transitionrun", || style_events::css_name(&property), 0);
        self.active_transitions.push(new);
    }

    /// Register `@keyframes` animation starts for every node whose computed
    /// style requests an animation that is not already running.
    ///
    /// Call this after `execute_scripts()` / relayout when styles change.
    pub fn start_animations(&mut self, dom: &crate::dom::Dom, styles: &[crate::style::ComputedStyle]) {
        // Only rendered elements run animations: `display: none` on the
        // element or around it ends them, and so does removal.
        let rendered = |mut node: usize| loop {
            if styles.get(node).is_none_or(|s| s.display == crate::style::Display::None) {
                return false;
            }
            match dom.nodes[node].parent {
                Some(parent) => node = parent,
                None => return node == 0,
            }
        };
        let present = |node: usize, name: &str| styles.get(node).is_some_and(|s|
            s.effects.animations.iter().any(|a| a.name == name && a.duration_ms > 0)) && rendered(node);
        let mut cancelled = Vec::new();
        self.active_animations.retain(|a| {
            let stays = present(a.node_id, &a.keyframe_name);
            if !stays && a.started {
                cancelled.push((a.node_id, a.keyframe_name.clone(), a.elapsed_ms.saturating_sub(u64::from(a.delay_ms))));
            }
            stays
        });
        for (node, name, elapsed) in cancelled {
            self.note_style_event(node, "animationcancel", || name, elapsed);
        }
        self.completed_animations.retain(|(node, name, _)| present(*node, name));
        for (node_id, style) in styles.iter().enumerate() {
            if style.effects.animations.is_empty() || !rendered(node_id) {
                continue;
            }
            'anim: for adef in &style.effects.animations {
                if adef.name.is_empty() || adef.duration_ms == 0 {
                    continue;
                }
                if self.completed_animations.iter().any(|(node, name, _)|
                    *node == node_id && *name == adef.name)
                {
                    continue;
                }
                // Check if this animation is already running for this node.
                for active in &self.active_animations {
                    if active.node_id == node_id && active.keyframe_name == adef.name {
                        continue 'anim;
                    }
                }
                self.active_animations.push(ActiveAnimation {
                    node_id,
                    keyframe_name: adef.name.clone(),
                    duration_ms: adef.duration_ms,
                    timing: adef.timing,
                    delay_ms: adef.delay_ms,
                    iteration_count: adef.iteration_count,
                    alternate: adef.alternate,
                    reverse: adef.reverse,
                    fill_forwards: adef.fill_forwards,
                    fill_backwards: adef.fill_backwards,
                    elapsed_ms: 0,
                    current_iteration: 0,
                    started: false,
                });
            }
        }
    }

    /// Advance native Web Animations API animations created by Element.animate().
    ///
    /// These animations write only compositor-friendly inline style properties
    /// (`opacity`, `transform`) into the normal mutation path. That keeps the
    /// implementation cheap and lets the existing incremental relayout/paint
    /// path decide how much needs to be refreshed.
    pub fn advance_style_animations(&mut self, delta_ms: u64) -> usize {
        if self.active_style_animations.is_empty() {
            return 0;
        }

        let mut changed = 0usize;
        let mut keep = Vec::new();
        let animations = core::mem::take(&mut self.active_style_animations);
        for mut anim in animations {
            let state = anim.handle.get_property("playState").to_js_string();
            let cancelled = !anim.promise.strict_eq(&anim.handle.get_property("finished"));
            if !cancelled && state == "paused" {
                keep.push(anim);
                continue;
            }
            if anim.node_id < 0 {
                if let Some(real) = self.real_node_ids.get(anim.node_id) {
                    anim.node_id = real as i64;
                }
            }
            anim.elapsed_ms = anim.elapsed_ms.saturating_add(delta_ms);
            let active_elapsed = anim.elapsed_ms.saturating_sub(anim.delay_ms);
            let duration = anim.duration_ms.max(1);
            let iteration = active_elapsed / duration;
            let iteration_count = if anim.iterations == 0 {
                u64::MAX
            } else {
                anim.iterations as u64
            };
            let finished = cancelled || state == "finished" || iteration >= iteration_count;
            if !cancelled && state != "finished" {
                let elapsed = if finished {
                    anim.delay_ms.saturating_add(anim.duration_ms.saturating_mul(iteration_count))
                } else { anim.elapsed_ms };
                anim.handle.set_property("currentTime".into(), JsValue::Number(elapsed as f64));
                if finished {
                    anim.handle.set_property("playState".into(), JsValue::String("finished".into()));
                    libjs::vm::native_promise::settle_host_promise(
                        self.engine.vm(), &anim.promise, Ok(anim.handle.clone()),
                    );
                    let id = self.next_timer_id;
                    self.next_timer_id += 1;
                    push_pending_timer(&mut self.timers,
                        element::animation::event_task(id, anim.handle.clone(), "finish"));
                }
            }
            let local_elapsed = if finished {
                duration
            } else {
                active_elapsed % duration
            };
            let t = if !finished && anim.elapsed_ms < anim.delay_ms {
                0.0
            } else {
                (local_elapsed as f32 / duration as f32).clamp(0.0, 1.0)
            };

            if cancelled || (finished && !anim.fill_forwards) {
                for (property, enabled, value) in [
                    ("opacity", anim.from_opacity.is_some(), &anim.original_opacity),
                    ("transform", anim.from_transform.is_some(), &anim.original_transform),
                ] {
                    if enabled {
                        self.mutations.push(DomMutation::SetStyleProperty {
                            node_id: anim.node_id,
                            property: String::from(property),
                            value: value.clone(),
                        });
                        changed += 1;
                    }
                }
            } else {
                if let (Some(from), Some(to)) = (anim.from_opacity, anim.to_opacity) {
                    let value = from + (to - from) * t;
                    self.mutations.push(DomMutation::SetStyleProperty {
                        node_id: anim.node_id,
                        property: String::from("opacity"),
                        value: format!("{}", value.clamp(0.0, 1.0)),
                    });
                    changed += 1;
                }
                if let (Some(from), Some(to)) = (&anim.from_transform, &anim.to_transform) {
                    let value = interpolate_transform_value(from, to, (t * 1000.0) as i32)
                        .unwrap_or_else(|| if t >= 1.0 { to.clone() } else { from.clone() });
                    self.mutations.push(DomMutation::SetStyleProperty {
                        node_id: anim.node_id,
                        property: String::from("transform"),
                        value,
                    });
                    changed += 1;
                }
            }

            if !finished {
                keep.push(anim);
            }
        }
        self.active_style_animations = keep;
        changed
    }

    /// Advance all active animations and transitions by `delta_ms`.
    ///
    /// Returns a Vec of `(node_id, Vec<Declaration>)` — style overrides to
    /// apply on top of computed styles before the next relayout.
    /// Returns `true` if any animation is still running (relayout needed).
    pub fn advance_animations(
        &mut self,
        delta_ms: u64,
        keyframe_sets: &[KeyframeSet],
    ) -> (bool, Vec<(NodeId, Vec<Declaration>)>) {
        let mut overrides: Vec<(NodeId, Vec<Declaration>)> = Vec::new();
        let mut any_active = false;
        let mut ended = false;

        // ── Keyframe animations ──────────────────────────────────────────────
        let mut events = Vec::new();
        let completed = &mut self.completed_animations;
        self.active_animations.retain_mut(|anim| {
            let Some(kf) = keyframe_sets.iter().find(|k| k.name == anim.keyframe_name) else {
                // A missing @keyframes rule must not keep the browser awake.
                // A new stylesheet will re-register the animation on restyle.
                return false;
            };
            let duration = u64::from(anim.duration_ms);
            if duration == 0 {
                return false;
            }
            anim.elapsed_ms = anim.elapsed_ms.saturating_add(delta_ms);
            let delay = u64::from(anim.delay_ms);
            if anim.elapsed_ms < delay && !anim.fill_backwards {
                return true;
            }
            let elapsed = anim.elapsed_ms.saturating_sub(delay);
            let iterations = u64::from(anim.iteration_count);
            let finished = iterations > 0 && elapsed >= duration * iterations;
            // A tick can cross the delay and several iteration boundaries.
            // Sample the *end* of the last iteration at a finite endpoint.
            let (iteration, progress) = if finished {
                (iterations - 1, 1000)
            } else {
                (elapsed / duration, ((elapsed % duration) * 1000 / duration) as i32)
            };
            if anim.elapsed_ms >= delay {
                let name = &anim.keyframe_name;
                if !core::mem::replace(&mut anim.started, true) {
                    events.push((anim.node_id, "animationstart", name.clone(), 0));
                } else if iteration as u32 != anim.current_iteration {
                    events.push((anim.node_id, "animationiteration", name.clone(), duration * iteration));
                }
                if finished {
                    events.push((anim.node_id, "animationend", name.clone(), duration * iterations));
                }
            }
            anim.current_iteration = iteration as u32;
            let reverse = anim.reverse ^ (anim.alternate && iteration % 2 == 1);
            let t = if reverse { 1000 - progress } else { progress };
            let decls = if finished && !anim.fill_forwards {
                // An empty override asks the renderer to restore base style.
                Vec::new()
            } else {
                interpolate_keyframe(kf, apply_timing(anim.timing, t).clamp(0, 1000))
            };
            ended |= finished;
            if finished {
                completed.push((anim.node_id, anim.keyframe_name.clone(), decls.clone()));
            }
            if finished || !decls.is_empty() {
                overrides.push((anim.node_id, decls));
            }
            !finished
        });
        any_active |= !self.active_animations.is_empty();

        // ── CSS transitions ──────────────────────────────────────────────────
        let transitions = core::mem::take(&mut self.active_transitions);
        let mut keep_transitions = Vec::new();
        for mut tr in transitions {
            if tr.duration_ms == 0 {
                continue;
            }
            tr.elapsed_ms += delta_ms;
            let elapsed = tr.elapsed_ms.saturating_sub(tr.delay_ms as u64);
            let t_raw = ((elapsed * 1000) / tr.duration_ms as u64).min(1000) as i32;
            let t = apply_timing(tr.timing, t_raw).clamp(0, 1000);
            let mut report = |event, elapsed| events.push((tr.node_id, event, style_events::css_name(&tr.to_decl.property), elapsed));
            if tr.elapsed_ms >= u64::from(tr.delay_ms) && !core::mem::replace(&mut tr.started, true) {
                report("transitionstart", 0);
            }
            if t_raw >= 1000 {
                report("transitionend", u64::from(tr.duration_ms));
            }

            let decl = interpolate_decl(tr.from_decl.as_ref(), &tr.to_decl, t);
            if let Some(d) = decl {
                overrides.push((tr.node_id, vec![d]));
            }

            if t_raw < 1000 {
                any_active = true;
                keep_transitions.push(tr);
            } else {
                ended = true;
            }
        }
        self.active_transitions = keep_transitions;
        for (node, event, name, elapsed) in events {
            self.note_style_event(node, event, || name, elapsed);
        }
        self.animation_ended = ended;

        (any_active, overrides)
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

/// Live reads for content attribute accessors. Avoid scanning the mutation
/// list for every default property when constructing a new element wrapper.
fn live_attribute(vm: &mut Vm, node_id: i64, name: &str) -> JsValue {
    let value = written_attribute(vm, node_id, name);
    if name.eq_ignore_ascii_case("style") {
        if let Some(bridge) = get_bridge(vm) {
            let raw = if let JsValue::String(text) = &value { text.as_str() } else { "" };
            if let Some(css) = bridge.resolve_node_id(node_id).and_then(|id| element::inline_style::with_writes(bridge, id, raw)) {
                return JsValue::String(css.into());
            }
        }
    }
    value
}

/// Without the properties that scripts set in the style attribute.
fn written_attribute(vm: &mut Vm, node_id: i64, name: &str) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            // Parsed nodes and already committed wrappers read from a snapshot.
            // Consult pending writes newest-first, including a virtual alias
            // that may have been assigned an arena ID in an earlier batch.
            for change in bridge.mutations.iter().rev() {
                match change {
                    DomMutation::SetAttribute { node_id, name: key, value }
                        if key.eq_ignore_ascii_case(name)
                            && bridge.resolve_node_id(*node_id) == Some(nid) =>
                    {
                        return JsValue::String(value.clone().into());
                    }
                    DomMutation::RemoveAttribute { node_id, name: key }
                        if key.eq_ignore_ascii_case(name)
                            && bridge.resolve_node_id(*node_id) == Some(nid) =>
                    {
                        return JsValue::Null;
                    }
                    _ => {}
                }
            }
        }
    }
    read_attribute(vm, node_id, name)
}

/// Read an attribute from a real DOM node or virtual node.
fn read_attribute(vm: &mut Vm, node_id: i64, name: &str) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match dom.attr(nid, name) {
                    Some(val) => JsValue::String(String::from(val).into()),
                    None => JsValue::Null,
                };
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            for (k, v) in &vn.attrs {
                if k == name {
                    return JsValue::String(v.clone().into());
                }
            }
            return JsValue::Null;
        }
    }
    JsValue::Null
}

/// Read the text content of a real or virtual node.
fn read_text_content(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return dom.text_content(nid);
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.text_content.clone();
        }
    }
    String::new()
}

/// Read the tag name of a real or virtual node.
fn read_tag_name(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match dom.tag(nid) {
                    Some(tag) => dom.raw_tag_name(nid).unwrap_or(tag.tag_name()).to_ascii_uppercase(),
                    None if matches!(dom.nodes[nid].node_type, NodeType::Comment(_)) => String::from("#comment"),
                    None => String::from("#text"),
                };
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.tag.clone();
        }
    }
    String::from("UNKNOWN")
}

/// Read child node IDs.
fn read_child_ids(vm: &mut Vm, node_id: i64) -> Vec<i64> {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() && dom.tag(nid) == Some(crate::dom::Tag::Template) {
                return Vec::new();
            }
            if nid < dom.nodes.len() {
                return dom
                    .get(nid)
                    .children
                    .iter()
                    .filter(|&&cid| matches!(&dom.nodes[cid].node_type, NodeType::Element { .. })
                        && !dom.is_shadow_root(cid))
                    .map(|&cid| cid as i64)
                    .collect();
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.child_ids.clone();
        }
    }
    Vec::new()
}

/// Read all direct child node IDs, including text nodes.
fn read_all_child_node_ids(vm: &mut Vm, node_id: i64) -> Vec<i64> {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() && dom.tag(nid) == Some(crate::dom::Tag::Template) {
                return Vec::new();
            }
            if nid < dom.nodes.len() {
                return dom
                    .get(nid)
                    .children
                    .iter()
                    .filter(|&&cid| !dom.is_shadow_root(cid))
                    .map(|&cid| cid as i64)
                    .collect();
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.child_ids.clone();
        }
    }
    Vec::new()
}

#[allow(dead_code)]
/// Read the parent node ID.
fn read_parent_id(vm: &mut Vm, node_id: i64) -> i64 {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match dom.get(nid).parent {
                    Some(pid) => pid as i64,
                    None => -9999,
                };
            }
        } else if let Some(vn) = bridge.get_virtual(node_id) {
            return vn.parent_id.unwrap_or(-9999);
        }
    }
    -9999
}

/// Read the node type (1 = element, 3 = text).
fn read_node_type(vm: &mut Vm, node_id: i64) -> f64 {
    if let Some(bridge) = get_bridge(vm) {
        if let Some(nid) = bridge.resolve_node_id(node_id) {
            let dom = bridge.dom();
            if nid < dom.nodes.len() {
                return match &dom.nodes[nid].node_type {
                    NodeType::Element { .. } => 1.0,
                    NodeType::Comment(_) => 8.0,
                    NodeType::Text(_) => 3.0,
                };
            }
        }
        if let Some(node) = bridge.get_virtual(node_id) {
            return match node.tag.as_str() {
                "#text" => 3.0,
                "#comment" => 8.0,
                _ => 1.0,
            };
        }
    }
    1.0
}

/// Read innerHTML for a real node.
fn read_inner_html(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        let Some(nid) = bridge.resolve_node_id(node_id) else {
            return String::new();
        };
        let dom = bridge.dom();
        if nid < dom.nodes.len() {
            return element::markup::contents(dom, nid);
        }
    }
    String::new()
}

fn read_outer_html(vm: &mut Vm, node_id: i64) -> String {
    if let Some(bridge) = get_bridge(vm) {
        let Some(nid) = bridge.resolve_node_id(node_id) else {
            return String::new();
        };
        let dom = bridge.dom();
        if nid < dom.nodes.len() {
            let mut html = String::new();
            element::markup::serialize(dom, nid, &mut html);
            return html;
        }
    }
    String::new()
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

// ═══════════════════════════════════════════════════════════
// WebSocket CloseEvent factory
// ═══════════════════════════════════════════════════════════

/// Build a CloseEvent-like JS object for `onclose` callbacks.
// ═══════════════════════════════════════════════════════════
// Event object builder
// ═══════════════════════════════════════════════════════════

fn dispatch_resize(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let win = vm.get_global("window");
    let event = build_event_object(vm, "resize", &EventData::None, win.clone(), false, false);
    let callbacks = element::synthetic_event_callbacks(vm, usize::MAX, "resize", None);
    let handler = vm.get_property_invoking_getter(&win, "onresize");
    if !callbacks.iter().any(|cb| cb.callback.strict_eq(&handler)) {
        call_event_listener(vm, &handler, &event, &win);
    }
    for cb in callbacks {
        cb.invoke(vm, &event, &win);
    }
    JsValue::Undefined
}

fn set_related_target(vm: &mut Vm, event: &JsValue, related: Option<usize>) {
    let related = related.map_or(JsValue::Null, |id| element::make_element(vm, id as i64));
    event.set_property("relatedTarget".into(), related);
}

/// Build a fully-populated W3C event object for `dispatch_event`.
///
/// Sets the common `Event` interface properties and then overlays the
/// type-specific properties from `data` (MouseEvent, KeyboardEvent, …).
pub(super) fn build_event_object(
    vm: &mut Vm,
    event_name: &str,
    data: &EventData,
    target: JsValue,
    bubbles: bool,
    cancelable: bool,
) -> JsValue {
    let class = match data {
        EventData::Mouse { .. } => "MouseEvent",
        EventData::Keyboard { .. } => "KeyboardEvent",
        EventData::Input { .. } => "InputEvent",
        EventData::Focus { .. } => "FocusEvent",
        EventData::Wheel { .. } => "WheelEvent",
        EventData::Pointer { .. } => "PointerEvent",
        EventData::Style { transition, .. } => if *transition { "TransitionEvent" } else { "AnimationEvent" },
        EventData::DialogSubmit { .. } | EventData::Submit { .. } => "SubmitEvent",
        EventData::MoveFocus { .. } => "Event",
        EventData::None => match event_name {
            "click" => "MouseEvent",
            "message" => "MessageEvent",
            "popstate" => "PopStateEvent",
            "focus" | "blur" | "focusin" | "focusout" => "FocusEvent",
            _ => "Event",
        },
    };
    let evt = window::event_instance(vm, class);

    // ── W3C Event interface (common to all events) ───────────────────────
    evt.set_property(
        String::from("type"),
        JsValue::String(String::from(event_name).into()),
    );
    evt.set_property(String::from("target"), target.clone());
    evt.set_property(String::from("currentTarget"), target);
    evt.set_property(String::from("bubbles"), JsValue::Bool(bubbles));
    evt.set_property(String::from("cancelable"), JsValue::Bool(cancelable));
    evt.set_property(String::from("defaultPrevented"), JsValue::Bool(false));
    evt.set_property(String::from("composed"), JsValue::Bool(true));
    evt.set_property(String::from("isTrusted"), JsValue::Bool(true));
    evt.set_property(String::from("timeStamp"), JsValue::Number(0.0));
    // eventPhase: 0=NONE before dispatch; updated per phase inside dispatch_event.
    evt.set_property(String::from("eventPhase"), JsValue::Number(0.0));
    // ── Type-specific properties ─────────────────────────────────────────
    match data {
        EventData::None | EventData::MoveFocus { .. } => {}
        EventData::Style { transition, name, elapsed_ms } => {
            let key = if *transition { "propertyName" } else { "animationName" };
            evt.set_property(key.into(), JsValue::String(name.clone().into()));
            evt.set_property("elapsedTime".into(), JsValue::Number(*elapsed_ms as f64 / 1000.0));
            evt.set_property("pseudoElement".into(), JsValue::String("".into()));
        }
        EventData::DialogSubmit { submitter } | EventData::Submit { submitter } => {
            let button = submitter.map(|id| element::make_element(vm, id)).unwrap_or(JsValue::Null);
            evt.set_property("submitter".into(), button);
        }

        EventData::Mouse {
            client_x,
            client_y,
            page_x,
            page_y,
            screen_x,
            screen_y,
            offset_x,
            offset_y,
            related,
            button,
            buttons,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
        } => {
            evt.set_property(String::from("clientX"), JsValue::Number(*client_x));
            evt.set_property(String::from("clientY"), JsValue::Number(*client_y));
            evt.set_property(String::from("pageX"), JsValue::Number(*page_x));
            evt.set_property(String::from("pageY"), JsValue::Number(*page_y));
            evt.set_property(String::from("screenX"), JsValue::Number(*screen_x));
            evt.set_property(String::from("screenY"), JsValue::Number(*screen_y));
            evt.set_property(String::from("offsetX"), JsValue::Number(*offset_x));
            evt.set_property(String::from("offsetY"), JsValue::Number(*offset_y));
            evt.set_property(String::from("x"), JsValue::Number(*client_x));
            evt.set_property(String::from("y"), JsValue::Number(*client_y));
            evt.set_property(String::from("button"), JsValue::Number(*button as f64));
            evt.set_property(String::from("buttons"), JsValue::Number(*buttons as f64));
            evt.set_property(String::from("ctrlKey"), JsValue::Bool(*ctrl_key));
            evt.set_property(String::from("shiftKey"), JsValue::Bool(*shift_key));
            evt.set_property(String::from("altKey"), JsValue::Bool(*alt_key));
            evt.set_property(String::from("metaKey"), JsValue::Bool(*meta_key));
            evt.set_property(String::from("movementX"), JsValue::Number(0.0));
            evt.set_property(String::from("movementY"), JsValue::Number(0.0));
            set_related_target(vm, &evt, *related);
        }

        EventData::Keyboard {
            key,
            code,
            key_code,
            which,
            char_code,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
            repeat,
            is_composing,
        } => {
            evt.set_property(String::from("key"), JsValue::String(key.clone().into()));
            evt.set_property(String::from("code"), JsValue::String(code.clone().into()));
            evt.set_property(String::from("keyCode"), JsValue::Number(*key_code as f64));
            evt.set_property(String::from("which"), JsValue::Number(*which as f64));
            evt.set_property(String::from("charCode"), JsValue::Number(*char_code as f64));
            evt.set_property(String::from("ctrlKey"), JsValue::Bool(*ctrl_key));
            evt.set_property(String::from("shiftKey"), JsValue::Bool(*shift_key));
            evt.set_property(String::from("altKey"), JsValue::Bool(*alt_key));
            evt.set_property(String::from("metaKey"), JsValue::Bool(*meta_key));
            evt.set_property(String::from("repeat"), JsValue::Bool(*repeat));
            evt.set_property(String::from("isComposing"), JsValue::Bool(*is_composing));
            evt.set_property(String::from("location"), JsValue::Number(0.0));
            evt.set_property(
                String::from("DOM_KEY_LOCATION_STANDARD"),
                JsValue::Number(0.0),
            );
            evt.set_property(String::from("DOM_KEY_LOCATION_LEFT"), JsValue::Number(1.0));
            evt.set_property(String::from("DOM_KEY_LOCATION_RIGHT"), JsValue::Number(2.0));
            evt.set_property(
                String::from("DOM_KEY_LOCATION_NUMPAD"),
                JsValue::Number(3.0),
            );
            // getModifierState stub.
            evt.set_property(
                String::from("getModifierState"),
                native_fn("getModifierState", |_, _| JsValue::Bool(false)),
            );
        }

        EventData::Input {
            data: input_data,
            input_type,
            is_composing,
        } => {
            evt.set_property(
                String::from("data"),
                match input_data {
                    Some(s) => JsValue::String(s.clone().into()),
                    None => JsValue::Null,
                },
            );
            evt.set_property(
                String::from("inputType"),
                JsValue::String(input_type.clone().into()),
            );
            evt.set_property(String::from("isComposing"), JsValue::Bool(*is_composing));
            // dataTransfer is null for plain text input.
            evt.set_property(String::from("dataTransfer"), JsValue::Null);
        }

        EventData::Focus { related_target_id } => {
            // relatedTarget is the element losing focus (focusin) or gaining it (focusout).
            evt.set_property(String::from("relatedTarget"), JsValue::Null);
            let _ = related_target_id; // exposed as Null for now; caller may set via DOM
        }

        EventData::Wheel {
            delta_x,
            delta_y,
            delta_z,
            delta_mode,
            client_x,
            client_y,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
        } => {
            evt.set_property(String::from("deltaX"), JsValue::Number(*delta_x));
            evt.set_property(String::from("deltaY"), JsValue::Number(*delta_y));
            evt.set_property(String::from("deltaZ"), JsValue::Number(*delta_z));
            evt.set_property(
                String::from("deltaMode"),
                JsValue::Number(*delta_mode as f64),
            );
            evt.set_property(String::from("DOM_DELTA_PIXEL"), JsValue::Number(0.0));
            evt.set_property(String::from("DOM_DELTA_LINE"), JsValue::Number(1.0));
            evt.set_property(String::from("DOM_DELTA_PAGE"), JsValue::Number(2.0));
            // WheelEvent extends MouseEvent.
            evt.set_property(String::from("clientX"), JsValue::Number(*client_x));
            evt.set_property(String::from("clientY"), JsValue::Number(*client_y));
            evt.set_property(String::from("ctrlKey"), JsValue::Bool(*ctrl_key));
            evt.set_property(String::from("shiftKey"), JsValue::Bool(*shift_key));
            evt.set_property(String::from("altKey"), JsValue::Bool(*alt_key));
            evt.set_property(String::from("metaKey"), JsValue::Bool(*meta_key));
            evt.set_property(String::from("button"), JsValue::Number(0.0));
            evt.set_property(String::from("buttons"), JsValue::Number(0.0));
        }

        EventData::Pointer {
            client_x,
            client_y,
            page_x,
            page_y,
            screen_x,
            screen_y,
            pointer_id,
            pointer_type,
            pressure,
            tilt_x,
            tilt_y,
            is_primary,
            related,
            button,
            buttons,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
        } => {
            // PointerEvent extends MouseEvent.
            evt.set_property(String::from("clientX"), JsValue::Number(*client_x));
            evt.set_property(String::from("clientY"), JsValue::Number(*client_y));
            evt.set_property(String::from("pageX"), JsValue::Number(*page_x));
            evt.set_property(String::from("pageY"), JsValue::Number(*page_y));
            evt.set_property(String::from("screenX"), JsValue::Number(*screen_x));
            evt.set_property(String::from("screenY"), JsValue::Number(*screen_y));
            evt.set_property(String::from("button"), JsValue::Number(*button as f64));
            evt.set_property(String::from("buttons"), JsValue::Number(*buttons as f64));
            evt.set_property(String::from("ctrlKey"), JsValue::Bool(*ctrl_key));
            evt.set_property(String::from("shiftKey"), JsValue::Bool(*shift_key));
            evt.set_property(String::from("altKey"), JsValue::Bool(*alt_key));
            evt.set_property(String::from("metaKey"), JsValue::Bool(*meta_key));
            // PointerEvent-specific.
            evt.set_property(
                String::from("pointerId"),
                JsValue::Number(*pointer_id as f64),
            );
            evt.set_property(
                String::from("pointerType"),
                JsValue::String(pointer_type.clone().into()),
            );
            evt.set_property(String::from("pressure"), JsValue::Number(*pressure));
            evt.set_property(String::from("tangentialPressure"), JsValue::Number(0.0));
            evt.set_property(String::from("tiltX"), JsValue::Number(*tilt_x));
            evt.set_property(String::from("tiltY"), JsValue::Number(*tilt_y));
            evt.set_property(String::from("twist"), JsValue::Number(0.0));
            evt.set_property(String::from("isPrimary"), JsValue::Bool(*is_primary));
            evt.set_property(String::from("width"), JsValue::Number(1.0));
            evt.set_property(String::from("height"), JsValue::Number(1.0));
            set_related_target(vm, &evt, *related);
            evt.set_property(
                String::from("getCoalescedEvents"),
                native_fn("getCoalescedEvents", |_, _| make_array(Vec::new())),
            );
            evt.set_property(
                String::from("getPredictedEvents"),
                native_fn("getPredictedEvents", |_, _| make_array(Vec::new())),
            );
        }
    }

    evt
}

// ═══════════════════════════════════════════════════════════
// Native event control functions
// ═══════════════════════════════════════════════════════════

/// Cancellation belongs to the event, even before dispatch. A listener can
/// cancel another event without changing the enclosing click's default action.
fn native_prevent_default(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if vm.current_this.get_property("cancelable").to_boolean() {
        vm.current_this.set_property("defaultPrevented".into(), JsValue::Bool(true));
    }
    JsValue::Undefined
}

/// `event.stopPropagation()` — stops the event from moving to the next node.
///
/// Remaining listeners on the *current* node still fire.
/// Per W3C DOM Events §10.3 step 6.3.
fn native_stop_propagation(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        bridge.propagation_stopped = true;
    }
    JsValue::Undefined
}

fn listener_capture(vm: &mut Vm, args: &[JsValue]) -> bool {
    match args.get(2) {
        Some(JsValue::Bool(b)) => *b,
        Some(o) if o.is_object() => vm.get_property_invoking_getter(o, "capture").to_boolean(),
        _ => false,
    }
}

fn listener_options(vm: &mut Vm, args: &[JsValue]) -> (bool, bool) {
    let capture = listener_capture(vm, args);
    let once = args.get(2).is_some_and(|o| {
        o.is_object() && vm.get_property_invoking_getter(o, "once").to_boolean()
    });
    (capture, once)
}

/// Generic `removeEventListener(event, callback [, capture])` native function.
///
/// Schedules removal via `DomBridge.remove_listeners`.  The actual removal
/// from `JsRuntime.event_listeners` happens after execution completes.
fn native_remove_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = arg_string(vm, args, 0);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let capture = listener_capture(vm, args);
    let node_id = if window_event_receiver(vm) {
        usize::MAX
    } else {
        event_listener_node_key(event_target_node_id(vm))
    };
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.listeners_of(node_id).find(|l| {
            !l.inline && l.event == event
                && l.capture == capture && l.callback.strict_eq(&callback)
        }).map(|l| l.registration);
        if let Some(id) = id {
            bridge.remove_listener(id);
        }
    }
    JsValue::Undefined
}

/// `event.stopImmediatePropagation()` — stops all further listeners immediately.
///
/// Unlike `stopPropagation`, this also prevents remaining listeners on the
/// *current* node from being called.  Per W3C DOM Events §10.3 step 6.4.
fn native_stop_immediate_propagation(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        bridge.propagation_stopped = true;
        bridge.immediate_stopped = true;
    }
    JsValue::Undefined
}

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

// ═══════════════════════════════════════════════════════════
// ═══════════════════════════════════════════════════════════
// FormData API (W3C XMLHttpRequest §5)
// ═══════════════════════════════════════════════════════════

/// The entry list of a form (HTML, 4.10.22.4).
fn form_entries(vm: &mut Vm, form: Option<&JsValue>, submitter: Option<&JsValue>) -> Vec<JsValue> {
    let mut out = Vec::new();
    let Some(form) = form.filter(|form| form.is_object()) else { return out };
    let JsValue::Array(controls) = vm.get_property_invoking_getter(form, "elements") else { return out };
    let controls = controls.borrow().to_dense_vec();
    for control in controls {
        let text = |vm: &mut Vm, name: &str| match vm.get_property_invoking_getter(&control, name) {
            JsValue::Undefined | JsValue::Null => String::new(),
            value => value.to_js_string(),
        };
        let name = text(vm, "name");
        if name.is_empty() || vm.get_property_invoking_getter(&control, "disabled").to_boolean() {
            continue;
        }
        let kind = text(vm, "type").to_ascii_lowercase();
        let tag = text(vm, "tagName");
        let pushed = match kind.as_str() {
            "checkbox" | "radio" => vm.get_property_invoking_getter(&control, "checked").to_boolean(),
            "submit" | "image" | "button" | "reset" => submitter.is_some_and(|s| s.strict_eq(&control)),
            _ => matches!(tag.as_str(), "INPUT" | "TEXTAREA"),
        };
        let mut push = |value: JsValue| out.push(JsValue::new_array(vec![JsValue::String(name.clone().into()), value]));
        if tag == "SELECT" {
            if let JsValue::Array(options) = vm.get_property_invoking_getter(&control, "selectedOptions") {
                for option in options.borrow().to_dense_vec() {
                    push(vm.get_property_invoking_getter(&option, "value"));
                }
            }
        } else if pushed {
            let mut value = text(vm, "value");
            if value.is_empty() && matches!(kind.as_str(), "checkbox" | "radio") {
                value = "on".into();
            }
            push(JsValue::String(value.into()));
        }
    }
    out
}

/// `new FormData()` or `new FormData(formElement)`.
/// Stores entries as an internal `__entries` array of [name, value] pairs on the object.
fn native_formdata_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let form = JsValue::new_object();
    // Store entries as __entries: [[name, value], ...]
    let entries = form_entries(vm, args.first(), args.get(1));
    form.set_hidden_property(String::from("__entries"), JsValue::new_array(entries));
    let Some(methods) = shared_methods(vm, &form, "FormData", "append") else { return form };
    methods.set_hidden_property(String::from("append"), native_fn("append", formdata_append));
    methods.set_hidden_property(String::from("set"), native_fn("set", formdata_set));
    methods.set_hidden_property(String::from("get"), native_fn("get", formdata_get));
    methods.set_hidden_property(
        String::from("getAll"),
        native_fn("getAll", formdata_get_all),
    );
    methods.set_hidden_property(String::from("has"), native_fn("has", formdata_has));
    methods.set_hidden_property(String::from("delete"), native_fn("delete", formdata_delete));
    let entries = native_fn("entries", formdata_entries);
    methods.set_hidden_property(libjs::vm::native_symbol::WELL_KNOWN_ITERATOR.into(), entries.clone());
    methods.set_hidden_property(String::from("entries"), entries);
    methods.set_hidden_property(String::from("keys"), native_fn("keys", formdata_keys));
    methods.set_hidden_property(String::from("values"), native_fn("values", formdata_values));
    methods.set_hidden_property(
        String::from("forEach"),
        native_fn("forEach", formdata_foreach),
    );
    form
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
    let proto = JsValue::Object(proto);
    proto.set_hidden_property(libjs::vm::native_symbol::WELL_KNOWN_TO_STRING_TAG.into(), JsValue::String(class.into()));
    proto.set_hidden_property("constructor".into(), JsValue::Function(constructor));
    Some(proto)
}

type NativeMethod = fn(&mut Vm, &[JsValue]) -> JsValue;

fn install_pair_iterators(methods: &JsValue, entries: NativeMethod, keys: NativeMethod, values: NativeMethod) {
    let entries = native_fn("entries", entries);
    methods.set_hidden_property(libjs::vm::native_symbol::WELL_KNOWN_ITERATOR.into(), entries.clone());
    methods.set_hidden_property("entries".into(), entries);
    methods.set_hidden_property("keys".into(), native_fn("keys", keys));
    methods.set_hidden_property("values".into(), native_fn("values", values));
}

fn pair_iterator(vm: &mut Vm, pairs: fn(&JsValue) -> Vec<(String, String)>, key: bool, value: bool) -> JsValue {
    let items = pairs(&vm.current_this).into_iter().map(|(k, v)| {
        let (k, v) = (JsValue::String(k.into()), JsValue::String(v.into()));
        match (key, value) {
            (true, true) => JsValue::new_array(vec![k, v]),
            (true, false) => k,
            _ => v,
        }
    }).collect();
    vm.make_internal_iterator(items)
}

fn each_pair(vm: &mut Vm, pairs: Vec<(String, String)>, callback: &JsValue, this: Option<&JsValue>, list: &JsValue) -> JsValue {
    if !callback.is_function() {
        vm.throw_native(vm.make_type_error("forEach needs a function"));
        return JsValue::Undefined;
    }
    let this = this.cloned().unwrap_or(JsValue::Undefined);
    for (name, value) in pairs {
        vm.call_value(callback, &[JsValue::String(value.into()), JsValue::String(name.into()), list.clone()], this.clone());
        if vm.last_exception.is_some() {
            break;
        }
    }
    JsValue::Undefined
}

#[cfg(test)]
mod tests {
    use super::{
        extract_module_specifiers_for_page_with_page_id, extract_vike_page_id_from_dom, JsRuntime,
    };
    use crate::html;
    use alloc::string::String;
    use libjs::JsValue;

    #[test]
    fn web_animation_handles_drive_frames_and_signal_completion() {
        let dom = html::parse("<main id='box'></main>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            var box = document.getElementById('box'), trace = '';
            var effect = new KeyframeEffect(box, [{opacity:0}, {opacity:1}], {duration:100,fill:'forwards'});
            var a = new Animation(effect, document.timeline);
            a.finished.then(v => { if (v === a) trace += 'p'; });
            a.onfinish = e => { if (e.target === a) trace += 'f'; };
            a.play();
        "#)]);
        assert_eq!(runtime.eval_with_dom(
            "a instanceof Animation && a.effect instanceof KeyframeEffect && a.effect.target === box && a.timeline === document.timeline && a.playState",
            &dom).to_js_string(), "running");
        assert_eq!(runtime.advance_style_animations(25), 1);
        assert!(matches!(runtime.mutations.last(), Some(super::DomMutation::SetStyleProperty { property, value, .. })
            if property == "opacity" && value == "0.25"));
        runtime.eval_with_dom("a.pause()", &dom);
        assert_eq!(runtime.advance_style_animations(50), 0);
        assert_eq!(runtime.eval_with_dom("a.currentTime", &dom).to_js_string(), "25");
        runtime.eval_with_dom("a.play()", &dom);
        assert_eq!(runtime.advance_style_animations(75), 1);
        runtime.tick(&dom, 16);
        assert_eq!(runtime.eval_with_dom("a.playState + ':' + trace", &dom).to_js_string(), "finished:pf");
        runtime.eval_with_dom(r#"
            var b = box.animate([{opacity:0}, {opacity:1}], 200);
            b.finished.catch(e => trace += e.name);
            b.addEventListener('cancel', () => trace += 'c');
            b.cancel();
        "#, &dom);
        runtime.advance_style_animations(16);
        runtime.tick(&dom, 16);
        assert_eq!(runtime.eval_with_dom(
            "(b instanceof Animation) + ':' + b.playState + ':' + trace", &dom
        ).to_js_string(), "true:idle:pfAbortErrorc");
    }

    #[test]
    fn elements_of_one_kind_start_with_their_own_attributes() {
        let dom = html::parse(
            "<form id='one'><input required min='3' maxlength='9' checked><button disabled>a</button></form>\
             <form id='two'><input pattern='x' multiple><button>b</button></form><p>c</p><p>d</p>",
        );
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from("0")]);
        let state = runtime.eval_with_dom(
            r#"(function() { try {
            var inputs = document.getElementsByTagName('input');
            inputs[0].extra = 1;
            inputs[0].checked = false;
            var fields = ['required', 'min', 'maxLength', 'checked', 'pattern', 'multiple', 'extra'];
            var out = [];
            for (var i = 0; i < 2; i++) {
                out.push(fields.map(name => String(inputs[i][name])).join() + ':' + inputs[i].form.id);
            }
            var buttons = document.getElementsByTagName('button');
            out.push(String(buttons[0].disabled) + buttons[1].disabled + (buttons[0] !== buttons[1]));
            var p = document.getElementsByTagName('p');
            p[1].id = 'last';
            out.push(p[0].id + p[1].id + p[0].textContent + p[1].textContent + Object.keys(p[1]).length);
            out.push(String(p[1] instanceof HTMLParagraphElement) + (document.getElementById('last') === p[1]));
            return out.join('|');
            } catch (e) { return String(e); } })()"#,
            &dom,
        );
        assert_eq!(
            state.to_js_string(),
            "true,3,9,false,,false,1:one|false,,-1,false,x,true,undefined:two|truefalsetrue|lastcd0|truetrue",
        );
    }

    #[test]
    fn strict_assignment_can_replace_a_callback_created_through_a_window_alias() {
        let dom = html::parse("<body><script></script><script></script><script></script>");
        let mut runtime = JsRuntime::new();
        for (slot, source) in [
            r#""use strict";var hostWindow=window;"#,
            r#""use strict";hostWindow.sampleHandler=function(){return 42;};"#,
            r#""use strict";(function(){
                let saved=sampleHandler;
                sampleHandler=function(){return saved()+1;};
                window.sample=sampleHandler()===43 && window.sampleHandler===sampleHandler;
                try{unknownName=1;}catch(e){window.rejected=e.name==='ReferenceError';}
            })();"#,
        ].iter().enumerate() {
            runtime.execute_indexed_sources(
                &dom, "https://example.test/", &[String::from(*source)],
                super::ScriptExecutionLimits::default(), &[Some(slot)],
            );
        }
        let window = runtime.engine.vm().get_global("window");
        assert!(window.get_property("sample").to_boolean());
        assert!(window.get_property("rejected").to_boolean());
    }

    #[test]
    fn script_bootstrap_can_locate_its_configuration_by_partial_url() {
        let dom = html::parse(
            r#"<html lang="de_CH"><head><script src="/other.js"></script>
            <script src="https://cdn.example/notice.js?v=2" data-config="de-CH" class="one two"></script>
            </head><body></body></html>"#,
        );
        let mut runtime = JsRuntime::new();
        let script = r#"
            const node = document.querySelector("script[src*='notice.js']");
            var found = document.documentElement.lang.replace("_", "-") === "de-CH"
                && node && node.hasAttribute('data-config')
                && node.matches("script[SRC^='HTTPS' i][src$='?v=2'][class~='two'][data-config|=de]")
                && !node.matches("[src^='HTTPS']") && !node.matches("[src*='']")
                && !node.matches("[src$='']") && !node.matches("[src^='']")
                && document.querySelectorAll("head > script[src*='.js']").length === 2;
            const tmp = document.createElement('span');
            tmp.setAttribute('data-label', 'Süden, Westen');
            var pending = tmp.matches("[data-label*='üden, W']") && !tmp.matches("[data-label$='en,']");
        "#;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        assert!(runtime.engine.vm().get_global("found").to_boolean());
        assert!(runtime.engine.vm().get_global("pending").to_boolean());
    }

    #[test]
    fn component_selectors_match_compound_ids_classes_and_attributes_before_commit() {
        let dom = html::parse("<main></main>");
        let mut runtime = JsRuntime::new();
        let script = r##"
            const t = document.createElement('template');
            t.innerHTML = '<section><button id="button" class="style-scope test-control" title="open"></button></section>';
            const d = t.content.cloneNode(true);
            const b = d.querySelector("#button");
            const q = "button#button.style-scope.test-control[title=open]";
            var outcome = b.matches(q) && d.querySelector(q) === b
                && d.firstChild.querySelectorAll(".other," + q).length === 1
                && !b.matches("#button.missing") && !b.matches("a#button")
                && !b.matches(".test-control[title=close]") && b.matches(".test-control:not([hidden])");
        "##;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        assert!(runtime.engine.vm().get_global("outcome").to_boolean());
    }

    #[test]
    fn detached_inner_html_is_traversable_and_commits_the_same_children() {
        let mut dom = html::parse("<!doctype html><body><main></main></body>");
        let mut runtime = JsRuntime::new();
        let script = r##"
            const container = document.createElement("section");
            container.innerHTML = "<div id='old'></div>";
            const old = container.firstChild;
            container.innerHTML = "<div><button id='guide'>Guide</button></div>";
            const button = container.querySelector("#guide");
            var outcome = old !== null && old.parentNode === null
                && container.childNodes.length === 1 && !container.querySelector("#old")
                && container.firstElementChild.firstChild === button && button !== null;
            document.querySelector("main").appendChild(container);
        "##;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        assert!(runtime.engine.vm().get_global("outcome").to_boolean());
        runtime.apply_mutations(&mut dom);
        assert_eq!(super::selector::find_all(&dom, "main > section > div > #guide").len(), 1);
        assert!(super::selector::find_all(&dom, "main #old").is_empty());
    }

    #[test]
    fn matches_and_closest_work_before_committing_detached_nodes() {
        let dom = html::parse("<!doctype html><body><main><span></span></main></body>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            const main = document.querySelector("main");
            const span = main.querySelector("span");
            const parent = document.createElement("section");
            const card = document.createElement("test-card");
            card.setAttribute("class", "tile selected");
            parent.appendChild(card);
            const detached = card.matches("test-card") && card.matches("*")
                && card.matches(".selected") && !card.matches(".other")
                && card.closest("section") === parent && card.closest("main") === null;
            main.appendChild(parent);
            var outcome = detached && card.closest("main") === main
                && span.matches("main > span") && span.closest("main") === main;
        "#;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        assert!(runtime.engine.vm().get_global("outcome").to_boolean());
    }

    #[test]
    fn node_contains_tracks_virtual_children_and_fragments() {
        let dom = html::parse("<!doctype html><body><main><span></span></main></body>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            const main = document.querySelector("main");
            const span = document.querySelector("span");
            const frag = document.createDocumentFragment();
            const check = Node.prototype.contains;
            const btn = document.createElement("button");
            const parsed = check.call(main, span) && !check.call(span, main)
                && check.call(document, span) && !check.call(main, null);
            frag.appendChild(btn);
            const detached = check.call(frag, btn) && check.call(btn, btn)
                && !check.call(document, btn) && btn.getRootNode() === frag;
            main.appendChild(btn);
            var outcome = parsed && detached && !frag.contains(btn)
                && main.contains(btn) && btn.getRootNode() === document;
        "#;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        assert!(runtime.engine.vm().get_global("outcome").to_boolean());
    }

    #[test]
    fn fragment_insert_before_refreshes_siblings_after_mutation() {
        let dom = html::parse("<!doctype html><body></body>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            const frag = document.createDocumentFragment();
            const one = document.createElement('span');
            const two = document.createElement('button');
            frag.appendChild(two);
            frag.insertBefore(one, two);
            var linked = frag.firstChild === one && frag.lastChild === two
                && one.nextSibling === two && two.previousSibling === one
                && one.parentNode === frag && one.parentElement === null
                && frag.childElementCount === 2;
            frag.insertBefore(one, null);
            var moved = frag.firstChild === two && frag.lastChild === one
                && frag.childElementCount === 2;
        "#;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        let vm = runtime.engine.vm();
        assert!(vm.get_global("linked").to_boolean());
        assert!(vm.get_global("moved").to_boolean());
    }

    #[test]
    fn readiness_callbacks_receive_event_target_and_phase() {
        let dom = html::parse("<!doctype html><body></body>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            const seen = [];
            function record(e) {
                seen.push([e.type, e instanceof Event, e.target===document,
                    e.currentTarget===this, e.eventPhase, e.bubbles].join("/"));
            }
            document.addEventListener("DOMContentLoaded", record);
            document.addEventListener("readystatechange", {
                handleEvent(e) { record.call(document, e); }
            });
            window.addEventListener("load", record);
            window.addEventListener("DOMContentLoaded", record, true);
            var results = seen.join("|");
        "#;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        let vm = runtime.engine.vm();
        assert_eq!(
            vm.get_global("results").to_js_string(),
            concat!(
                "DOMContentLoaded/true/true/true/2/true|",
                "readystatechange/true/true/true/2/false|",
                "load/true/true/true/2/false|",
                "DOMContentLoaded/true/true/true/1/true"
            )
        );
    }

    #[test]
    fn hydration_comments_preserve_sibling_order_without_rendering_as_text() {
        let dom = html::parse("<!doctype html><body><div id='root'><!--$--><b>A</b><!--/$-->B</div></body>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            var parent = document.getElementById('root');
            var start = parent.firstChild, end = start.nextSibling.nextSibling;
            var markers = [
                parent.textContent, parent.children.length, parent.childNodes.length,
                start.nodeType, start.nodeName, start.data, start.nodeValue,
                end.data, end.nextSibling.nodeValue, start.nextElementSibling.tagName
            ].join('|');
        "#;
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
        let vm = runtime.engine.vm();
        assert!(vm.last_exception.is_none(), "JS failure: {:?}", vm.last_exception);
        assert_eq!(
            vm.get_global("markers").to_js_string(),
            "AB|1|4|8|#comment|$|$|/$|B|B"
        );
    }

    #[test]
    fn vike_page_id_is_extracted_from_json_script() {
        let dom = html::parse(
            r#"<script id="vike_pageContext" type="application/json">{"pageId":"\/src\/frontend\/pages\/generated-module-pages\/channel-1\/focus"}</script>"#,
        );

        assert_eq!(
            extract_vike_page_id_from_dom(&dom).as_deref(),
            Some("/src/frontend/pages/generated-module-pages/channel-1/focus")
        );
    }

    #[test]
    fn imports_are_found_behind_regular_expressions_and_templates() {
        let source = "a=b/2;c=/['\"`]/g.test(x);d=`q${e(`r${{f:1}.f}`)}import\"./no.js\"`;return/[/']/;import*as g from\"/yes.js\";h=`import'./never.js'`;import'./last.js'";
        assert_eq!(super::extract_module_specifiers(source), ["/yes.js", "./last.js"]);
    }

    #[test]
    fn page_aware_module_scan_prefetches_only_current_vike_route() {
        let source = r#"
            const pageFilesLazy = {
                "/src/frontend/pages/generated-module-pages/channel-0/focus": () => import("./src_frontend_pages_generated-module-pages_channel-0_focus.A.js"),
                "/src/frontend/pages/generated-module-pages/channel-1/focus": () => import("./src_frontend_pages_generated-module-pages_channel-1_focus.B.js"),
                "/src/frontend/pages/generated-module-pages_news-article-0/focus": () => import("./src_frontend_pages_generated-module-pages_news-article-0_focus.C.js")
            };
            import "./chunk-static.js";
        "#;

        let specs = extract_module_specifiers_for_page_with_page_id(
            source,
            "https://www.focus.de/",
            Some("/src/frontend/pages/generated-module-pages/channel-1/focus"),
        );

        assert!(specs.iter().any(|s| s == "./chunk-static.js"));
        assert!(specs
            .iter()
            .any(|s| s == "./src_frontend_pages_generated-module-pages_channel-1_focus.B.js"));
        assert!(!specs
            .iter()
            .any(|s| s.contains("channel-0_focus") || s.contains("news-article-0_focus")));
    }

    #[test]
    fn browser_native_constructors_are_constructable() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            var smokeOk = true;
            var smokeCount = 0;
            var smokeFailures = '';
            function checkSmoke(name, fn) {
              smokeCount++;
              var ok = false;
              try {
                ok = !!fn();
              } catch (e) {
                ok = false;
              }
              if (!ok) {
                smokeOk = false;
                if (smokeFailures.length) smokeFailures += ',';
                smokeFailures += name;
              }
            }
            checkSmoke('event', function(){ return new Event('x').type === 'x'; });
            checkSmoke('customEvent', function(){ return new CustomEvent('y', { detail: 7 }).detail === 7; });
            checkSmoke('mouseEvent', function(){ return new MouseEvent('click').type === 'click'; });
            checkSmoke('keyboardEvent', function(){ return new KeyboardEvent('keydown').type === 'keydown'; });
            checkSmoke('inputEvent', function(){ return new InputEvent('input').type === 'input'; });
            checkSmoke('focusEvent', function(){ return new FocusEvent('focus').type === 'focus'; });
            checkSmoke('wheelEvent', function(){ return new WheelEvent('wheel').type === 'wheel'; });
            checkSmoke('pointerEvent', function(){ return new PointerEvent('pointerdown').type === 'pointerdown'; });
            checkSmoke('mutationObserver', function(){ return typeof new MutationObserver(function(){}).observe === 'function'; });
            checkSmoke('resizeObserver', function(){ return typeof new ResizeObserver(function(){}).observe === 'function'; });
            checkSmoke('intersectionObserver', function(){ return typeof new IntersectionObserver(function(){}).observe === 'function'; });
            checkSmoke('messageChannel', function(){ return !!new MessageChannel().port1; });
            checkSmoke('url', function(){ return new URL('https://example.com/path').href === 'https://example.com/path'; });
            checkSmoke('urlSearchParams', function(){ return new URL('https://example.com/path?q=test#x').searchParams.get('q') === 'test'; });
            checkSmoke('searchParams', function(){ return new URLSearchParams('a=1').get('a') === '1'; });
            checkSmoke('searchParamsIterator', function(){ return Array.from(new URLSearchParams('a=1&b=2'))[1][0] === 'b'; });
            var smokeBlob = new Blob(['ab', 'c'], { type: 'TEXT/PLAIN' });
            checkSmoke('blobSize', function(){ return smokeBlob.size === 3; });
            checkSmoke('blobType', function(){ return smokeBlob.type === 'text/plain'; });
            checkSmoke('blobArrayBuffer', function(){ return typeof smokeBlob.arrayBuffer === 'function'; });
            checkSmoke('blobObjectUrl', function(){
              var url = URL.createObjectURL(smokeBlob);
              return typeof url === 'string' && url.indexOf('blob:anyos/') === 0;
            });
            checkSmoke('blobRevokeObjectUrl', function(){ return URL.revokeObjectURL(URL.createObjectURL(smokeBlob)) === undefined; });
            smokeBlob.text().then(function(text){ globalThis.__blob_text = text; });
            checkSmoke('textEncoder', function(){ return typeof new TextEncoder().encode === 'function'; });
            checkSmoke('textDecoder', function(){ return typeof new TextDecoder().decode === 'function'; });
            checkSmoke('abortController', function(){ return !!new AbortController().signal; });
            checkSmoke('abortSignal', function(){ return typeof AbortSignal.abort === 'function' && AbortSignal.abort().aborted === true; });
            checkSmoke('domParser', function(){ return typeof new DOMParser().parseFromString === 'function'; });
            checkSmoke('xhr', function(){ return typeof new XMLHttpRequest().open === 'function'; });
            checkSmoke('headers', function(){ return new Headers({ Foo: 'Bar' }).get('foo') === 'Bar'; });
            checkSmoke('image', function(){ return typeof new Image().addEventListener === 'function'; });
            checkSmoke('formData', function(){ return typeof new FormData().append === 'function'; });
            checkSmoke('nodeList', function(){ return typeof NodeList === 'function' && !!NodeList.prototype; });
            checkSmoke('htmlCollection', function(){ return typeof HTMLCollection === 'function' && !!HTMLCollection.prototype; });
            globalThis.__ctor_smoke_ok = smokeOk;
            globalThis.__ctor_smoke_count = smokeCount;
            globalThis.__ctor_smoke_failures = smokeFailures;
            globalThis.__ws_ctor_ok = new WebSocket('wss://example.com/socket').url === 'wss://example.com/socket';
        "#;

        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__ctor_smoke_ok"),
                JsValue::Bool(true)
            ),
            "constructor smoke test failed: {}",
            runtime
                .engine
                .vm()
                .get_global("__ctor_smoke_failures")
                .to_js_string()
        );
        runtime.run_microtask_checkpoint(&dom);
        assert_eq!(
            runtime.engine.vm().get_global("__blob_text").to_js_string(),
            "abc"
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__ws_ctor_ok"),
                JsValue::Bool(true)
            ),
            "websocket constructor smoke test failed"
        );
        assert_eq!(runtime.take_socket_connects().len(), 1);
    }

    #[test]
    fn browser_window_properties_are_global_names() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            window.google = { marker: 42 };
            globalThis.__window_to_global_ok = google.marker === 42;
            bareAssignmentFromScript = 'visible-on-window';
            globalThis.__global_to_window_ok = window.bareAssignmentFromScript === 'visible-on-window';
        "#;

        runtime.execute_script_sources(&dom, "https://www.google.de/", &[script.to_string()]);

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__window_to_global_ok"),
                JsValue::Bool(true)
            ),
            "window property was not readable as a global name"
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__global_to_window_ok"),
                JsValue::Bool(true)
            ),
            "global assignment was not mirrored to window"
        );
    }

    #[test]
    fn xhr_and_fetch_share_the_navigation_origin() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/a/page.html#home";
        runtime.set_same_origin_get(base, |url| {
            assert_eq!(url, "https://example.test/data.json");
            Some((200, br#"{"ok":true}"#.to_vec()))
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const xhr = new XMLHttpRequest();
            xhr.open("GET", "../data.json");
            xhr.send();
            window.xhrOK = xhr.status === 200 && JSON.parse(xhr.responseText).ok;
            fetch(" /data.json ").then(r => r.json()).then(data => window.fetchOK = data.ok);
            window.rejected = 0;
            for (const address of ["https://another.test/", "http://example.test/",
                                    "https://example.test:444/", "https://user@example.test/"]) {
                fetch(address).catch(() => { window.rejected++; });
            }
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert!(win.get_property("xhrOK").to_boolean());
        assert!(win.get_property("fetchOK").to_boolean());
        assert_eq!(win.get_property("rejected").to_number(), 4.);
        assert!(runtime.pending_http_requests.is_empty());
        runtime.reset();
        assert!(runtime.http_get.is_none());
    }

    #[test]
    fn default_get_cache_respects_fetch_and_xhr_bypasses() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/a/page.html";
        runtime.set_same_origin_get(base, |_| Some((200, b"network".to_vec())));
        runtime.set_cacheable_same_origin_get(|_| Some((200, b"cache".to_vec())));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const x = new XMLHttpRequest();
            x.open("GET", "data");
            x.setRequestHeader("Cache-Control", "no-cache");
            x.send();
            window.custom = x.responseText;
            x.open("GET", "data");
            x.send();
            window.plain = x.responseText;
            fetch("data").then(r => r.text()).then(t => window.normal = t);
            fetch("data", {cache:"no-store"}).then(r => r.text()).then(t => window.nostore = t);
            fetch("data", {headers:{"Pragma":"no-cache"}}).then(r => r.text()).then(t => window.pragma = t);
            fetch(new Request("data", {cache:"reload"})).then(r => r.text()).then(t => window.reloadResult = t);
            fetch("https://other.test/").catch(() => window.blocked = true);
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        for key in ["custom", "nostore", "pragma", "reloadResult"] {
            assert_eq!(win.get_property(key).to_js_string(), "network", "{}", key);
        }
        for key in ["plain", "normal"] {
            assert_eq!(win.get_property(key).to_js_string(), "cache", "{}", key);
        }
        assert!(win.get_property("blocked").to_boolean());
    }

    #[test]
    fn fetch_returns_internal_promise_when_page_wraps_promise_resolve() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            Promise.resolve = function(value) { return value; };
            var p = fetch('/gen_204');
            globalThis.__fetch_thenable_ok = typeof p.then === 'function';
            globalThis.__fetch_rejection_seen = false;
            p.then(
              function() { globalThis.__fetch_rejection_seen = 'unexpected'; },
              function() { globalThis.__fetch_rejection_seen = true; }
            );
        "#;

        runtime.execute_script_sources(&dom, "https://www.google.de/", &[script.to_string()]);

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__fetch_thenable_ok"),
                JsValue::Bool(true)
            ),
            "fetch did not return a thenable"
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__fetch_rejection_seen"),
                JsValue::Bool(true)
            ),
            "fetch rejection callback did not run"
        );
    }

    #[test]
    fn btoa_encodes_binary_string_code_units() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            globalThis.__btoa_ascii = btoa(String.fromCharCode(0x8a, 0xb6, 0xba));
            globalThis.__btoa_roundtrip =
                btoa(atob('ira6')) === 'ira6';
        "#;

        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert_eq!(
            runtime
                .engine
                .vm()
                .get_global("__btoa_ascii")
                .to_js_string(),
            "ira6"
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__btoa_roundtrip"),
                JsValue::Bool(true)
            ),
            "atob/btoa did not preserve binary string bytes"
        );
    }

    #[test]
    fn browser_global_functions_are_window_properties() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            globalThis.__global_parse_float_ok = window.parseFloat('12.5px') === 12.5;
            globalThis.__global_parse_int_ok = globalThis.parseInt('10', 10) === 10;
            globalThis.__global_is_finite_ok = window.isFinite(4) === true;
            globalThis.__global_is_nan_ok = window.isNaN(NaN) === true;
            globalThis.__global_eval_type_ok = typeof window.eval === 'function';
            globalThis.__global_eval_ok = window.eval('1 + 2') === 3;
            globalThis.__global_uri_ok =
                window.decodeURIComponent(encodeURIComponent('ä')) === 'ä';
            globalThis.__global_function_window_ok =
                globalThis.__global_parse_float_ok &&
                globalThis.__global_parse_int_ok &&
                globalThis.__global_is_finite_ok &&
                globalThis.__global_is_nan_ok &&
                globalThis.__global_eval_type_ok &&
                globalThis.__global_eval_ok &&
                globalThis.__global_uri_ok;
        "#;

        runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert!(
            matches!(
                runtime
                    .engine
                    .vm()
                    .get_global("__global_function_window_ok"),
                JsValue::Bool(true)
            ),
            "browser global functions were not visible through window/globalThis"
        );
    }

    #[test]
    fn pair_lists_share_their_methods_and_plain_objects_have_none() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const out = [];
            out.push(["keys", "values", "entries"].filter(name => name in {}).length);
            const {keys} = {}; out.push(typeof keys);
            for (const C of [URLSearchParams, Headers, FormData]) {
                const list = new C(); list.append("b", "1"); list.append("a", "2");
                const seen = []; list.forEach((v, k, l) => seen.push(k + v + (l === list)));
                out.push([C.name, list instanceof C, list.append === C.prototype.append, Object.keys(list).length,
                    [...list].join("/"), [...list.keys()].join(""), [...C.prototype.values.call(list)].join(""),
                    seen.join(","), String(list).slice(0, 16)].join(" "));
            }
            out.push(new Headers([["x-a", "1"], ["X-A", "2"]]).get("x-a"), new URL("https://a.b/?q=1").searchParams.get("q"));
            globalThis.report = out.join("|");
        "#)]);
        assert_eq!(runtime.engine.vm().get_global("report").to_js_string(),
            "0|undefined|URLSearchParams true true 0 b,1/a,2 ba 12 b1true,a2true b=1&a=2\
             |Headers true true 0 a,2/b,1 ab 21 a2true,b1true [object Headers]\
             |FormData true true 0 b,1/a,2 ba 12 b1true,a2true [object FormData|1, 2|1");
    }

    #[test]
    fn formdata_iterators_preserve_order_and_observe_new_entries() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            const form = new FormData();
            form.append("a", "1"); form.append("b", "2"); form.append("a", "3");
            const it = form.entries(), first = it.next().value;
            first[0] = "changed";
            form.append("c", "4");
            let values = [];
            for (const pair of it) values.push(pair.join(""));
            const names = Array.from(form.keys()).join("");
            const all = Array.from(form.values()).join("");
            form.set("a", "5");
            let last = [];
            for (const pair of form) last.push(pair.join(""));
            form.append("d", "6");
            let invalid = false;
            try { it.next.call({}); } catch (e) { invalid = e instanceof TypeError; }
            globalThis.observed = [names, all, values.join(""), last.join(""),
                it.next().done, form.entries === form[Symbol.iterator], invalid].join(":");
        "#;
        runtime.execute_script_sources(&dom, "https://example.test/", &[script.to_string()]);
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "abac:1234:b2a3c4:a5b2c4:true:true:true"
        );
    }

    #[test]
    fn navigation_timing_entries_have_their_own_interface_chain() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            const nav = performance.getEntriesByType("navigation")[0];
            const mark = performance.mark("m");
            const measurement = performance.measure("elapsed", "m");
            const seq = [
                nav instanceof PerformanceNavigationTiming,
                nav instanceof PerformanceResourceTiming,
                nav instanceof PerformanceEntry,
                nav.constructor === PerformanceNavigationTiming,
                nav.initiatorType === "navigation",
                nav.name === document.URL,
                mark instanceof PerformanceEntry,
                measurement instanceof PerformanceEntry,
                !(mark instanceof PerformanceResourceTiming)
            ];
            try { new PerformanceNavigationTiming(); } catch (e) { seq.push(e instanceof TypeError); }
            globalThis.observed = seq.join(",");
        "#;
        runtime.execute_script_sources(&dom, "https://example.test/one", &[script.to_string()]);
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true,true,true,true,true,true,true,true,true,true"
        );
    }

    #[test]
    fn performance_timeline_records_marks_and_measures() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        let script = r#"
            performance.mark('start');
            performance.mark('end');
            const measure = performance.measure('total', 'start', 'end');
            const marks = performance.getEntriesByName('start', 'mark');
            const measures = performance.getEntriesByType('measure');
            performance.clearMarks('start');
            globalThis.__performance_timeline_ok =
                marks.length === 1 &&
                measures.length === 1 &&
                measures[0].name === 'total' &&
                measure.entryType === 'measure' &&
                performance.getEntriesByName('start', 'mark').length === 0;
        "#;

        runtime.execute_script_sources(&dom, "https://browserbench.org/", &[script.to_string()]);

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert!(
            matches!(
                runtime.engine.vm().get_global("__performance_timeline_ok"),
                JsValue::Bool(true)
            ),
            "performance timeline API did not retain mark/measure entries"
        );
    }

    #[test]
    fn class_name_property_assignment_updates_virtual_node_attribute() {
        let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const el = document.createElement('div');
                el.className = 'text-white bg-dark';
                el.textContent = 'CoreVM';
                document.getElementById('root').appendChild(el);
                "#,
            )],
        );
        runtime.apply_mutations(&mut dom);

        assert!(
            dom.nodes.iter().any(|node| {
                matches!(
                    &node.node_type,
                    crate::dom::NodeType::Element { attrs, .. }
                        if attrs.iter().any(|a| a.name == "class" && a.value == "text-white bg-dark")
                )
            }),
            "className assignment should become a real class attribute"
        );
    }

    #[test]
    fn insert_before_null_appends_virtual_node_to_real_dom() {
        let mut dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const frame = document.createElement('iframe');
                frame.id = 'bench-frame';
                document.body.insertBefore(frame, null);
                "#,
            )],
        );
        runtime.apply_mutations(&mut dom);

        let body_id = dom.find_body().expect("body should exist");
        assert!(
            dom.nodes[body_id].children.iter().any(|&child_id| {
                matches!(
                    &dom.nodes[child_id].node_type,
                    crate::dom::NodeType::Element { tag: crate::dom::Tag::Iframe, attrs }
                        if attrs.iter().any(|a| a.name == "id" && a.value == "bench-frame")
                )
            }),
            "insertBefore(node, null) should append the virtual node into the real DOM"
        );
    }

    #[test]
    fn progress_max_property_assignment_updates_real_dom_attribute() {
        let mut dom = html::parse(
            "<html><body><progress id=\"progress-completed\"></progress></body></html>",
        );
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://browserbench.org/Speedometer3.1/",
            &[String::from(
                r#"
                const progress = document.getElementById('progress-completed');
                progress.max = 580;
                progress.value = 290;
                "#,
            )],
        );
        runtime.apply_mutations(&mut dom);

        let progress_id = dom
            .nodes
            .iter()
            .enumerate()
            .find_map(|(idx, node)| {
                matches!(
                    &node.node_type,
                    crate::dom::NodeType::Element {
                        tag: crate::dom::Tag::Progress,
                        ..
                    }
                )
                .then_some(idx)
            })
            .expect("progress element should exist");

        assert_eq!(dom.attr(progress_id, "max"), Some("580"));
        assert_eq!(dom.attr(progress_id, "value"), Some("290"));
    }

    #[test]
    fn moving_node_detaches_from_previous_js_parent() {
        let mut dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const a = document.createElement('section');
                const b = document.createElement('section');
                const frame = document.createElement('iframe');
                document.body.appendChild(a);
                document.body.appendChild(b);
                a.appendChild(frame);
                b.appendChild(frame);
                globalThis.__move_status = [
                    a.children.length,
                    a.firstChild === null,
                    frame.parentNode === b,
                    b.firstChild === frame,
                    b.children.length
                ].join('|');
                globalThis.__move_detached_old =
                    a.children.length === 0 &&
                    a.firstChild === null &&
                    frame.parentNode === b &&
                    b.firstChild === frame;
                frame.parentNode.removeChild(frame);
                globalThis.__move_removed_current =
                    b.children.length === 0 &&
                    b.firstChild === null &&
                    frame.parentNode === null;
                "#,
            )],
        );

        let window = runtime.engine.vm().get_global("window");
        assert!(
            matches!(
                window.get_property("__move_detached_old"),
                JsValue::Bool(true)
            ),
            "move status: {}",
            window.get_property("__move_status").to_js_string()
        );
        assert!(matches!(
            window.get_property("__move_removed_current"),
            JsValue::Bool(true)
        ));

        runtime.apply_mutations(&mut dom);
        let body_id = dom.find_body().expect("body should exist");
        let live_iframe_count = dom.nodes[body_id]
            .children
            .iter()
            .filter(|&&child_id| matches!(dom.tag(child_id), Some(crate::dom::Tag::Iframe)))
            .count();
        assert_eq!(
            live_iframe_count, 0,
            "moved iframe should not remain attached after current-parent removeChild"
        );
    }

    #[test]
    fn revoked_image_url_cannot_replay_a_cached_load_on_a_new_node() {
        let mut dom = html::parse("<body><img><img></body>");
        let mut rt = JsRuntime::new();
        rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.uri = URL.createObjectURL(new Blob(["pixels"]));
            window.items = document.querySelectorAll("img");
            for (let i=0; i<items.length; ++i) {
                items[i].addEventListener("load", () => {});
                items[i].addEventListener("error", () => {});
            }
            items[0].src = uri;
        "#)]);
        rt.apply_mutations(&mut dom);
        rt.notify_images(&dom, |_| Some(true));
        assert_eq!(rt.image_outcomes.len(), 1);
        let first = *rt.image_outcomes.keys().next().unwrap();
        assert_eq!(rt.image_outcomes[&first].1, "load");
        rt.eval_with_dom("URL.revokeObjectURL(uri); items[1].src = uri", &dom);
        rt.apply_mutations(&mut dom);
        rt.notify_images(&dom, |_| Some(true));
        assert_eq!(rt.image_outcomes.len(), 2);
        for (&id, (_, event)) in &rt.image_outcomes {
            assert_eq!(*event, if id == first { "load" } else { "error" });
            assert_eq!(dom.image_url(id).is_some(), id == first);
            assert!(dom.attr(id, "src").unwrap().starts_with("blob:"));
        }
    }

    fn image_burst_with_timers(count: usize) -> (crate::dom::Dom, JsRuntime) {
        let dom = html::parse(&format!("<body>{}</body>", "<img src='item.png'>".repeat(12)));
        let mut rt = JsRuntime::new();
        rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.trace = "";
            const items = document.querySelectorAll("img");
            for (let i=0; i<items.length; ++i) {
                items[i].addEventListener("load", () => window.trace += "i");
            }
        "#), format!("for (let i=0; i<{count}; ++i) setTimeout(() => window.trace += 't', 10);")]);
        rt.notify_images(&dom, |_| Some(true));
        (dom, rt)
    }

    #[cfg(feature = "host")]
    #[test]
    fn worker_shares_a_single_burst_budget_between_fetch_and_images() {
        let (dom, mut rt) = image_burst_with_timers(1);
        let url = "https://example.test/";
        rt.set_script_transport(url, |_| Some(super::ScriptResponse {
            status: 204,
            ..Default::default()
        }));
        rt.set_xhr_worker(super::XhrJob::run);
        rt.execute_script_sources(&dom, url, &[String::from(
            "for (let i=0; i<5; ++i) fetch('/ok').then(() => window.trace += 'f');",
        )]);
        assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 10);
        let trace = rt.eval_with_dom("trace", &dom).to_js_string();
        assert_eq!(trace.matches('f').count(), 5);
        assert_eq!(trace.matches('i').count(), 4);
        assert!(trace.ends_with('t'));
    }

    #[cfg(feature = "host")]
    #[test]
    fn worker_batches_short_image_handlers_without_spending_timer_slots() {
        let (dom, mut rt) = image_burst_with_timers(4);
        assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 10);
        assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiiiit");
        assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 4);
        assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiiiitiiit");
        assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 2);
    }

    #[cfg(feature = "host")]
    #[test]
    fn detached_worker_catches_up_late_timers_without_unbounded_work() {
        let dom = html::parse("<body></body>");
        let mut rt = JsRuntime::new();
        rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.trace = "";
            for (let i=0; i<8; ++i) setInterval(()=>window.trace += "i", 100);
            setTimeout(()=>window.trace += "h", 3000);
            for (let i=0; i<12; ++i) setTimeout(()=>window.trace += "t", 3200);
        "#)]);
        // The worker is returning from a long task with stale intervals.
        assert_eq!(rt.tick_with_http_burst(&dom, 3400, 4, 6), 10);
        assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiiiht");
        assert_eq!(rt.tick_with_budget(&dom, 1, 4), 4);
        assert_eq!(rt.tick_with_http_burst(&dom, 0, 4, 6), 7);
        // No acceleration for newly due intervals.
        assert_eq!(rt.tick_with_http_burst(&dom, 100, 4, 6), 4);
    }

    #[test]
    fn due_timers_progress_during_an_image_completion_burst() {
        let (dom, mut rt) = image_burst_with_timers(1);
        assert_eq!(rt.image_events.len(), 12);
        assert_eq!(rt.tick_with_budget(&dom, 5, 4), 4);
        assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiii");
        assert_eq!(rt.tick_with_budget(&dom, 5, 4), 4);
        assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiit");
        rt.tick(&dom, 16);
        assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiitiiiii");
    }

    #[test]
    fn timer_mutations_keep_virtual_node_identity_after_initial_insert() {
        let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const el = document.createElement('div');
                el.className = 'before';
                document.getElementById('root').appendChild(el);
                setTimeout(() => {
                    el.setAttribute('className', 'after');
                    el.textContent = 'updated';
                }, 1);
                "#,
            )],
        );
        runtime.apply_mutations(&mut dom);

        assert_eq!(runtime.tick(&dom, 1), 1);
        runtime.apply_mutations(&mut dom);

        assert!(
            dom.nodes.iter().any(|node| {
                matches!(
                    &node.node_type,
                    crate::dom::NodeType::Element { attrs, .. }
                        if attrs.iter().any(|a| a.name == "class" && a.value == "after")
                )
            }),
            "timer mutation should resolve the original virtual element to its real DOM node"
        );
        assert!(
            dom.nodes.iter().enumerate().any(|(idx, node)| {
                matches!(
                    &node.node_type,
                    crate::dom::NodeType::Element { attrs, .. }
                        if attrs.iter().any(|a| a.name == "class" && a.value == "after")
                            && dom.text_content(idx) == "updated"
                )
            }),
            "timer textContent mutation should update the inserted element"
        );
    }

    #[test]
    fn set_immediate_runs_as_zero_delay_macrotask_with_args() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                globalThis.__immediate_value = 'pending';
                setImmediate((a, b) => {
                    globalThis.__immediate_value = a + ':' + b;
                }, 'core', 'vm');
                "#,
            )],
        );

        assert_eq!(runtime.tick(&dom, 0), 1);
        assert!(matches!(
            runtime.engine.vm().get_global("__immediate_value"),
            JsValue::String(ref s) if s == "core:vm"
        ));
    }

    #[test]
    fn prefers_reduced_motion_reports_no_preference() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                globalThis.__reduced_motion_bool = matchMedia('(prefers-reduced-motion)').matches;
                globalThis.__reduced_motion_reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
                globalThis.__reduced_motion_none = matchMedia('(prefers-reduced-motion: no-preference)').matches;
                "#,
            )],
        );

        assert!(matches!(
            runtime.engine.vm().get_global("__reduced_motion_bool"),
            JsValue::Bool(false)
        ));
        assert!(matches!(
            runtime.engine.vm().get_global("__reduced_motion_reduce"),
            JsValue::Bool(false)
        ));
        assert!(matches!(
            runtime.engine.vm().get_global("__reduced_motion_none"),
            JsValue::Bool(true)
        ));
    }

    #[test]
    fn request_animation_frame_can_drive_style_frames() {
        let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const el = document.createElement('div');
                el.style.opacity = '0';
                document.getElementById('root').appendChild(el);
                let frames = 0;
                function step() {
                    frames++;
                    el.style.opacity = frames >= 2 ? '1' : '0.5';
                    if (frames < 2) requestAnimationFrame(step);
                }
                requestAnimationFrame(step);
                "#,
            )],
        );
        runtime.apply_mutations(&mut dom);

        assert_eq!(runtime.tick(&dom, 16), 1);
        runtime.apply_mutations(&mut dom);
        assert!(runtime.timers.len() >= 1);
        assert_eq!(runtime.tick(&dom, 16), 1);
        runtime.apply_mutations(&mut dom);

        assert!(dom.nodes.iter().any(|node| {
            matches!(
                &node.node_type,
                crate::dom::NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| a.name == "style" && a.value.contains("opacity: 1"))
            )
        }));
    }

    #[test]
    fn object_assign_class_name_updates_virtual_node_attribute() {
        let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const el = document.createElement('div');
                Object.assign(el, { className: 'relative mx-auto max-w-7xl px-6' });
                document.getElementById('root').appendChild(el);
                "#,
            )],
        );
        runtime.apply_mutations(&mut dom);

        assert!(
            dom.nodes.iter().any(|node| {
                matches!(
                    &node.node_type,
                    crate::dom::NodeType::Element { attrs, .. }
                        if attrs.iter().any(|a| a.name == "class" && a.value == "relative mx-auto max-w-7xl px-6")
                )
            }),
            "Object.assign should route className writes through the DOM property hook"
        );
    }

    #[test]
    fn lazy_collections_share_identity_and_discard_replaced_wrappers() {
        let mut dom = html::parse("<html><body><main><b>a</b>text<i>b</i></main></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const main = document.querySelector("main");
               const held = main.firstChild;
               window.shared = held === main.children[0] &&
                   held === document.querySelector("b") &&
                   main.childNodes.length === 3 && main.children.length === 2 &&
                   held.nextElementSibling === main.lastElementChild &&
                   main.childNodes[1].previousSibling === held;
               held.custom = "kept";
               main.innerHTML = "<u>new</u>";"#,
        )]);
        assert!(runtime.engine.vm().get_global("window").get_property("shared").to_boolean());
        let old = super::selector::find_first(&dom, "main > i").unwrap();
        runtime.apply_mutations(&mut dom);
        assert!(!runtime.element_wrappers.contains_key(&(old as i64)));
        assert!(runtime.eval_with_dom(
            "held.custom === 'kept' && held.parentNode === null && main.firstChild.tagName === 'U'",
            &dom
        ).to_boolean());
    }

    #[test]
    fn window_inherits_event_target_and_dispatches_without_document() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(r#"
                const seq = [window instanceof Window, window instanceof EventTarget];
                EventTarget.prototype.emitLocal = EventTarget.prototype.dispatchEvent;
                Window.prototype.signal = function() { return this.emitLocal(new Event("ping")); };
                document.addEventListener("ping", () => seq.push("wrong"));
                window.addEventListener("ping", function(e) {
                    seq.push(this === window && e.target === window && e.currentTarget === window);
                });
                seq.push(window.signal(), window.dispatchEvent(new Event("ping")));
                globalThis.observed = seq.join(",");
            "#)],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true,true,true,true,true,true"
        );
    }

    #[test]
    fn event_target_instrumentation_includes_existing_and_new_nodes() {
        let dom = html::parse("<html><body><input></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const field = document.querySelector("input");
                const install = EventTarget.prototype.addEventListener;
                let calls = "";
                EventTarget.prototype.addEventListener = function(name, fn) {
                    calls += this.tagName;
                    return install.call(this, name, fn);
                };
                field.addEventListener("input", () => { calls += "!"; });
                document.createElement("button").addEventListener("click", () => {});
                field.dispatchEvent(new Event("input"));
                globalThis.observed = calls;
                "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "INPUTBUTTON!"
        );
    }

    #[test]
    fn inserted_classic_scripts_run_synchronously_once_and_restore_current_script() {
        let dom = html::parse("<html><head><script></script></head><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                window.log = "";
                const previous = document.currentScript;
                const js = document.createElement('script');
                js.textContent = "window.log += document.currentScript === js ? '1' : '0';";
                const detached = document.createElement("div");
                detached.appendChild(js);
                window.log += "A";
                document.head.appendChild(js);
                window.log += "B";
                document.head.appendChild(js);
                const second = document.createElement("script");
                second.text = "window.log += '2';";
                document.head.insertBefore(second, js);
                const data = document.createElement("script");
                data.type = "application/json";
                data.text = "window.log += 'bad';";
                document.head.appendChild(data);
                const remote = document.createElement("script");
                remote.src = "/separate.js"; remote.text = "window.log += 'bad';";
                document.head.appendChild(remote);
                window.log += document.currentScript === previous ? "C" : "D";
            "#,
            )],
        );
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("log").to_js_string(), "A1B2C");
    }

    #[test]
    fn crypto_fills_only_integer_view_and_formats_version_four_uuids() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const bytes = new Uint8Array(1028);
                const view = bytes.subarray(2, 1026);
                const same = crypto.getRandomValues(view) === view;
                let mixed = 0, rejected = 0;
                for(let i=2;i<1026;i++) mixed |= bytes[i];
                for(const invalid of [new Float32Array(2), new Uint8Array(65537), {}]) {
                    try {crypto.getRandomValues(invalid);} catch(e) { rejected++; }
                }
                const id = crypto.randomUUID();
                globalThis.observed = [crypto instanceof Crypto, same, bytes[0],bytes[1],
                    bytes[1026],bytes[1027], mixed>0, rejected, id.length,id[14],
                    "89ab".includes(id[19])].join("/");
            "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/0/0/0/0/true/3/36/4/true"
        );
    }

    #[test]
    fn window_messages_have_event_ancestry_and_an_independent_payload() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const init = new MessageEvent('message', {data:7, origin:'https://example.test'});
            var valid = init instanceof Event && init instanceof MessageEvent && init.data===7 &&
                init.ports.length===0 && init.origin==='https://example.test';
            var received = false;
            window.addEventListener('message', function(e) {
                received = e instanceof MessageEvent && e.data===42 && e.target===window &&
                    e.source===window && this===window && e.ports!==init.ports;
            });
            window.postMessage(41, 'https://elsewhere.test');
            window.postMessage(42, '*');
            valid = valid && !received;
            try { postMessage(43, 'nowhere'); valid = false; } catch (e) { valid = valid && e.name === 'SyntaxError'; }
        "#)]);
        assert!(runtime.engine.vm().get_global("valid").to_boolean());
        runtime.tick(&dom, 1);
        assert!(runtime.engine.vm().get_global("received").to_boolean());
    }

    #[test]
    fn message_ports_dispatch_in_order_after_start_and_stop_on_close() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const channel = new MessageChannel();
                const port = channel.port1;
                const post = MessagePort.prototype.postMessage;
                window.observed = [channel instanceof MessageChannel, port instanceof MessagePort,
                    port instanceof EventTarget, port.postMessage === post].join("/");
                const data = {n:1};
                post.call(channel.port2, data);
                data.n = 2;
                port.addEventListener("message", event => { if(event instanceof MessageEvent) window.observed += "+" + event.data.n; });
                port.onmessage = event => window.observed += "-" + event.data.n;
                channel.port2.postMessage(data);
                channel.port2.close();
                channel.port2.postMessage({n:3});
            "#,
            )],
        );
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(
            win.get_property("observed").to_js_string(),
            "true/true/true/true"
        );
        runtime.tick(&dom, 16);
        assert_eq!(
            win.get_property("observed").to_js_string(),
            "true/true/true/true-1+1-2+2"
        );
    }

    #[test]
    fn class_list_views_share_token_list_methods() {
        let dom = html::parse("<body class='first'></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const tokens = document.body.classList;
                const add = DOMTokenList.prototype.add;
                add.call(tokens, "second", "third");
                tokens.remove("second");
                globalThis.observed = [tokens instanceof DOMTokenList,
                    tokens.add === add, tokens.length, tokens.value,
                    tokens.contains("third"), Array.from(tokens).join(",")].join("/");
            "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/2/first third/true/first,third"
        );
    }

    #[test]
    fn inline_and_computed_styles_share_css_declaration_methods() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"
                const node = document.body;
                const style = node.style;
                style.setProperty("background-color","red");
                const computed = getComputedStyle(node);
                const get = CSSStyleDeclaration.prototype.getPropertyValue;
                let locked = false;
                try { computed.removeProperty("color"); } catch (e) { locked = e.name === 'NoModificationAllowedError'; }
                globalThis.observed = [style instanceof CSSStyleDeclaration,
                    computed instanceof CSSStyleDeclaration,
                    style.getPropertyValue === get, computed.getPropertyValue === get,
                    get.call(style, "background-color"), get.call(computed, "display"),
                    style.removeProperty("background-color"), locked].join("/");
            "#,
        )]);
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/true/true/red/block/red/true"
        );
    }

    #[test]
    fn plugin_lists_match_browser_capabilities_and_consent_is_page_owned() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                globalThis.observed = [navigator.plugins instanceof PluginArray,
                    navigator.plugins === navigator.plugins,
                    navigator.plugins.length, navigator.plugins.item(0) === null,
                    navigator.mimeTypes instanceof MimeTypeArray,
                    navigator.mimeTypes.namedItem("application/pdf") === null,
                    navigator.pdfViewerEnabled,
                    typeof window.__tcfapi, typeof window.__cmp, typeof window.__uspapi,
                    typeof window.__tcfapiLocator].join("/");
            "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/0/true/true/true/false/undefined/undefined/undefined/undefined"
        );
    }

    #[test]
    fn window_reflect_preserves_constructor_dispatch_during_feature_detection() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const same = window.Reflect === Reflect;
            const reflect = globalThis.Reflect || (globalThis.Reflect = {});
            function Packet(version) { this.version = version; }
            const packet = reflect.construct(Packet, [7]);
            globalThis.observed = [same, packet instanceof Packet, packet.version].join('/');
        "#)]);
        assert_eq!(runtime.engine.vm().get_global("observed").to_js_string(), "true/true/7");
    }

    #[test]
    fn navigator_does_not_advertise_unavailable_service_workers() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                globalThis.observed = "serviceWorker" in navigator
                    ? "registration" : typeof navigator.serviceWorker;
                "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "undefined"
        );
    }

    #[test]
    fn navigator_interface_exposes_readonly_web_idl_attributes() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const get = Object.getOwnPropertyDescriptor(Navigator.prototype, "userAgent").get;
                let illegal = false;
                try { new Navigator(); } catch (e) { illegal = e instanceof TypeError; }
                globalThis.observed = [navigator instanceof Navigator,
                    Navigator === window.Navigator,
                    navigator.constructor === Navigator,
                    get.call(navigator) === navigator.userAgent,
                    typeof navigator.userAgent, navigator.languages[0] === navigator.language,
                    typeof Navigator.prototype.sendBeacon, illegal].join("/");
            "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/true/true/string/true/function/true"
        );
    }

    #[test]
    fn xhr_exposes_event_target_chain_and_prototype_methods() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                const xhr = new XMLHttpRequest();
                const state = [];
                const open = XMLHttpRequest.prototype.open;
                XMLHttpRequest.prototype.open = function(method, url) {
                    state.push(method); return open.call(this, method, url);
                };
                xhr.addEventListener("readystatechange", e => state.push(e.target.readyState));
                xhr.upload.addEventListener("progress", e => state.push(e.type));
                xhr.upload.dispatchEvent(new Event("progress"));
                xhr.open("GET", "file");
                globalThis.observed = [xhr instanceof XMLHttpRequest,
                    XMLHttpRequest === window.XMLHttpRequest,
                    xhr instanceof XMLHttpRequestEventTarget, xhr instanceof EventTarget,
                    xhr.upload instanceof XMLHttpRequestUpload,
                    xhr.upload instanceof XMLHttpRequestEventTarget,
                    XMLHttpRequest.DONE, xhr.OPENED, state.join(",")].join("/");
            "#,
            )],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/true/true/true/true/4/1/progress,GET,1"
        );
    }

    #[test]
    fn once_is_consumed_before_nested_dispatch_and_does_not_replace_an_existing_listener() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[r#"
            const log=[],b=document.body;
            function first(){
                log.push("first");
                if (log.length===1) b.dispatchEvent(new Event("tick"));
            }
            function last(){log.push("last");}
            b.addEventListener("tick",first,{once:true});
            b.addEventListener("tick",last);
            b.addEventListener("tick",last,{once:true});
            b.dispatchEvent(new Event("tick"));
            b.dispatchEvent(new Event("tick"));
            globalThis.result=log.join(",");
            window.addEventListener("click",()=>log.push("window"),{once:true,capture:true});
            document.addEventListener("click",()=>log.push("document"),{once:true});
            b.addEventListener("click",()=>{ log.push("body");globalThis.order=log.join(","); });
        "#.into()]);
        assert_eq!(runtime.engine.vm().get_global("result").to_js_string(), "first,last,last,last");
        for _ in 0..2 {
            assert!(runtime.dispatch_event(&dom, dom.find_body().unwrap(), "click", &super::EventData::None));
        }
        assert_eq!(runtime.engine.vm().get_global("order").to_js_string(),
                   "first,last,last,last,window,body,document,body");
    }

    #[test]
    fn stopped_events_leave_unreached_once_listeners_and_readded_callbacks_for_later() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[r#"
            const log=[],b=document.body;
            function tick(){log.push('tick');}
            b.addEventListener("click", e => {
                log.push("stop");e.stopImmediatePropagation();
            }, {get once(){return true;}});
            b.addEventListener("click", () => {
                log.push("replace");
                b.removeEventListener("click",tick);
                b.addEventListener("click",tick,{once:true});
            },{once:true});
            b.addEventListener("click",tick);
            b.addEventListener("click",()=>globalThis.result=log.join(","));
        "#.into()]);
        for _ in 0..4 {
            runtime.dispatch_event(&dom, dom.find_body().unwrap(), "click", &super::EventData::None);
        }
        assert_eq!(runtime.engine.vm().get_global("result").to_js_string(), "stop,replace,tick");
    }

    #[test]
    fn prevent_default_is_immediate_cancelable_and_local_to_the_event() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[r#"
            const e=document.createElement('button'),trace=[];
            e.addEventListener('test',x=>{
                const side=new Event('side',{cancelable:true});
                side.preventDefault();
                trace.push(side.defaultPrevented,x.defaultPrevented);
                x.preventDefault();
                trace.push(x.defaultPrevented);
            });
            for (const cancelable of [false,true]) {
                const x=new Event('test',{cancelable});
                trace.push(e.dispatchEvent(x),x.defaultPrevented);
            }
            globalThis.result=trace.join(',');
            document.body.addEventListener('click',ev=>{
                const other = new Event('side',{cancelable:true});
                other.preventDefault();
                globalThis.canceled=ev.defaultPrevented;
            });
        "#.into()]);
        assert_eq!(runtime.engine.vm().get_global("result").to_js_string(),
                   "true,false,false,true,false,true,false,true,false,true");
        assert!(runtime.dispatch_event(&dom, dom.find_body().unwrap(), "click", &super::EventData::None));
        assert!(matches!(runtime.engine.vm().get_global("canceled"), JsValue::Bool(false)));
    }

    #[test]
    fn script_clicks_on_created_buttons_are_untrusted_and_non_recursive() {
        let mut page = crate::WebView::new_headless(300, 180);
        page.set_html_no_js("<html><body></body></html>");
        page.execute_js(&[r#"
            const button=document.createElement("button"), trace=[];
            document.body.addEventListener("click", e=>trace.push("capture"),true);
            document.body.addEventListener("click", e=>trace.push("bubble"));
            let count=0;
            button.addEventListener("click",e=>{
                trace.push(e.target===button&&!e.isTrusted&&e.composed?"click":"bad");
                if(++count<4)button.click();
            });
            button.click();
            document.body.appendChild(button);
            button.click();
            button.disabled=true;
            button.click();
            button.disabled=false;
            button.click();
            button.setAttribute('disabled','');
            button.click();
        "#.into()]);
        page.execute_js(&["button.removeAttribute('disabled'); button.click(); console.log(trace.join(','))".into()]);
        assert_eq!(page.js_console().join(" "), "click,capture,click,bubble,capture,click,bubble,capture,click,bubble");
    }

    #[test]
    fn element_click_dispatches_listener_and_respects_prevent_default() {
        let dom = html::parse(
            "<html><body><form id=\"f\"><button id=\"b\" name=\"go\" value=\"1\">Go</button></form></body></html>",
        );
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from(
                r#"
                let seen = 0;
                const b = document.getElementById('b');
                b.addEventListener('click', (event) => {
                    seen += 1;
                    event.preventDefault();
                });
                b.click();
                globalThis.__click_seen = seen;
                "#,
            )],
        );

        assert_eq!(
            runtime.engine.vm().get_global("__click_seen").to_number() as i32,
            1
        );
        assert!(
            !runtime
                .mutations
                .iter()
                .any(|m| matches!(m, super::DomMutation::FormSubmit { .. })),
            "preventDefault on a synthetic click must cancel the submit default action"
        );
    }

    #[test]
    fn clicked_links_ask_for_files_even_outside_the_document() {
        let mut page = crate::WebView::new(400, 200);
        page.set_url("https://example.test/");
        page.set_html("<a id=l href=/file.bin download='x y.bin'><b id=b>File</b></a><a id=p href=/page>Page</a>");
        page.execute_js(&[r#"
            const a = document.createElement('a');
            a.href = URL.createObjectURL(new Blob(['a,b\n'], { type: 'text/csv' }));
            a.download = 'table.csv';
            a.click();
            URL.revokeObjectURL(a.href);
            document.getElementById('l').click();
            document.getElementById('p').click();
            console.log(a.getAttribute('download') + ' ' + document.getElementById('l').download);
        "#.into()]);
        assert_eq!(page.js_console().join(""), "table.csv x y.bin");
        let asked = page.take_pending_navigation_requests();
        let file = |name: &str, data: Option<&[u8]>| Some(super::Download { name: name.into(), data: data.map(Vec::from) });
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[0].download, file("table.csv", Some(b"a,b\n")));
        assert_eq!((asked[1].url.as_str(), &asked[1].download), ("/file.bin", &file("x y.bin", None)));
        assert_eq!((asked[2].url.as_str(), &asked[2].download), ("/page", &None));
        let dom = page.dom().unwrap();
        let find = |id: &str| (0..dom.nodes.len()).find(|n| dom.attr(*n, "id") == Some(id)).unwrap();
        assert_eq!(page.link_download_for_node(find("b")), file("x y.bin", None));
        assert_eq!(page.link_download_for_node(find("p")), None);
    }

    #[test]
    fn element_click_queues_default_form_submit() {
        let dom = html::parse(
            "<html><body><form id=\"f\"><button id=\"b\" name=\"go\" value=\"1\">Go</button></form></body></html>",
        );
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/",
            &[String::from("document.getElementById('b').click();")],
        );

        assert!(
            runtime
                .mutations
                .iter()
                .any(|m| matches!(m, super::DomMutation::FormSubmit { form_node_id } if dom.attr(*form_node_id, "id") == Some("b"))),
            "programmatic button.click() should perform the browser submit default action"
        );
    }

    #[test]
    fn live_id_document_lookup_tracks_insert_remove_reorder_attributes() {
        let mut dom = html::parse("<body><main id='root'><p id='a'></p></main><template><span id='hidden'></span></template></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const lookup = id => document.getElementById(id);
            const root = lookup("root"), first = lookup("a");
            const el = document.createElement("span");
            el.id = "a";
            window.detached = lookup("a") === first && lookup("hidden") === null;
            root.insertBefore(el, first);
            window.inserted = lookup("a") === el;
            root.appendChild(el);
            window.reordered = lookup("a") === first;
            el.setAttribute("id", "special:name 123");
            window.literal = lookup("special:name 123") === el && el.id === "special:name 123";
            first.id = "x";
            window.renamed = lookup("x") === first && lookup("a") === null &&
                first.getAttribute("id") === "x" && first.hasAttribute("ID");
            first.remove();
            window.removed = lookup("x") === null;
            const frag = document.createDocumentFragment(), box = document.createElement("div");
            box.appendChild(el);
            frag.appendChild(box);
            window.nested = frag.getElementById("special:name 123") === el;
            window.moved = lookup("special:name 123") === null;
            root.appendChild(frag);
            window.reattached = lookup("special:name 123") === el;
            window.inherited = document.getElementById === Document.prototype.getElementById;
            setTimeout(() => {
                window.committed = lookup("special:name 123") === el;
                el.removeAttribute("id");
                window.cleared = lookup("special:name 123") === null &&
                    el.id === "" && !el.hasAttribute("id") && el.getAttribute("id") === null;
            }, 0);
        "#)]);
        runtime.apply_mutations(&mut dom);
        runtime.tick(&dom, 16);
        let win = runtime.engine.vm().get_global("window");
        let checks = ["detached", "inserted", "reordered", "literal", "renamed", "removed", "nested",
            "moved", "reattached", "inherited", "committed", "cleared"];
        let failures: Vec<_> = checks.iter().filter(|key| !win.get_property(key).to_boolean()).collect();
        assert!(failures.is_empty(), "failed checks: {failures:?}");
    }

    #[test]
    fn document_queries_handle_sparse_virtual_ids_and_interleaved_text() {
        let mut dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        // Exercise the reserved -9999 wrapper sentinel without building a huge document.
        runtime.next_virtual_id = -9996;
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const holder = document.createElement("section");
            document.body.appendChild(holder);
            for (let i=0; i<24; i++) holder.appendChild(document.createTextNode("t"));
            const target = document.createElement("button");
            target.id = "end";
            holder.appendChild(target);
            window.found = document.getElementById("end") === target;
        "#)]);
        assert!(runtime.engine.vm().get_global("window").get_property("found").to_boolean());
        runtime.apply_mutations(&mut dom);
        assert!(super::selector::find_first(&dom, "section > button#end").is_some());
    }

    /// Every search by ID is compared with a walk through the tree.
    #[test]
    fn ids_are_found_while_nodes_are_on_the_move() {
        let mut dom = html::parse("<body><div id=a><p id=b><i id=c></i></p></div><template id=t><b id=d></b></template><ul id=e></ul></body>");
        let mut runtime = JsRuntime::new();
        let script = String::from(r#"
            var seed = window.seed || 7;
            const rnd = n => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
            window.pool = window.pool || [..."abcet"].map(id => document.getElementById(id));
            for (let step = 0; step < 150; step++) {
                const node = pool[rnd(pool.length)], other = pool[rnd(pool.length)];
                try {
                    switch (rnd(9)) {
                        case 0: { const made = document.createElement(rnd(9) ? "div" : "template"); made.id = "n" + rnd(12); pool.push(made); break; }
                        case 1: case 2: node.appendChild(other); break;
                        case 3: node.insertBefore(other, node.firstChild); break;
                        case 4: other.remove(); break;
                        case 5: if (!rnd(4)) node.innerHTML = `<i id=n${rnd(12)}></i>`; break;
                        case 6: if (!rnd(4)) node.replaceWith(other); break;
                        case 7: if (!rnd(6)) node.replaceChildren(); break;
                        case 8: { const part = document.createDocumentFragment(); part.append(other); document.body.append(part); }
                    }
                } catch (e) {}
                for (const id of ["a", "b", "c", "d", "e", "t", "n" + rnd(12)]) window.hits = (window.hits || 0) + !!document.getElementById(id);
            }
            window.seed = seed;
        "#);
        for _ in 0..12 {
            runtime.execute_script_sources(&dom, "https://example.test/", &[script.clone()]);
            runtime.apply_mutations(&mut dom);
        }
        let hits = runtime.engine.vm().get_global("window").get_property("hits").to_number();
        assert!(hits > 1000.0, "{hits}");
    }

    #[test]
    fn document_queries_share_prototypes_and_observe_pending_changes() {
        let dom = html::parse("<body><div class='one two'></div><template><i id='child'></i></template></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const old = document.querySelector(".one");
            const node = document.createElement("section");
            node.id = "pending";
            node.className = "two one three";
            node.setAttribute("name", "form-field");
            document.body.insertBefore(node, old);
            const pair = document.getElementsByClassName("  one\ttwo ");
            window.classes = pair.length === 2 && pair[0] === node && pair[1] === old;
            old.className = "three";
            window.changed = document.querySelectorAll(".one").length === 1 &&
                document.getElementsByClassName("one two").length === 1 &&
                document.getElementsByClassName("  ").length === 0;
            window.selectors = document.querySelector('#pending') === node &&
                document.querySelector(".three") === node && document.querySelector("section") === node;
            window.collections = document.getElementsByName("form-field")[0] === node &&
                document.getElementsByTagName("SECTION")[0] === node;
            window.methods = ["getElementsByClassName", "querySelector", "querySelectorAll",
                "getElementsByTagName", "createElement", "createTextNode"].every(
                k => document[k] === Document.prototype[k] && !document.hasOwnProperty(k));
            const fragment = document.querySelector("template").content;
            window.scope = fragment.getElementById("pending") === null &&
                fragment.getElementById("child").tagName === "I";
            const shadow = node.attachShadow({mode: "open"});
            const inner = document.createElement("span");
            inner.id = "special:1 #2";
            shadow.appendChild(inner);
            window.isolated = shadow.getElementById(inner.id) === inner &&
                document.getElementById(inner.id) === null;
            document.body.textContent = "";
            window.emptied = document.querySelector(".three") === null;
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        for key in ["classes", "changed", "selectors", "collections", "methods", "scope", "isolated", "emptied"] {
            assert!(win.get_property(key).to_boolean(), "{key}");
        }
    }

    #[test]
    fn component_metadata_does_not_replace_dynamic_classes() {
        let mut dom = html::parse("<body><div class='container'></div></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const node = document.querySelector(".container");
            node.classList.add("ready", "paused");
            node.__reactProps$test = {className:"container"};
        "#)]);
        runtime.apply_mutations(&mut dom);
        assert!(super::selector::find_first(&dom, "div.container.ready.paused").is_some());
    }

    #[test]
    fn class_list_tracks_attribute_writes_across_dom_commits() {
        let mut dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const field = document.createElement("input");
               const tokens = field.classList;
               field.setAttribute("class", "base");
               tokens.add("first", "second");
               window.initial = field.className === "base first second";
               document.body.appendChild(field);
               setTimeout(() => {
                   field.className = "updated";
                   tokens.add("active");
                   window.current = tokens === field.classList &&
                       field.getAttribute("class") === "updated active";
                   field.removeAttribute("class");
                   window.empty = !field.hasAttribute("class") && !tokens.contains("active");
                   tokens.add("last");
               }, 0);"#,
        )]);
        runtime.apply_mutations(&mut dom);
        assert!(super::selector::find_first(&dom, "input.base.second").is_some());
        runtime.tick(&dom, 16);
        runtime.apply_mutations(&mut dom);
        let win = runtime.engine.vm().get_global("window");
        for key in ["initial", "current", "empty"] {
            assert!(win.get_property(key).to_boolean(), "{key}");
        }
        assert!(super::selector::find_first(&dom, "input.last").is_some());
    }

    #[test]
    fn observing_custom_element_receives_one_removal_with_the_previous_value() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.trace = '';
            class Entry extends HTMLElement {
                static get observedAttributes() { return ['title']; }
                attributeChangedCallback(name, old, value) {
                    window.trace += old + ':' + value + ';';
                }
            }
            customElements.define('test-entry', Entry);
            const item = document.createElement('test-entry');
            document.body.appendChild(item);
            item.setAttribute('title','ready');
            item.toggleAttribute('title',true);
            item.toggleAttribute('title',false);
            item.removeAttribute('title');
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("trace").to_js_string(), "null:ready;ready:null;");
    }

    #[test]
    fn text_content_descriptor_outlives_the_invoking_property_name() {
        let dom = html::parse("<main></main>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const pair = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');
            const host = document.createElement('test-box');
            host.appendChild(document.createTextNode('first'));
            window.trace = String(pair.get.call(host));
            pair.set.call(host, 'next');
            window.trace += ':' + host.textContent;
            const wrapper = {};
            Object.defineProperty(wrapper, 'text', {get: () => pair.get.call(host)});
            window.trace += ':' + wrapper.text;
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("trace").to_js_string(), "first:next:next");
    }

    #[test]
    fn content_attribute_reads_and_toggles_see_pending_writes() {
        let dom = html::parse("<p data-state='old'>text</p>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            function check(el) {
                el.setAttribute('data-state', 'ready');
                if (!el.hasAttribute('data-state') || el.getAttribute('data-state') !== 'ready') return 'missing';
                if (!el.toggleAttribute('data-state',true) || el.getAttribute('data-state') !== 'ready') return 'lost';
                if (el.toggleAttribute('data-state') || el.hasAttribute('data-state')) return 'retained';
                if (el.toggleAttribute('data-state',false)) return 'forced';
                if (!el.toggleAttribute('data-state') || el.getAttribute('data-state') !== '') return 'absent';
                el.removeAttribute('data-state');
                return el.getAttribute('data-state') === null ? 'ok' : 'stale';
            }
            window.result = check(document.querySelector('p')) + ':' + check(document.createElement('p'));
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("result").to_js_string(), "ok:ok");
    }

    #[test]
    fn attribute_lists_include_pending_changes_and_text_ranges_use_utf16() {
        let dom = html::parse("<body><p title='old'>a😀z</p></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const p = document.querySelector("p");
            p.setAttribute("title", "new");
            p.setAttribute("lang", "de");
            window.attrs = p.attributes.length === 2;
            p.removeAttributeNode(p.attributes[0]);
            window.removed = p.attributes.length === 1 && p.attributes[0].name === "lang";
            const text = p.firstChild;
            const selection = document.getSelection();
            selection.collapse(text, 3);
            selection.extend(text, 1);
            const range = selection.getRangeAt(0);
            window.rangeOK = selection === window.getSelection() && range.startOffset === 1 &&
                range.endOffset === 3 && selection.toString() === "😀";
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        for key in ["attrs", "removed", "rangeOK"] {
            assert!(win.get_property(key).to_boolean(), "{key}");
        }
    }

    #[test]
    fn element_queries_only_include_own_descendants() {
        let dom = html::parse("<main><span class='a b'></span><div><span class='b'></span></div></main><span class='a b'></span>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const main = document.querySelector("main");
               const detached = document.createElement("div");
               const child = document.createElement("span");
               detached.appendChild(child);
               window.scoped = detached.getElementsByTagName("*").length === 1 &&
                   detached.getElementsByTagName("span")[0] === child &&
                   main.getElementsByTagName("SPAN").length === 2 &&
                   main.getElementsByClassName("a b").length === 1 &&
                   main.querySelectorAll("div > span.b").length === 1;"#,
        )]);
        assert!(runtime.engine.vm().get_global("window").get_property("scoped").to_boolean());
    }

    #[test]
    fn temporary_document_feature_detection_preserves_the_active_page() {
        let mut dom = html::parse("<body><main><input></main></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const separate = document.implementation.createHTMLDocument("Feature test");
               separate.body.innerHTML = "<form></form><form></form>";
               const div = separate.createElement("div");
               separate.head.appendChild(div);
               window.isolated = separate.title === "Feature test" &&
                   separate !== document && separate.defaultView === null &&
                   separate.body.childNodes.length === 2 &&
                   separate.body.firstChild.ownerDocument === separate &&
                   separate.head.lastChild === div &&
                   separate.querySelectorAll("form").length === 2 &&
                   document.querySelectorAll("form").length === 0;"#,
        )]);
        assert!(runtime.engine.vm().get_global("window").get_property("isolated").to_boolean());
        runtime.apply_mutations(&mut dom);
        assert!(super::selector::find_first(&dom, "main > input").is_some());
    }

    #[test]
    fn html_parser_returns_an_inert_document_and_allows_node_adoption() {
        let mut dom = html::parse("<html><body><main></main></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const main = document.querySelector('main');
               const parsed = new DOMParser().parseFromString(
                  '<ul><li class="label">Hello</li></ul>', 'text/html');
               globalThis.separate = parsed !== document &&
                  parsed.querySelector('main') === null &&
                  parsed.querySelector('li').firstChild.data === 'Hello' &&
                  document.querySelector('li') === null;
               main.replaceChildren(...parsed.body.childNodes);"#,
        )]);
        assert!(runtime.engine.vm().get_global("window").get_property("separate").to_boolean());
        runtime.apply_mutations(&mut dom);
        let li = super::selector::find_first(&dom, "main > ul > li.label").unwrap();
        assert_eq!(dom.text_content(li), "Hello");
    }

    #[test]
    fn native_click_exposes_composed_path_only_during_dispatch() {
        let dom = html::parse("<html><body><main><button>Open</button></main></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            var sequence = '', seen;
            const button = document.querySelector('button');
            window.addEventListener('click', e => {
                if(e instanceof MouseEvent && e.composedPath()[0]===button && e.eventPhase===1) sequence+='w';
            }, true);
            button.addEventListener('click', e => {
                if(e.composedPath()[1]===button.parentNode && e.eventPhase===2) sequence+='b';
            });
            document.addEventListener('click', e => {
                const path = e.composedPath();
                if(path[path.length-1]===window && path[path.length-2]===document &&
                   e.currentTarget===document && e.eventPhase===3) sequence+='d';
                seen=e;
            });
        "#)]);
        let id = super::selector::find_first(&dom, "button").unwrap();
        assert!(runtime.dispatch_event(&dom, id, "click", &super::EventData::None));
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            "if(seen && seen.currentTarget===null && !seen.composedPath().length) sequence+='.';"
        )]);
        assert_eq!(runtime.engine.vm().get_global("sequence").to_js_string(), "wbd.");
    }

    #[test]
    fn keyboard_targets_focused_virtual_node_until_blur() {
        let mut dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const input = document.createElement("textarea");
               document.body.appendChild(input);
               input.addEventListener("focus", () => { window.focused = true; });
               input.addEventListener("keydown", e => {
                   window.pressed = e instanceof KeyboardEvent && e.target === input && document.activeElement === input &&
                       e.key === "h" && e.keyCode === 72;
                   input.blur();
                   e.preventDefault();
               });
               input.focus();"#,
        )]);
        runtime.apply_mutations(&mut dom);
        assert!(runtime.engine.get_global("window").get_property("focused").to_boolean());
        let target = runtime.keyboard_target(&dom).unwrap();
        assert_eq!(Some(target), super::selector::find_first(&dom, "textarea"));
        let key = super::EventData::Keyboard {
            key: String::from("h"), code: String::from("KeyH"),
            key_code: 72, which: 72, char_code: 0,
            ctrl_key: false, alt_key: false, shift_key: false, meta_key: false,
            repeat: false, is_composing: false,
        };
        assert!(!runtime.dispatch_event(&dom, target, "keydown", &key));
        assert!(runtime.engine.get_global("window").get_property("pressed").to_boolean());
        assert_eq!(runtime.keyboard_target(&dom), dom.find_body());
    }

    #[test]
    fn move_and_remove_update_live_collections_before_commit() {
        let mut dom = html::parse("<html><body><main><i></i>text<b></b></main><div></div></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const main = document.querySelector("main");
               const div = document.querySelector("div");
               const nodes = main.childNodes, elems = main.children;
               const first = main.firstChild;
               main.insertBefore(first, first);
               window.unchanged = first === main.firstChild && nodes.length === 3;
               const end = document.createElement('span');
               div.appendChild(end);
               for (let i = 0; i < 6 && main.firstChild; i++) {
                   div.insertBefore(main.firstChild, end);
               }
               window.moved = nodes.length === 0 && elems.length === 0 &&
                   main.firstChild === null && main.lastChild === null &&
                   div.childNodes.length === 4 && div.children.length === 3 &&
                   first.parentNode === div && first.nextSibling.nodeType === 3 &&
                   first.nextElementSibling === div.children[1];
               first.remove();
               end.remove();
               window.removed = first.parentNode === null && first.nextSibling === null &&
                   div.childNodes.length === 2 && div.childElementCount === 1 &&
                   div.firstChild.previousSibling === null &&
                   div.lastChild.nextSibling === null && div.lastChild.previousElementSibling === null;"#,
        )]);
        for status in ["unchanged", "moved", "removed"] {
            assert!(runtime.engine.vm().get_global("window").get_property(status).to_boolean(), "{status}");
        }
        runtime.apply_mutations(&mut dom);
        let source = super::selector::find_first(&dom, "main").unwrap();
        let target = super::selector::find_first(&dom, "div").unwrap();
        assert!(dom.nodes[source].children.is_empty());
        assert_eq!(dom.nodes[target].children.len(), 2);
        assert_eq!(dom.text_content(target), "text");
    }

    #[test]
    fn classic_script_types_must_match_a_full_javascript_essence() {
        let dom = html::parse(r#"<body>
            <script type=" Application/X-JavaScript " src="a.js"></script>
            <script type="text/javascript1.5" src="b.js"></script>
            <script type="text/javascript1.6" src="version.js"></script>
            <script type="text/javascript; charset=utf-8" src="parameter.js"></script>
            <script type="application/json" src="data.js"></script>
            <script type="text/plain" src="text.js"></script>
        </body>"#);
        let entries = JsRuntime::collect_script_entries(&dom);
        assert!(matches!(entries.as_slice(), [
            super::ScriptEntry::External { src: a, .. },
            super::ScriptEntry::External { src: b, .. },
        ] if a == "a.js" && b == "b.js"));
    }

    #[test]
    fn legacy_classic_scripts_are_excluded_from_the_module_capable_loader() {
        let dom = html::parse(r#"<body>
            <script noModule="" defer src="old.js"></script>
            <script nomodule="false">throw Error()</script>
            <script id="active" src="main.js"></script>
            <script nomodule type="module">void 0</script>
        </body>"#);
        let entries = JsRuntime::collect_script_entries(&dom);
        assert!(matches!(entries.as_slice(), [
            super::ScriptEntry::External { src, mode: super::ScriptMode::Blocking },
            super::ScriptEntry::Inline { mode: super::ScriptMode::Module, .. }
        ] if src == "main.js"));
        let mut runtime = JsRuntime::new();
        runtime.execute_indexed_sources(
            &dom, "https://example.test/",
            &[String::from("window.active = document.currentScript === document.querySelector('#active');")],
            super::ScriptExecutionLimits::default(), &[Some(0)],
        );
        assert!(runtime.engine.vm().get_global("window").get_property("active").to_boolean());
    }

    #[test]
    fn script_no_module_is_a_reflected_boolean() {
        let dom = html::parse(r#"<body><script nomodule="false"></script></body>"#);
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const s = document.querySelector('script');
            window.present = s.noModule === true;
            s.noModule = false;
            window.removed = !s.hasAttribute('nomodule') && s.noModule === false;
            const d = document.createElement('script');
            window.detected = 'noModule' in d && d.noModule === false;
            d.noModule = true;
            window.added = d.getAttribute('nomodule') === '' && d.noModule;
        "#)]);
        let window = runtime.engine.vm().get_global("window");
        for key in ["present", "removed", "detected", "added"] {
            assert!(window.get_property(key).to_boolean(), "{key}");
        }
    }

    #[test]
    fn current_script_tracks_the_fetched_node_and_resets_after_execution() {
        let dom = html::parse(r#"<html><body>
            <script type="application/json">{}</script>
            <script src="first.js"></script><script async id="second" src="/second.js"></script>
            <script type="module">void 0</script></body></html>"#);
        let mut runtime = JsRuntime::new();
        runtime.execute_indexed_sources(
            &dom,
            "https://example.test/a/page",
            &[String::from("window.activeScript = document.currentScript; window.absSrc = document.currentScript.src; window.same = document.currentScript === document.querySelector('#second');"),
              String::from("window.isModule = document.currentScript === null")],
            super::ScriptExecutionLimits::default(), &[Some(2), Some(1)]);
        let window = runtime.engine.vm().get_global("window");
        assert_eq!(window.get_property("absSrc").to_js_string(), "https://example.test/second.js");
        assert!(window.get_property("same").to_boolean());
        assert!(window.get_property("isModule").to_boolean());
        assert!(runtime.eval_with_dom("document.currentScript === null", &dom).to_boolean());
    }

    #[test]
    fn only_the_last_replacement_in_a_script_turn_is_visible() {
        let mut dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const title = document.createElement('span');
               title.appendChild(document.createTextNode('old'));
               title.textContent = 'new';
               const row = document.createElement('div');
               row.classList.add('line', 'active', 'old');
               row.classList.remove('old', 'missing');
               document.body.appendChild(row);
               row.replaceChildren(document.createTextNode('a'));
               row.replaceChildren(document.createTextNode('b'));
               row.replaceChildren(title);"#,
        )]);
        runtime.apply_mutations(&mut dom);
        let row = super::selector::find_first(&dom, "div.line.active").unwrap();
        assert_eq!(dom.text_content(row), "new");
        assert_eq!(dom.nodes[row].children.len(), 1);
        assert!(super::selector::find_first(&dom, "div.old").is_none());
    }

    #[test]
    fn stylesheet_events_target_the_original_link_and_skip_obsolete_tasks() {
        let mut dom = html::parse("<html><head></head><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"var hits = '';
               const link = document.createElement('link');
               link.setAttribute('rel','stylesheet');
               link.setAttribute('href','theme.css');
               link.addEventListener('load', function(e) {
                   if (e.target === link && this === link && !e.bubbles) hits += 'L';
               });
               link.onerror = () => hits += 'E';
               document.head.appendChild(link);"#,
        )]);
        runtime.apply_mutations(&mut dom);
        let id = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::Link)).unwrap();
        runtime.queue_stylesheet_event(id, "old.css", true);
        runtime.queue_stylesheet_event(id, "theme.css", true);
        runtime.queue_stylesheet_event(id, "theme.css", false);
        assert_eq!(runtime.eval_with_dom("hits", &dom).to_js_string(), "");
        runtime.tick(&dom, 1);
        assert_eq!(runtime.eval_with_dom("hits", &dom).to_js_string(), "LE");
    }

    #[test]
    fn discarded_document_releases_wrappers_and_unreachable_closures() {
        let dom = html::parse("<main></main>");
        for reset in [true, false] {
            let mut runtime = JsRuntime::new();
            runtime.own_document_realm();
            runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
                "const node = document.querySelector('main'); node.ref = node;",
            )]);
            let weak = |value| {
                let JsValue::Object(obj) = value else { panic!("expected an object") };
                alloc::rc::Rc::downgrade(&obj)
            };
            let node = weak(runtime.eval_with_dom("node", &dom));
            let orphan = weak(runtime.eval_with_dom(
                "(() => { const detached = {}; detached.render = () => detached; return detached; })()",
                &dom,
            ));
            assert!(node.upgrade().is_some() && orphan.upgrade().is_some());
            if reset {
                runtime.reset();
            } else {
                drop(runtime);
            }
            assert!(node.upgrade().is_none() && orphan.upgrade().is_none());
        }
    }

    #[test]
    fn script_created_element_keeps_identity_and_events_after_commit() {
        let mut dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            r#"const field = document.createElement('input');
               field.id = 'new-entry';
               field.customData = {hits:0};
               field.addEventListener('keydown', function(ev) {
                  if (ev.target === field && ev.key === 'Enter') this.customData.hits++;
               });
               document.body.appendChild(field);"#,
        )]);
        runtime.apply_mutations(&mut dom);
        let result = runtime.eval_with_dom(
            r#"const again = document.querySelector('#new-entry');
               again.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter'}));
               again === field && field.customData.hits === 1"#, &dom);
        assert!(result.to_boolean());
    }

    #[test]
    fn router_fragment_replace_preserves_the_document() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/a/?q=1",
            &[String::from(
                r#"location.replace('https://example.test/a/?q=1#/active');
                    globalThis.__route = location.hash + ' ' + document.URL;"#,
            )],
        );
        let window = runtime.engine.vm().get_global("window");
        assert_eq!(window.get_property("__route").to_js_string(),
                   "#/active https://example.test/a/?q=1#/active");
        assert!(runtime.pending_navigation_requests.is_empty());
    }

    #[test]
    fn router_changes_dispatch_hashchange_after_the_script() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://example.test/a/?q=1",
            &[String::from(
                r#"window.events = [];
                   window.onhashchange = e => window.events.push(e.newURL);
                   window.addEventListener("hashchange", e => window.events.push(e.oldURL));
                   location.hash = 'one';
                   location.hash = '#one';
                   location.href = '#two';
                   location.hash = '';
                   window.immediate = location.href + ':' + window.events.length;"#,
            )],
        );
        let window = runtime.engine.vm().get_global("window");
        assert_eq!(window.get_property("immediate").to_js_string(), "https://example.test/a/?q=1:0");
        assert_eq!(runtime.tick(&dom, 16), 3);
        assert_eq!(window.get_property("events").to_js_string(), concat!(
            "https://example.test/a/?q=1#one,https://example.test/a/?q=1,",
            "https://example.test/a/?q=1#two,https://example.test/a/?q=1#one,",
            "https://example.test/a/?q=1,https://example.test/a/?q=1#two"
        ));
        assert!(runtime.pending_navigation_requests.is_empty());
    }

    #[test]
    fn iframe_src_assignment_fires_load_and_keeps_frame_context() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://browserbench.org/Speedometer3.1/",
            &[String::from(
                r#"
                const frame = document.createElement('iframe');
                globalThis.__iframe_loaded = 0;
                globalThis.__iframe_listener_loaded = 0;
                globalThis.__iframe_event_ok = false;
                globalThis.__iframe_setattr_loaded = 0;
                globalThis.__iframe_srcdoc_loaded = 0;
                frame.addEventListener('load', (event) => {
                    globalThis.__iframe_listener_loaded++;
                    globalThis.__iframe_event_ok =
                        event.type === 'load' &&
                        event.target === frame &&
                        event.currentTarget === frame;
                });
                frame.onload = () => {
                    globalThis.__iframe_loaded = 1;
                    globalThis.__iframe_context_ok =
                        frame.contentDocument !== document &&
                        frame.contentWindow !== window &&
                        frame.contentWindow.document === frame.contentDocument &&
                        typeof frame.contentDocument.querySelector === 'function' &&
                        frame.contentWindow.Array.from([1, 2]).length === 2 &&
                        new frame.contentWindow.Map().size === 0 && !Object.keys(frame.contentWindow).includes('Array') &&
                        typeof frame.contentWindow.fetch === 'function' && frame.contentWindow.globalThis === frame.contentWindow &&
                        typeof frame.contentWindow.requestAnimationFrame === 'function';
                    const doc = frame.contentDocument;
                    globalThis.__iframe_query_ok =
                        doc.querySelector('.new-todo') === null &&
                        doc.querySelectorAll('.new-todo').length === 0 &&
                        doc.getElementById('unknown') === null &&
                        typeof frame.contentWindow.startTest === 'undefined';
                    const child = frame.contentDocument.createElement('section');
                    child.setAttribute('id', 'inside-frame');
                    child.setAttribute('class', 'todo active');
                    child.appendChild(frame.contentDocument.createTextNode('ready'));
                    frame.contentDocument.body.appendChild(child);
                    globalThis.__iframe_query_ok = globalThis.__iframe_query_ok &&
                        doc.querySelector('body > section.todo') === child &&
                        doc.querySelectorAll('.todo').length === 1 &&
                        doc.getElementById('inside-frame') === child;
                    globalThis.__iframe_first_child_ok =
                        frame.contentDocument.body.firstChild === child;
                    globalThis.__iframe_parent_ok =
                        child.parentNode === frame.contentDocument.body;
                    globalThis.__iframe_attr_ok =
                        child.getAttribute('class') === 'todo active' &&
                        child.hasAttribute('id');
                    globalThis.__iframe_matches_ok = child.matches('.todo');
                    globalThis.__iframe_closest_ok =
                        child.closest('section') === child;
                    globalThis.__iframe_style_ok =
                        frame.contentWindow.getComputedStyle(child) === child.style;
                    globalThis.__iframe_fragment_ok =
                        frame.contentDocument.createDocumentFragment().nodeType === 11;
                    globalThis.__iframe_dom_ops_ok =
                        globalThis.__iframe_first_child_ok &&
                        globalThis.__iframe_parent_ok &&
                        globalThis.__iframe_attr_ok &&
                        globalThis.__iframe_matches_ok &&
                        globalThis.__iframe_closest_ok &&
                        globalThis.__iframe_style_ok &&
                        globalThis.__iframe_fragment_ok;
                };
                document.body.appendChild(frame);
                frame.src = 'about:blank#local';
                globalThis.__iframe_src = frame.src;

                const frame2 = document.createElement('iframe');
                frame2.addEventListener('load', () => {
                    globalThis.__iframe_setattr_loaded = 1;
                    globalThis.__iframe_setattr_src = frame2.src;
                });
                document.body.appendChild(frame2);
                frame2.setAttribute('src', 'about:blank#attribute');

                const frame3 = document.createElement('iframe');
                frame3.addEventListener('load', () => {
                    const paragraph = frame3.contentDocument.querySelector('p');
                    globalThis.__iframe_srcdoc_loaded =
                        paragraph && paragraph.firstChild.data === 'inline' ? 1 : 0;
                    globalThis.__iframe_srcdoc = frame3.srcdoc;
                });
                document.body.appendChild(frame3);
                frame3.srcdoc = '<p>inline</p>';
                "#,
            )],
        );

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        assert_eq!(runtime.tick(&dom, 0), 3);
        let window = runtime.engine.vm().get_global("window");
        assert_eq!(window.get_property("__iframe_loaded").to_number() as i32, 1);
        assert_eq!(
            window.get_property("__iframe_listener_loaded").to_number() as i32,
            1
        );
        assert!(matches!(
            window.get_property("__iframe_event_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_context_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_query_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_first_child_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_parent_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_attr_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_matches_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_closest_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_style_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_fragment_ok"),
            JsValue::Bool(true)
        ));
        assert!(matches!(
            window.get_property("__iframe_dom_ops_ok"),
            JsValue::Bool(true)
        ));
        assert_eq!(
            window.get_property("__iframe_src").to_js_string(),
            "about:blank#local"
        );
        assert_eq!(
            window.get_property("__iframe_setattr_loaded").to_number() as i32,
            1
        );
        assert_eq!(
            window.get_property("__iframe_setattr_src").to_js_string(),
            "about:blank#attribute"
        );
        assert_eq!(
            window.get_property("__iframe_srcdoc_loaded").to_number() as i32,
            1
        );
        assert_eq!(
            window.get_property("__iframe_srcdoc").to_js_string(),
            "<p>inline</p>"
        );
    }

    #[test]
    fn local_iframe_runner_dispatches_events_and_records_raf_callbacks() {
        let dom = html::parse("<html><body></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &dom,
            "https://browserbench.org/Speedometer3.1/",
            &[String::from(
                r#"
                const params = {
                    measurementMethod: 'raf',
                    viewport: { width: 800, height: 600 },
                    waitBeforeSync: 0,
                    warmupBeforeSync: 0
                };

                class BenchmarkTestStep {
                    constructor(name, run) {
                        this.name = name;
                        this.run = run;
                    }
                }

                class Page {
                    constructor(frame) {
                        this._frame = frame;
                    }
                    async waitForElement(selector) {
                        return new Promise((resolve) => {
                            const resolveIfReady = () => {
                                const element = this.querySelector(selector);
                                window.requestAnimationFrame(element ? () => resolve(element) : resolveIfReady);
                            };
                            resolveIfReady();
                        });
                    }
                    querySelector(selector) {
                        const element = this._frame.contentDocument.querySelector(selector);
                        return element === null ? null : this._wrapElement(element);
                    }
                    call(functionName) {
                        this._frame.contentWindow[functionName]();
                        return null;
                    }
                    callAsync(functionName) {
                        setTimeout(() => {
                            this._frame.contentWindow[functionName]();
                        }, 0);
                    }
                    callToGetElement(functionName) {
                        return this._wrapElement(this._frame.contentWindow[functionName]());
                    }
                    _wrapElement(element) {
                        return new PageElement(element);
                    }
                }

                class PageElement {
                    #node;
                    constructor(node) {
                        this.#node = node;
                    }
                    dispatchKeyEvent(type, keyCode, key, options) {
                        let eventOptions = { bubbles: true, cancelable: true, keyCode, which: keyCode, key };
                        if (options !== undefined)
                            eventOptions = Object.assign(eventOptions, options);
                        const event = new KeyboardEvent(type, eventOptions);
                        this.#node.dispatchEvent(event);
                    }
                    dispatchMouseEvent(type, offsetX, offsetY, options) {
                        const boundingRect = this.#node.getBoundingClientRect();
                        const clientX = offsetX + boundingRect.x;
                        const clientY = offsetY + boundingRect.y;
                        const contentWindow = this.#node.ownerDocument.defaultView;
                        const screenX = clientX + contentWindow.screenX;
                        const screenY = clientY + contentWindow.screenY;
                        let eventOptions = { bubbles: true, cancelable: true, clientX, clientY, screenX, screenY };
                        if (options !== undefined)
                            eventOptions = Object.assign(eventOptions, options);
                        const event = new contentWindow.MouseEvent(type, eventOptions);
                        this.#node.dispatchEvent(event);
                    }
                }

                class TestInvoker {
                    constructor(syncCallback, asyncCallback, reportCallback) {
                        this._syncCallback = syncCallback;
                        this._asyncCallback = asyncCallback;
                        this._reportCallback = reportCallback;
                    }
                }

                class RAFTestInvoker extends TestInvoker {
                    start() {
                        return new Promise((resolve) => {
                            requestAnimationFrame(() => this._syncCallback());
                            requestAnimationFrame(() => {
                                setTimeout(() => {
                                    this._asyncCallback();
                                    setTimeout(async () => {
                                        await this._reportCallback();
                                        resolve();
                                    }, 0);
                                }, 0);
                            });
                        });
                    }
                }

                class BenchmarkRunner {
                    constructor(suites, client) {
                        this._suites = suites;
                        this._client = client;
                        this._frame = null;
                        this._page = null;
                        this._metrics = null;
                        this._measuredValues = null;
                    }
                    async runMultipleIterations() {
                        try {
                            await this._runAllSuites();
                        } catch (error) {
                            globalThis.__speedometer_error = error && (error.message || String(error));
                            return;
                        }
                        if (this._client?.didFinishLastIteration)
                            await this._client.didFinishLastIteration(this._metrics);
                    }
                    async _runAllSuites() {
                        this._measuredValues = { tests: {}, total: 0, mean: NaN, geomean: NaN, score: NaN };
                        this._removeFrame();
                        await this._appendFrame();
                        this._page = new Page(this._frame);
                        for (const suite of this._suites)
                            await this._runSuite(suite);
                        await this._finishRunAllSuites();
                    }
                    async _appendFrame() {
                        const frame = document.createElement('iframe');
                        const style = frame.style;
                        style.width = `${params.viewport.width}px`;
                        style.height = `${params.viewport.height}px`;
                        style.border = '0px none';
                        frame.className = 'test-runner';
                        document.body.insertBefore(frame, document.body.firstChild);
                        this._frame = frame;
                        return frame;
                    }
                    _removeFrame() {
                        if (this._frame) {
                            this._frame.parentNode.removeChild(this._frame);
                            this._frame = null;
                            globalThis.__speedometer_frame_removed = 1;
                        }
                    }
                    async _finishRunAllSuites() {
                        this._removeFrame();
                        await this._finalize();
                    }
                    async _runSuite(suite) {
                        await this._prepareSuite(suite);
                        for (const test of suite.tests)
                            await this._runTestAndRecordResults(suite, test);
                    }
                    async _prepareSuite(suite) {
                        return new Promise((resolve) => {
                            const frame = this._page._frame;
                            frame.onload = async () => {
                                await suite.prepare(this._page);
                                resolve();
                            };
                            // The test owns its local page and handlers. The
                            // engine must not supply app-specific functions.
                            frame.srcdoc = '<section id="app-is-ready"><canvas></canvas></section>';
                            const w = frame.contentWindow;
                            const section = w.document.querySelector('section');
                            const canvas = section.querySelector('canvas');
                            w.startTest = () => {
                                globalThis.__keys = 0;
                                globalThis.__moves = 0;
                                section.addEventListener('keydown', () => ++globalThis.__keys);
                                section.addEventListener('mousemove', () => ++globalThis.__moves);
                            };
                            w.serviceRAF = () => { canvas.value = globalThis.__keys; };
                            w.openCharts = () => { section.className = 'open'; };
                            w.getChartPane = () => section;
                            w.getChartCanvas = () => canvas;
                        });
                    }
                    async _runTestAndRecordResults(suite, test) {
                        if (this._client?.willRunTest)
                            await this._client.willRunTest(suite, test);
                        let syncTime = 0;
                        let asyncTime = 0;
                        let asyncStartTime = 0;
                        const runSync = () => {
                            const syncStartTime = performance.now();
                            test.run(this._page);
                            syncTime = performance.now() - syncStartTime;
                            asyncStartTime = performance.now();
                        };
                        const measureAsync = () => {
                            const height = this._frame.contentDocument.body.getBoundingClientRect().height;
                            asyncTime = performance.now() - asyncStartTime;
                            this._frame.contentWindow._unusedHeightValue = height;
                        };
                        const report = () => this._recordTestResults(suite, test, syncTime, asyncTime);
                        return new RAFTestInvoker(runSync, measureAsync, report).start();
                    }
                    async _recordTestResults(suite, test, syncTime, asyncTime) {
                        const suiteResults = this._measuredValues.tests[suite.name] || { tests: {}, total: 0 };
                        const total = syncTime + asyncTime;
                        this._measuredValues.tests[suite.name] = suiteResults;
                        suiteResults.tests[test.name] = { tests: { Sync: syncTime, Async: asyncTime }, total };
                        suiteResults.total += total;
                        if (this._client?.didRunTest)
                            await this._client.didRunTest(suite, test);
                    }
                    async _finalize() {
                        const values = [];
                        let product = 1;
                        for (const suiteName in this._measuredValues.tests) {
                            const suiteTotal = this._measuredValues.tests[suiteName].total;
                            product *= suiteTotal;
                            values.push(suiteTotal);
                        }
                        const total = values.reduce((a, b) => a + b);
                        const geomean = Math.pow(product, 1 / values.length);
                        this._measuredValues.total = total;
                        this._measuredValues.mean = total / values.length;
                        this._measuredValues.geomean = geomean;
                        this._measuredValues.score = 1000 / geomean;
                        if (this._client?.didRunSuites)
                            await this._client.didRunSuites(this._measuredValues);
                    }
                }

                const suite = {
                    name: 'Perf-Dashboard',
                    async prepare(page) {
                        await page.waitForElement('#app-is-ready');
                        page.call('startTest');
                        page.callAsync('serviceRAF');
                        await new Promise((resolve) => setTimeout(resolve, 1));
                    },
                    tests: [
                        new BenchmarkTestStep('Render', (page) => {
                            page.call('openCharts');
                            page.call('serviceRAF');
                        }),
                        new BenchmarkTestStep('SelectingPoints', (page) => {
                            const chartPane = page.callToGetElement('getChartPane');
                            for (let i = 0; i < 20; ++i) {
                                chartPane.dispatchKeyEvent('keydown', 39, 'ArrowRight');
                                page.call('serviceRAF');
                            }
                        }),
                        new BenchmarkTestStep('SelectingRange', (page) => {
                            const canvas = page.callToGetElement('getChartCanvas');
                            const startingX = 200;
                            const startingY = 200;
                            const endingX = 600;
                            const endingY = 400;
                            canvas.dispatchMouseEvent('mousedown', startingX, startingY);
                            page.call('serviceRAF');
                            for (let i = 1; i <= 4; ++i) {
                                canvas.dispatchMouseEvent('mousemove', startingX + ((endingX - startingX) * i) / 4, startingY + ((endingY - startingY) * i) / 4);
                                page.call('serviceRAF');
                            }
                            canvas.dispatchMouseEvent('mouseup', endingX, endingY);
                            page.call('serviceRAF');
                        }),
                    ],
                };

                const client = {
                    async willRunTest() {
                        globalThis.__speedometer_will = (globalThis.__speedometer_will || 0) + 1;
                    },
                    async didRunTest() {
                        globalThis.__speedometer_did = (globalThis.__speedometer_did || 0) + 1;
                    },
                    async didRunSuites(values) {
                        globalThis.__speedometer_score = values.score;
                        globalThis.__speedometer_done = 1;
                    },
                    async didFinishLastIteration() {
                        globalThis.__speedometer_finished = 1;
                    }
                };

                globalThis.__speedometer_error = '';
                globalThis.__speedometer_done = 0;
                globalThis.__speedometer_finished = 0;
                globalThis.__speedometer_frame_removed = 0;
                new BenchmarkRunner([suite], client).runMultipleIterations().then(() => {
                    globalThis.__speedometer_resolved = 1;
                }, (error) => {
                    globalThis.__speedometer_error = error && (error.message || String(error));
                });
                "#,
            )],
        );

        assert!(
            runtime.engine.vm().last_exception.is_none(),
            "unexpected JS exception: {:?}",
            runtime.engine.vm().last_exception
        );
        for _ in 0..80 {
            if !runtime.has_pending_js_work() {
                break;
            }
            runtime.tick(&dom, 50);
        }
        assert!(
            !runtime.has_pending_js_work(),
            "speedometer mini-run left JS work pending"
        );

        let window = runtime.engine.vm().get_global("window");
        assert_eq!(
            window.get_property("__speedometer_error").to_js_string(),
            "",
            "speedometer mini-run threw an error"
        );
        assert_eq!(window.get_property("__keys").to_number() as i32, 20);
        assert_eq!(window.get_property("__moves").to_number() as i32, 4);
        assert_eq!(
            window.get_property("__speedometer_will").to_number() as i32,
            3
        );
        assert_eq!(
            window.get_property("__speedometer_did").to_number() as i32,
            3
        );
        assert!(matches!(
            window.get_property("__speedometer_frame_removed"),
            JsValue::Number(1.0)
        ));
        assert!(matches!(
            window.get_property("__speedometer_done"),
            JsValue::Number(1.0)
        ));
        assert!(matches!(
            window.get_property("__speedometer_finished"),
            JsValue::Number(1.0)
        ));
        assert!(matches!(
            window.get_property("__speedometer_resolved"),
            JsValue::Number(1.0)
        ));
        assert!(
            window
                .get_property("__speedometer_score")
                .to_number()
                .is_finite(),
            "score callback should receive a finite score"
        );
    }
}

/// Helper: read all [name, value] pairs from FormData's __entries.
fn formdata_read_entries(vm: &Vm) -> Vec<(String, String)> {
    let this = vm.current_this.clone();
    if let JsValue::Object(ref obj_rc) = this {
        if let Some(prop) = obj_rc.borrow().properties.get("__entries") {
            if let JsValue::Array(ref arr_rc) = prop.value {
                let arr = arr_rc.borrow();
                let mut entries = Vec::new();
                for i in 0..arr.length {
                    if let Some(elem) = arr.elements.get(&i) {
                        if let JsValue::Array(ref pair_rc) = elem {
                            let pair = pair_rc.borrow();
                            let name = pair
                                .elements
                                .get(&0)
                                .map(|v| v.to_js_string())
                                .unwrap_or_default();
                            let value = pair
                                .elements
                                .get(&1)
                                .map(|v| v.to_js_string())
                                .unwrap_or_default();
                            entries.push((name, value));
                        }
                    }
                }
                return entries;
            }
        }
    }
    Vec::new()
}

/// Helper: write entries back to FormData's __entries.
fn formdata_write_entries(vm: &Vm, entries: &[(String, String)]) {
    let this = vm.current_this.clone();
    if let JsValue::Object(ref obj_rc) = this {
        let pairs: Vec<JsValue> = entries
            .iter()
            .map(|(n, v)| {
                JsValue::new_array(alloc::vec![
                    JsValue::String(n.clone().into()),
                    JsValue::String(v.clone().into()),
                ])
            })
            .collect();
        obj_rc
            .borrow_mut()
            .set(String::from("__entries"), JsValue::new_array(pairs));
    }
}

fn formdata_append(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let value = arg_string(vm, args, 1);
    let mut entries = formdata_read_entries(vm);
    entries.push((name, value));
    formdata_write_entries(vm, &entries);
    JsValue::Undefined
}

fn formdata_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let value = arg_string(vm, args, 1);
    let mut entries = formdata_read_entries(vm);
    let mut replacement = Some(value);
    entries.retain_mut(|(key, current)| {
        if key != &name {
            return true;
        }
        let Some(value) = replacement.take() else {
            return false;
        };
        *current = value;
        true
    });
    if let Some(value) = replacement {
        entries.push((name, value));
    }
    formdata_write_entries(vm, &entries);
    JsValue::Undefined
}

fn formdata_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let entries = formdata_read_entries(vm);
    for (n, v) in &entries {
        if n == &name {
            return JsValue::String(v.clone().into());
        }
    }
    JsValue::Null
}

fn formdata_get_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let entries = formdata_read_entries(vm);
    let vals: Vec<JsValue> = entries
        .iter()
        .filter(|(n, _)| n == &name)
        .map(|(_, v)| JsValue::String(v.clone().into()))
        .collect();
    JsValue::new_array(vals)
}

fn formdata_has(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let entries = formdata_read_entries(vm);
    JsValue::Bool(entries.iter().any(|(n, _)| n == &name))
}

fn formdata_delete(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let mut entries = formdata_read_entries(vm);
    entries.retain(|(n, _)| n != &name);
    formdata_write_entries(vm, &entries);
    JsValue::Undefined
}

// Web IDL pair iterators read the current entry list on every step.
// A snapshot would lose appends and keep deleted values alive.
fn formdata_iterator(vm: &Vm, kind: &str) -> JsValue {
    let mut iter = JsObject::with_tag("FormData Iterator");
    iter.prototype = Some(vm.iterator_proto.clone());
    iter.set_hidden("__form".into(), vm.current_this.clone());
    iter.set_hidden("__index".into(), JsValue::Number(0.0));
    iter.set_hidden("__kind".into(), JsValue::String(kind.into()));
    iter.set_hidden("next".into(), native_fn("next", formdata_next));
    JsValue::Object(Rc::new(RefCell::new(iter)))
}

fn formdata_next(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let iter = &vm.current_this;
    if !matches!(iter, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("FormData Iterator")) {
        let error = vm.make_type_error("Invalid FormData iterator receiver");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let index = iter.get_property("__index").to_number() as usize;
    let entries = iter.get_property("__form").get_property("__entries");
    let pair = match entries {
        JsValue::Array(list) => list.borrow().get(index),
        _ => JsValue::Undefined,
    };
    let result = JsValue::new_object();
    if let JsValue::Array(pair) = pair {
        let pair = pair.borrow();
        let value = match iter.get_property("__kind").to_js_string().as_str() {
            "keys" => pair.get(0),
            "values" => pair.get(1),
            _ => JsValue::new_array(alloc::vec![pair.get(0), pair.get(1)]),
        };
        iter.set_hidden_property("__index".into(), JsValue::Number(index as f64 + 1.0));
        result.set_property("value".into(), value);
        result.set_property("done".into(), JsValue::Bool(false));
    } else {
        iter.set_hidden_property("__form".into(), JsValue::Undefined);
        result.set_property("value".into(), JsValue::Undefined);
        result.set_property("done".into(), JsValue::Bool(true));
    }
    result
}

fn formdata_entries(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    formdata_iterator(vm, "entries")
}

fn formdata_keys(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    formdata_iterator(vm, "keys")
}

fn formdata_values(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    formdata_iterator(vm, "values")
}

fn formdata_foreach(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let (form, entries) = (vm.current_this.clone(), formdata_read_entries(vm));
    each_pair(vm, entries, &callback, args.get(1), &form)
}

// ═══════════════════════════════════════════════════════════
// Native timer functions
// ═══════════════════════════════════════════════════════════

fn native_set_timeout(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let delay = args
        .get(1)
        .map(|v| v.to_number().max(0.0) as u64)
        .unwrap_or(0);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
            eprintln!("[js-dom-debug] setTimeout id={} delay={}", id, delay);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: args.iter().skip(2).cloned().collect(),
                delay_ms: delay,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

fn native_set_interval(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let delay = args
        .get(1)
        .map(|v| v.to_number().max(1.0) as u64)
        .unwrap_or(10);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
            eprintln!("[js-dom-debug] setInterval id={} delay={}", id, delay);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: args.iter().skip(2).cloned().collect(),
                delay_ms: delay,
                repeat: true,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

fn native_set_immediate(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
            eprintln!("[js-dom-debug] setImmediate id={}", id);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: args.iter().skip(1).cloned().collect(),
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

fn native_clear_timeout(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = args.first().map(|v| v.to_number() as u32).unwrap_or(0);
    if let Some(bridge) = get_bridge(vm) {
        bridge.timers.retain(|t| t.id != id);
        if id > 0 && id < bridge.next_timer_id && !bridge.cancelled_timers.contains(&id) {
            bridge.cancelled_timers.push(id);
        }
    }
    JsValue::Undefined
}

fn native_clear_interval(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    native_clear_timeout(vm, args)
}

fn native_request_animation_frame(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Treat as a ~16ms setTimeout (60fps) with DOMHighResTimeStamp callback.
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if std::env::var_os("SURF_DEBUG_TIMERS").is_some() {
            eprintln!("[js-dom-debug] requestAnimationFrame id={}", id);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: Vec::new(),
                delay_ms: 16,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::AnimationFrame,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

// ═══════════════════════════════════════════════════════════
// Animation / transition interpolation
// ═══════════════════════════════════════════════════════════

/// Interpolate a complete keyframe set at time `t` (0–1000 fixed-point).
fn interpolate_keyframe(kf: &KeyframeSet, t: i32) -> Vec<crate::css::Declaration> {
    if kf.stops.is_empty() {
        return Vec::new();
    }

    // Keep per-mille precision. Rounding to whole percentages visibly
    // stutters on long animations, especially for pixel translations.
    let next = kf.stops.partition_point(|stop| stop.offset * 10 < t);
    if next == 0 || next == kf.stops.len() {
        return kf.stops[next.min(kf.stops.len() - 1)].declarations.clone();
    }
    let prev = &kf.stops[next - 1];
    let next = &kf.stops[next];
    if next.offset * 10 == t {
        return next.declarations.clone();
    }
    let span = ((next.offset - prev.offset) * 10).max(1);
    let seg_t = ((t - prev.offset * 10) * 1000 / span).clamp(0, 1000);

    let mut result = Vec::new();
    for next_decl in &next.declarations {
        let from_decl = prev.declarations.iter().find(|d| {
            core::mem::discriminant(&d.property) == core::mem::discriminant(&next_decl.property)
        });
        if let Some(blended) = interpolate_decl(from_decl, next_decl, seg_t) {
            result.push(blended);
        }
    }
    result
}

/// Interpolate one declaration from `from` to `to` at `t` (0–1000).
fn interpolate_decl(
    from: Option<&crate::css::Declaration>,
    to: &crate::css::Declaration,
    t: i32,
) -> Option<crate::css::Declaration> {
    use crate::css::CssValue;

    let from_val = from.map(|d| &d.value);
    let blended = match (&from_val, &to.value) {
        (Some(CssValue::Keyword(a)), CssValue::Keyword(b))
            if matches!(to.property, Property::Transform) =>
        {
            interpolate_transform_value(a, b, t).map(CssValue::Keyword)?
        }
        (Some(CssValue::Number(a)), CssValue::Number(b)) => CssValue::Number(lerp_i32(*a, *b, t)),
        (Some(CssValue::Length(a, ua)), CssValue::Length(b, ub)) if ua == ub => {
            CssValue::Length(lerp_i32(*a, *b, t), *ub)
        }
        (Some(CssValue::Percentage(a)), CssValue::Percentage(b)) => {
            CssValue::Percentage(lerp_i32(*a, *b, t))
        }
        (Some(CssValue::Color(a)), CssValue::Color(b)) => CssValue::Color(lerp_color(*a, *b, t)),
        _ => {
            if t >= 1000 {
                to.value.clone()
            } else if let Some(f) = from_val {
                f.clone()
            } else {
                to.value.clone()
            }
        }
    };

    Some(crate::css::Declaration {
        property: to.property.clone(),
        value: blended,
        important: to.important,
    })
}

/// Linear interpolation for i32 fixed-point values.
#[inline]
fn lerp_i32(a: i32, b: i32, t: i32) -> i32 {
    (i64::from(a) + (i64::from(b) - i64::from(a)) * i64::from(t) / 1000) as i32
}

/// Per-channel linear interpolation for packed ARGB colors.
fn lerp_color(a: u32, b: u32, t: i32) -> u32 {
    let la = [
        (a >> 24) & 0xFF,
        (a >> 16) & 0xFF,
        (a >> 8) & 0xFF,
        a & 0xFF,
    ];
    let lb = [
        (b >> 24) & 0xFF,
        (b >> 16) & 0xFF,
        (b >> 8) & 0xFF,
        b & 0xFF,
    ];
    let mut out = 0u32;
    for i in 0..4 {
        let v = lerp_i32(la[i] as i32 * 100, lb[i] as i32 * 100, t) / 100;
        out = (out << 8) | (v.clamp(0, 255) as u32);
    }
    out
}

#[derive(Clone, Copy)]
struct TransformParts {
    tx: i32,
    ty: i32,
    tx_pct: i32,
    ty_pct: i32,
    sx: i32,
    sy: i32,
    rotate: i32,
}

impl TransformParts {
    fn identity() -> Self {
        Self {
            tx: 0,
            ty: 0,
            tx_pct: 0,
            ty_pct: 0,
            sx: 1000,
            sy: 1000,
            rotate: 0,
        }
    }
}

fn interpolate_transform_value(from: &str, to: &str, t: i32) -> Option<String> {
    let a = parse_transform_parts(from)?;
    let b = parse_transform_parts(to)?;
    let tx = lerp_i32(a.tx, b.tx, t);
    let ty = lerp_i32(a.ty, b.ty, t);
    let tx_pct = lerp_i32(a.tx_pct, b.tx_pct, t);
    let ty_pct = lerp_i32(a.ty_pct, b.ty_pct, t);
    let sx = lerp_i32(a.sx, b.sx, t).max(1);
    let sy = lerp_i32(a.sy, b.sy, t).max(1);
    let rotate = lerp_i32(a.rotate, b.rotate, t);
    Some(format!(
        "translate({}px, {}px) translate({}%, {}%) scale({}, {}) rotate({}deg)",
        tx / 100,
        ty / 100,
        tx_pct / 100,
        ty_pct / 100,
        sx as f32 / 1000.0,
        sy as f32 / 1000.0,
        rotate as f32 / 100.0
    ))
}

/// Whether a transform leaves its element where it is.
pub(crate) fn is_transform(text: &str) -> bool {
    parse_transform_parts(text).is_some()
}

pub(crate) fn stays_in_place(transform: &str) -> bool {
    parse_transform_parts(transform).is_some_and(|parts| {
        (parts.tx, parts.ty, parts.tx_pct, parts.ty_pct) == (0, 0, 0, 0)
            && parts.sx.abs() <= 2000 && parts.sy.abs() <= 2000
    })
}

fn parse_transform_parts(s: &str) -> Option<TransformParts> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return Some(TransformParts::identity());
    }

    let mut out = TransformParts::identity();
    let mut pos = 0usize;
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }

        let name_start = pos;
        while pos < bytes.len() && bytes[pos] != b'(' && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let name = core::str::from_utf8(&bytes[name_start..pos]).ok()?;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() || bytes[pos] != b'(' {
            return None;
        }
        pos += 1;
        let args_start = pos;
        let mut depth = 1u32;
        while pos < bytes.len() && depth > 0 {
            match bytes[pos] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            pos += 1;
        }
        if depth != 0 {
            return None;
        }
        let args = core::str::from_utf8(&bytes[args_start..pos.saturating_sub(1)]).ok()?;
        let parts: Vec<&str> = if args.contains(',') {
            args.split(',').map(str::trim).collect()
        } else {
            args.split_whitespace().collect()
        };
        match name.to_ascii_lowercase().as_str() {
            "translate" | "translate3d" => {
                if let Some(x) = parts.first() {
                    let (px, pct) = parse_transform_length_component(x)?;
                    out.tx += px;
                    out.tx_pct += pct;
                }
                if let Some(y) = parts.get(1) {
                    let (px, pct) = parse_transform_length_component(y)?;
                    out.ty += px;
                    out.ty_pct += pct;
                }
            }
            "translatex" => {
                let (px, pct) =
                    parse_transform_length_component(parts.first().copied().unwrap_or("0"))?;
                out.tx += px;
                out.tx_pct += pct;
            }
            "translatey" => {
                let (px, pct) =
                    parse_transform_length_component(parts.first().copied().unwrap_or("0"))?;
                out.ty += px;
                out.ty_pct += pct;
            }
            "scale" => {
                let sx = parse_scale_component(parts.first().copied().unwrap_or("1"))?;
                let sy = if let Some(v) = parts.get(1) {
                    parse_scale_component(v)?
                } else {
                    sx
                };
                out.sx = out.sx * sx / 1000;
                out.sy = out.sy * sy / 1000;
            }
            "scalex" => {
                out.sx =
                    out.sx * parse_scale_component(parts.first().copied().unwrap_or("1"))? / 1000
            }
            "scaley" => {
                out.sy =
                    out.sy * parse_scale_component(parts.first().copied().unwrap_or("1"))? / 1000
            }
            "rotate" | "rotatez" => {
                out.rotate += parse_angle_component(parts.first().copied().unwrap_or("0"))?;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn parse_transform_length_component(s: &str) -> Option<(i32, i32)> {
    let s = s.trim();
    if s == "0" || s == "+0" || s == "-0" {
        return Some((0, 0));
    }
    if let Some(v) = s.strip_suffix('%') {
        return Some((0, (v.trim().parse::<f32>().ok()? * 100.0) as i32));
    }
    let number = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix("rem"))
        .or_else(|| s.strip_suffix("em"))
        .unwrap_or(s)
        .trim()
        .parse::<f32>()
        .ok()?;
    Some(((number * 100.0) as i32, 0))
}

fn parse_scale_component(s: &str) -> Option<i32> {
    Some((s.trim().parse::<f32>().ok()? * 1000.0) as i32)
}

fn parse_angle_component(s: &str) -> Option<i32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("deg") {
        Some((v.trim().parse::<f32>().ok()? * 100.0) as i32)
    } else if let Some(v) = s.strip_suffix("turn") {
        Some((v.trim().parse::<f32>().ok()? * 36000.0) as i32)
    } else if let Some(v) = s.strip_suffix("rad") {
        Some((v.trim().parse::<f32>().ok()? * 18000.0 / core::f32::consts::PI) as i32)
    } else {
        Some((s.parse::<f32>().ok()? * 100.0) as i32)
    }
}

// ═══════════════════════════════════════════════════════════
// CSS Transition helpers
// ═══════════════════════════════════════════════════════════

use crate::css::{CssValue, Property, Unit};

/// Properties that are commonly animatable via CSS transitions.
/// When `transition-property: all` is used, we check these.
const ANIMATABLE_PROPERTIES: &[Property] = &[
    Property::Opacity,
    Property::Color,
    Property::BackgroundColor,
    Property::BorderColor,
    Property::Width,
    Property::Height,
    Property::MaxWidth,
    Property::MaxHeight,
    Property::MinWidth,
    Property::MinHeight,
    Property::MarginTop,
    Property::MarginRight,
    Property::MarginBottom,
    Property::MarginLeft,
    Property::PaddingTop,
    Property::PaddingRight,
    Property::PaddingBottom,
    Property::PaddingLeft,
    Property::BorderWidth,
    Property::BorderRadius,
    Property::FontSize,
    Property::LineHeight,
    Property::Top,
    Property::Right,
    Property::Bottom,
    Property::Left,
    Property::FlexGrow,
    Property::FlexShrink,
    Property::LetterSpacing,
    Property::WordSpacing,
    Property::TextIndent,
    Property::RowGap,
    Property::ColumnGap,
    Property::Order,
    Property::ZIndex,
    Property::Transform,
];

/// A size that depends on its container, as hundredths of px and percent.
fn relative_size((px, percent): (i32, i32)) -> CssValue {
    if px == 0 { CssValue::Percentage(percent) } else { CssValue::Calc(px, percent) }
}

/// Extract a `Declaration` from a `ComputedStyle` for a given `Property`.
///
/// Returns `None` for properties we don't track / can't interpolate.
fn computed_style_to_decl(
    s: &crate::style::ComputedStyle,
    prop: &Property,
) -> Option<crate::css::Declaration> {
    let value = match prop {
        Property::Opacity => CssValue::Number((s.opacity * 100 + 127) / 255),
        Property::Color => CssValue::Color(s.color),
        Property::BackgroundColor => CssValue::Color(s.background_color),
        Property::BorderColor => CssValue::Color(s.border_color),
        Property::Width => match s.width {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Height => match s.height {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::MaxWidth => match s.max_width {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::MaxHeight => match (s.max_height, s.mixed.max_height_calc) {
            (Some(v), _) => CssValue::Length(v * 100, Unit::Px),
            (None, Some(calc)) => relative_size(calc),
            (None, None) => return None,
        },
        Property::MinWidth => CssValue::Length(s.min_width * 100, Unit::Px),
        Property::MinHeight => match s.mixed.min_height_calc {
            Some(calc) => relative_size(calc),
            None => CssValue::Length(s.min_height * 100, Unit::Px),
        },
        Property::MarginTop => CssValue::Length(s.margin_top * 100, Unit::Px),
        Property::MarginRight => CssValue::Length(s.margin_right * 100, Unit::Px),
        Property::MarginBottom => CssValue::Length(s.margin_bottom * 100, Unit::Px),
        Property::MarginLeft => CssValue::Length(s.margin_left * 100, Unit::Px),
        Property::PaddingTop => CssValue::Length(s.padding_top * 100, Unit::Px),
        Property::PaddingRight => CssValue::Length(s.padding_right * 100, Unit::Px),
        Property::PaddingBottom => CssValue::Length(s.padding_bottom * 100, Unit::Px),
        Property::PaddingLeft => CssValue::Length(s.padding_left * 100, Unit::Px),
        Property::BorderWidth => CssValue::Length(s.border_width * 100, Unit::Px),
        Property::BorderRadius => CssValue::Length(s.border_radius * 100, Unit::Px),
        Property::FontSize => CssValue::Length(s.font_size.in_hundredths(), Unit::Px),
        Property::LineHeight => CssValue::Length(s.line_height * 100, Unit::Px),
        Property::Top => match s.top {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Right => match s.right_offset {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Bottom => match s.bottom_offset {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Left => match s.left_offset {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::FlexGrow => CssValue::Number(s.flex_grow),
        Property::FlexShrink => CssValue::Number(s.flex_shrink),
        Property::LetterSpacing => CssValue::Length(s.letter_spacing, Unit::Px),
        Property::WordSpacing => CssValue::Length(s.word_spacing * 100, Unit::Px),
        Property::TextIndent => CssValue::Length(s.text_indent * 100, Unit::Px),
        Property::RowGap => CssValue::Length(s.row_gap * 100, Unit::Px),
        Property::ColumnGap => CssValue::Length(s.column_gap * 100, Unit::Px),
        Property::Order => CssValue::Number(s.order),
        Property::ZIndex => CssValue::Number(s.z_index),
        Property::Transform => CssValue::Keyword(format!(
            "translate({}px, {}px) translate({}%, {}%) scale({}, {}) rotate({}deg)",
            s.effects.transform_tx,
            s.effects.transform_ty,
            s.effects.transform_tx_pct / 100,
            s.effects.transform_ty_pct / 100,
            s.effects.transform_sx as f32 / 1000.0,
            s.effects.transform_sy as f32 / 1000.0,
            s.effects.transform_rotate as f32 / 100.0
        )),
        _ => return None,
    };
    Some(crate::css::Declaration {
        property: prop.clone(),
        value,
        important: false,
    })
}

fn push_console_message(console: &mut Vec<String>, msg: String) {
    if console.len() >= MAX_CONSOLE_MESSAGES {
        let overflow = console.len() + 1 - MAX_CONSOLE_MESSAGES;
        console.drain(0..overflow);
    }
    console.push(msg);
}

pub(super) fn push_pending_timer(queue: &mut Vec<PendingTimer>, timer: PendingTimer) {
    if queue.len() >= MAX_PENDING_TIMERS {
        let overflow = queue.len() + 1 - MAX_PENDING_TIMERS;
        queue.drain(0..overflow);
    }
    queue.push(timer);
}

fn extend_pending_timers(queue: &mut Vec<PendingTimer>, timers: Vec<PendingTimer>) {
    if timers.is_empty() {
        return;
    }
    let incoming_len = timers.len();
    if incoming_len >= MAX_PENDING_TIMERS {
        queue.clear();
        queue.extend(timers.into_iter().skip(incoming_len - MAX_PENDING_TIMERS));
        return;
    }
    if queue.len() + incoming_len > MAX_PENDING_TIMERS {
        let overflow = queue.len() + incoming_len - MAX_PENDING_TIMERS;
        queue.drain(0..overflow);
    }
    queue.extend(timers);
}

#[test]
fn template_constructor_can_return_an_existing_node() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<head></head><body></body>");
    page.execute_js(&[String::from(r#"
        let selected;
        class Base { constructor() { return selected; } }
        class Layer extends Base {
            constructor() {
                super();
                this.meta = {name: this.id};
            }
            get info() { return this.meta.name; }
        }
        class Forward extends Layer {}
        class Template extends Forward {
            constructor(...args) { super(...args); this.ready = true; }
        }
        Object.setPrototypeOf(Base.prototype, HTMLTemplateElement.prototype);
        const values = [];
        for (let i = 0; i < 2; i++) {
            selected = document.createElement('template');
            selected.id = 't' + i;
            document.body.appendChild(selected);
            Object.setPrototypeOf(selected, Template.prototype);
            const bound = new Template();
            values.push(bound === selected, selected.info, selected.ready);
        }
        console.log(values.join(','));
    "#)]);
    assert_eq!(page.js_console().join(" "), "true,t0,true,true,t1,true");
}

#[test]
fn a_control_keeps_its_text_when_the_default_changes() {
    let mut page = crate::WebView::new_headless(320, 180);
    page.set_html_no_js("<body><form id='f'><input id='a' value='first'><input id='b'><input id='c' type='submit' value='go'></form></body>");
    let read = |page: &mut crate::WebView, script: &str| {
        page.execute_js(&[alloc::format!("var seen = [{script}].join();")]);
        page.js_runtime.engine.vm().get_global("seen").to_js_string()
    };
    page.execute_js(&[String::from("var a = document.getElementById('a'), b = document.getElementById('b'), c = document.getElementById('c');")]);
    assert_eq!(read(&mut page, "a.value, a.defaultValue, b.value, b.getAttribute('value')"), "first,first,,");
    assert_eq!(read(&mut page, "(a.defaultValue = 'second', a.value), Object.hasOwn(a, 'value')"), "second,false");
    assert_eq!(read(&mut page, "(a.value = 'mine', a.defaultValue), (a.setAttribute('value', 'third'), a.value), a.getAttribute('value')"), "second,mine,third");
    assert_eq!(read(&mut page, "(c.value = 'send', c.getAttribute('value'))"), "send");
    let mut dom = page.dom_val.take().unwrap();
    let ids: Vec<usize> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::Input)).collect();
    page.enter_value(&mut dom, ids[0], "typed");
    page.enter_value(&mut dom, ids[1], "typed too");
    page.dom_val = Some(dom);
    assert_eq!(read(&mut page, "a.value, a.defaultValue, b.value, b.hasAttribute('value')"), "typed,third,typed too,false");
    assert_eq!(read(&mut page, "(b.defaultValue = '', b.value)"), "typed too");
    let mut dom = page.dom_val.take().unwrap();
    for &id in &ids {
        page.js_runtime.reset_value(&mut dom, id);
    }
    page.dom_val = Some(dom);
    assert_eq!(read(&mut page, "a.value, b.value, b.getAttribute('value')"), "third,,");
}

#[test]
fn a_user_editing_a_field_fires_the_usual_events() {
    let mut page = crate::WebView::new_headless(320, 180);
    page.set_html_no_js("<body><input id='a'></body>");
    page.execute_js(&[String::from(
        "var a = document.getElementById('a'), log = [];
         for (const n of ['focus', 'focusin', 'keydown', 'keypress', 'input', 'keyup', 'change', 'blur', 'focusout'])
             a.addEventListener(n, e => log.push(e.type + (e.key || '') + (document.activeElement === a ? '+' : '-') + e.constructor.name));",
    )]);
    let node = (0..).find(|&id| page.dom_val.as_ref().unwrap().tag(id) == Some(Tag::Input)).unwrap();
    page.renderer.form_controls.push(crate::renderer::FormControl::test_text(7, node));
    let key = |down| crate::ControlInput::Key { down, data: EventData::Keyboard {
        key: "h".into(), code: "KeyH".into(), key_code: 72, which: 72, char_code: 104,
        ctrl_key: false, shift_key: false, alt_key: false, meta_key: false, repeat: false, is_composing: false,
    } };
    for input in [crate::ControlInput::Focus, key(true), crate::ControlInput::Text, key(false), crate::ControlInput::Blur, crate::ControlInput::Focus, crate::ControlInput::Blur] {
        page.control_input(7, input);
    }
    let seen = page.js_runtime.engine.eval("log.join(' ')").to_js_string();
    assert_eq!(seen, "focus+FocusEvent focusin+FocusEvent keydownh+KeyboardEvent keypressh+KeyboardEvent input+InputEvent keyuph+KeyboardEvent change+Event blur-FocusEvent focusout-FocusEvent focus+FocusEvent focusin+FocusEvent blur-FocusEvent focusout-FocusEvent");
}
