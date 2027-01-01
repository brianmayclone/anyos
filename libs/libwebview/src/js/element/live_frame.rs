//! A same-origin child owns a separate VM, DOM and headless renderer.
//! Parent objects are handles to nodes. Child JS objects and callbacks never
//! enter the parent VM, and texts are copied. Changes travel back to the compositor as pixels.
use super::super::{push_pending_timer, EventData, HookScope, PendingTimer};
use super::{get_bridge, iframe_set_attribute_on, make_array};
use crate::{
    dom::{Dom, NodeType, Tag},
    js::{realm::is_scalar, selector},
    renderer::ImageEntry,
    JsExecutionState, WebView,
};
use alloc::{boxed::Box, collections::BTreeMap, string::String};
use libjs::{library::detached, vm::native_fn, JsValue, Vm};

pub(in crate::js) mod messages;
pub(crate) mod nested;
mod ports;

pub(crate) struct LiveFrame {
    // Keep the child private: all mutations outside an event commit (e.g.
    // timer callbacks or pixel updates) invalidate synchronous layout reuse.
    page: Box<WebView>,
    isolated: bool,
    scroll_y: i32,
    owner_origin: String,
    document: JsValue,
    target: JsValue,
    nodes: BTreeMap<usize, JsValue>,
    element_prototype: JsValue,
    pub(crate) dirty: bool,
    /// When a due task first went ahead of the picture, see `gives_way`.
    delayed_since: Option<u32>,
    source: String,
    // Keep pixels on their owning frame until the parent DOM commits.
    // Replacing a document automatically drops any unpublished snapshot.
    prepared: Option<ImageEntry>,
    layout_pending: bool,
    paint_pending: bool,
    projection: Option<LayoutProjection>,
    dense: Dense,
    /// Window properties seen when exposing them last.
    exported: usize,
    /// Nodes and layouts when somebody last looked for frames in it.
    searched: (usize, u64),
}

// Keep native methods in the parent realm, shared only by proxies of this
// document. CSS and class views are mutable and must belong to each node.
fn proxy_prototype() -> JsValue {
    let proto = JsValue::new_object();
    super::install_frame_methods(&proto);
    if let JsValue::Object(obj) = &proto {
        let getter = native_fn("get frame element view", |vm, _| {
            let view = match vm.current_property_name.as_str() {
                "style" => super::make_css_style_declaration(vm, -9999),
                "classList" => {
                    let name = vm.current_this.get_property("className").to_js_string();
                    super::classlist::make_class_list(vm, -9999, &name)
                }
                _ => return JsValue::Undefined,
            };
            vm.current_this.set_hidden_property(vm.current_property_name.clone().into(), view.clone());
            view
        });
        for key in ["style", "classList"] {
            obj.borrow_mut().properties.insert(
                key.into(), libjs::value::Property::accessor(Some(getter.clone()), None),
            );
        }
    }
    proto
}

/// JS node IDs are stable even after a subtree is removed. Avoid allocating
/// multiple full vectors of computed styles for every historical arena entry
/// when only a small fraction of them are still connected to the document.
/// Keep presentation IDs private and translate geometry back to script IDs.
struct LayoutProjection {
    view: Box<WebView>,
    /// Nodes of the page and their copies.
    ids: BTreeMap<usize, usize>,
    /// The page's cascade this copy was made for.
    sheets: alloc::sync::Arc<crate::style::PreparedStylesheets>,
}

const PROJECTION_THRESHOLD: usize = 8192;
/// Copies of removed nodes to keep before starting over. An unchanged node
/// costs little in each pass, but a new copy needs every style again.
const PROJECTION_GARBAGE: usize = 4096;

/// Counting the connected nodes takes a walk through the document. After it
/// had too many of them for a copy, wait before counting again.
#[derive(Default)]
struct Dense {
    /// Number of nodes that makes a copy possible even if all new ones are
    /// detached.
    until: usize,
    passes: u8,
}

impl Dense {
    /// Nodes can also be detached without new ones.
    const PASSES: u8 = 16;

    fn skip(&mut self, nodes: usize) -> bool {
        self.passes = self.passes.saturating_sub(1);
        self.passes > 0 && nodes < self.until
    }

    fn found(&mut self, connected: usize) {
        *self = Self { until: connected * 2, passes: Self::PASSES };
    }
}

fn same_node(a: &NodeType, b: &NodeType) -> bool {
    match (a, b) {
        (NodeType::Element { tag, attrs }, NodeType::Element { tag: other, attrs: others }) => {
            tag == other
                && attrs.len() == others.len()
                && attrs.iter().zip(others).all(|(a, b)| a.name == b.name && a.value == b.value)
        }
        (NodeType::Comment(a), NodeType::Comment(b)) | (NodeType::Text(a), NodeType::Text(b)) => a == b,
        _ => false,
    }
}

impl LayoutProjection {
    /// Copy the connected nodes of a document that mostly consists of
    /// detached ones. An earlier copy is brought up to date instead, so its
    /// styles and measurements can be reused.
    fn build(previous: Option<Self>, dense: &mut Dense, page: &mut WebView, paint: bool) -> Option<Self> {
        let nodes = page.dom()?.nodes.len();
        if nodes < PROJECTION_THRESHOLD || dense.skip(nodes) {
            return None;
        }
        let order: alloc::vec::Vec<usize> = selector::tree_order(page.dom()?, 0, true).collect();
        if order.len() > nodes / 2 {
            dense.found(order.len());
            return None;
        }
        let sheets = page.current_stylesheets()?;
        let width = page.viewport_width.max(1);
        let previous = previous.filter(|old| {
            alloc::sync::Arc::ptr_eq(&old.sheets, &sheets)
                && old.view.scale_percent == page.scale_percent
                && old.view.viewport_width == width
                && old.view.viewport_height == page.viewport_height
                && old.view.current_url == page.current_url
                // Copies of removed nodes accumulate just like the originals.
                && old.view.dom().is_some_and(|dom| dom.nodes.len() < order.len() * 2 + PROJECTION_GARBAGE)
        });
        let (mut view, known) = match previous {
            Some(old) => (old.view, old.ids),
            None => {
                let mut view = Box::new(WebView::new_headless(width as u32, page.viewport_height));
                view.resize_scaled(width as u32, page.viewport_height, page.scale_percent);
                view.js_runtime.storages.session = page.js_runtime.storages.session.clone();
                view.current_url = page.current_url.clone();
                view.skip_progressive_layout = true;
                (view, BTreeMap::new())
            }
        };
        view.renderer.frame_canvas = page.renderer.frame_canvas;
        view.web_fonts = page.web_fonts.clone();
        view.system_fonts = page.system_fonts.clone();

        let source = page.dom()?;
        let mut dom = view.dom_val.take().unwrap_or_else(Dom::new);
        view.configure_dom(&mut dom);
        dom.has_doctype = source.has_doctype;
        dom.legacy_doctype = source.legacy_doctype;
        let mut ids = BTreeMap::new();
        for old in order {
            let node = source.get(old);
            let parent = node.parent.and_then(|id| ids.get(&id).copied());
            let copy = match known.get(&old) {
                Some(&copy) => {
                    if !same_node(&dom.get(copy).node_type, &node.node_type) {
                        dom.set_node_type(copy, node.node_type.clone());
                        if let Some(style) = view.inline_style_cache.get_mut(copy) {
                            *style = None;
                        }
                    }
                    // The children follow in tree order and add themselves.
                    let target = dom.get_mut(copy);
                    target.children.clear();
                    target.parent = parent;
                    if let Some(parent) = parent {
                        dom.get_mut(parent).children.push(copy);
                    }
                    copy
                }
                None => dom.add_node(node.node_type.clone(), parent),
            };
            ids.insert(old, copy);
        }
        for (old, &copy) in &known {
            if !ids.contains_key(old) {
                let node = dom.get_mut(copy);
                node.parent = None;
                node.children.clear();
            }
        }

        view.copy_stylesheets(page, &ids);
        core::mem::swap(&mut view.images, &mut page.images);
        // Nothing advances animations of the copy. As in a new document,
        // changed values apply at once.
        view.prev_styles = Default::default();
        view.js_runtime.active_animations.clear();
        view.js_runtime.completed_animations.clear();
        // A synchronous geometry read needs bounds now, but can leave
        // rasterization to the next snapshot, just as a regular child does.
        // Keep SVG sizing in this pass.
        view.layout_document(&dom, None, paint);
        view.dom_val = Some(dom);
        core::mem::swap(&mut view.frame_svg, &mut page.frame_svg);
        view.refresh_frame_svgs();
        core::mem::swap(&mut view.frame_svg, &mut page.frame_svg);
        core::mem::swap(&mut view.images, &mut page.images);
        Some(Self { view, ids, sheets })
    }
}

// Accept only unambiguous network origins. File, opaque and sandboxed
// documents always stay outside this bridge.
pub(in crate::js) fn origin(url: &str) -> Option<(&str, &str, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()?),
        None => (authority, default),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'))
    {
        return None;
    }
    Some((scheme, host, port))
}

pub(crate) fn same_origin(a: &str, b: &str) -> bool {
    match (origin(a), origin(b)) {
        (Some((sa, ha, pa)), Some((sb, hb, pb))) => {
            sa == sb && ha.eq_ignore_ascii_case(hb) && pa == pb
        }
        _ => false,
    }
}

pub(super) fn descendant(dom: &Dom, mut node: usize, root: usize) -> bool {
    while let Some(parent) = dom.nodes.get(node).and_then(|n| n.parent) {
        if parent == root {
            return true;
        }
        node = parent;
    }
    false
}

pub(super) fn valid_frame_target(dom: &Dom, id: usize, src: &str) -> bool {
    descendant(dom, id, 0)
        && dom.tag(id) == Some(Tag::Iframe)
        && dom.attr(id, "src").unwrap_or("").trim() == src
        && dom.attr(id, "srcdoc").is_none()
}

impl WebView {
    /// Hosts must check the live element before presenting pixels or offering
    /// a file, even when no child document was produced.
    pub fn accepts_frame_response(&self, id: usize, src: &str) -> bool {
        self.dom().is_some_and(|dom| valid_frame_target(dom, id, src))
    }

    /// Signal a completed network navigation. A foreign document remains
    /// isolated: its only interaction here is a load event on the parent node.
    pub fn complete_frame_navigation(
        &mut self,
        id: usize,
        src: &str,
        requested_url: &str,
        child: Box<WebView>,
    ) -> bool {
        // A page without scripts is a picture. Its element is told all the same.
        if self.dom().is_some_and(|dom| valid_frame_target(dom, id, src) && !crate::sandbox::runs_scripts(dom, id)) {
            let Some(target) = self.frame_element(id) else { return false };
            self.js_runtime.live_frames.remove(&id);
            let document = target.get_property("contentDocument");
            self.queue_frame_load(target, document, src);
            return true;
        }
        if same_origin(&self.current_url, requested_url)
            && same_origin(&self.current_url, &child.current_url)
        {
            return self.attach_child_frame(id, src, requested_url, child);
        }
        if !child.headless || origin(requested_url).is_none() || origin(&child.current_url).is_none() {
            return false;
        }
        let Some(dom) = self.dom() else {
            self.waiting_frames.push((id, src.into(), requested_url.into(), child));
            return true;
        };
        if !valid_frame_target(dom, id, src) {
            return false;
        }
        let Some(target) = self.frame_element(id) else { return false };
        self.js_runtime.live_frames.remove(&id);
        if child.js_runtime.parent_messages.is_some() {
            let stale_density = child.scale_percent != self.scale_percent;
            self.install_isolated_frame(id, src, target.clone(), child);
            if stale_density { self.update_child_pixels(); }
        }
        let document = target.get_property("contentDocument");
        self.queue_frame_load(target, document, src);
        true
    }

    /// Called only on the owning thread after network, script and layout
    /// completion. Both URL arguments are host-provided, never JS globals.
    pub fn attach_child_frame(
        &mut self,
        id: usize,
        src: &str,
        requested_url: &str,
        child: Box<WebView>,
    ) -> bool {
        if !child.headless
            || !same_origin(&self.current_url, requested_url)
            || !same_origin(&self.current_url, &child.current_url)
        {
            return false;
        }
        let Some(dom) = self.dom() else {
            // The JS worker may currently own our DOM. Check the URL,
            // attachment and sandbox again when that exact state returns.
            self.waiting_frames
                .push((id, src.into(), requested_url.into(), child));
            return true;
        };
        if !valid_frame_target(dom, id, src) || !crate::sandbox::runs_scripts(dom, id) {
            return false;
        }
        let Some(target) = self.frame_element(id) else { return false };
        let document = target.get_property("contentDocument");
        let Some(child_dom) = child.dom() else {
            return false;
        };
        let Some(body) = child_dom
            .nodes
            .iter()
            .enumerate()
            .find_map(|(id, _)| (child_dom.tag(id) == Some(Tag::Body)).then_some(id))
        else {
            return false;
        };
        let mut child = child;
        child.js_runtime.own_document_realm();
        if child.js_runtime.parent_messages.is_some() {
            messages::reach(&target);
        }
        let unfinished = child.deferred_full_layout_pending;
        let mut frame = LiveFrame {
            page: child,
            isolated: false,
            scroll_y: 0,
            owner_origin: crate::js::extract_origin(&self.current_url),
            document: document.clone(),
            target: target.clone(),
            nodes: BTreeMap::new(),
            element_prototype: proxy_prototype(),
            // Finish a long page once its first picture is shown.
            dirty: unfinished,
            delayed_since: None,
            source: src.into(),
            prepared: None,
            layout_pending: unfinished,
            paint_pending: false,
            projection: None,
            dense: Dense::default(),
            exported: 0,
            searched: (0, 0),
        };
        document.set_hidden_property("__frameId".into(), JsValue::Number(id as f64));
        document.set_property(
            "URL".into(),
            JsValue::String(frame.page.current_url.clone().into()),
        );
        let vm = self.js_runtime.engine.vm();
        document.set_property("body".into(), frame.proxy(vm, body));
        document.set_property("documentElement".into(), frame.proxy(vm, 0));
        frame.expose_window_functions();
        frame.page.js_runtime.layout_owner = Some(super::super::forced::Owner::Frame(&mut *frame.page));
        frame.page.js_runtime.layout_stale = unfinished;
        let stale_density = frame.page.scale_percent != self.scale_percent;
        self.js_runtime.live_frames.insert(id, frame);
        if stale_density { self.update_child_pixels(); }
        self.queue_frame_load(target, document, src);
        true
    }

    /// The element object of frame `id`, which no script may have used yet.
    pub(crate) fn frame_element(&mut self, id: usize) -> Option<JsValue> {
        if let Some(element) = self.js_runtime.element_wrappers.get(&(id as i64)) {
            return Some(element.clone());
        }
        let dom = self.dom_val.take()?;
        self.js_runtime.prepare_window(&dom, &self.current_url);
        let element = self.js_runtime.run_with_dom(&dom, |engine| super::make_element(engine.vm(), id as i64));
        self.dom_val = Some(dom);
        matches!(element, JsValue::Object(_)).then_some(element)
    }

    fn queue_frame_load(&mut self, target: JsValue, document: JsValue, src: &str) {
        let timer_id = self.js_runtime.next_timer_id;
        self.js_runtime.next_timer_id += 1;
        push_pending_timer(
            &mut self.js_runtime.timers,
            PendingTimer {
                id: timer_id,
                callback: native_fn("__iframe_load_event", super::iframe_load_event_timer),
                this_arg: target,
                args: alloc::vec![document, JsValue::String(src.into())],
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            },
        );
    }

    pub(crate) fn update_child_pixels(&mut self) -> bool {
        let mut changed = self.update_canvas_pixels();
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        // A script can remove, navigate or sandbox an iframe before its
        // parent mutations have been committed. Never publish that result.
        self.js_runtime.live_frames.retain(|&id, frame| frame.attached(dom, id));
        let busy = self.js_runtime.has_due_task();
        for (&id, frame) in &mut self.js_runtime.live_frames {
            // A navigation or a script worker may have started on another
            // display. Keep the child document and its network state alive.
            if frame.page.scale_percent != self.scale_percent {
                let (w, h) = (frame.page.viewport_width(), frame.page.viewport_height());
                frame.page.resize_scaled(w, h, self.scale_percent);
                frame.prepared = None;
                frame.dirty = true;
                frame.layout_pending = true;
            }
            // Inline execution and edits newer than a staged image still
            // take the same rendering path exactly once.
            if frame.isolated || frame.projection.is_none() {
                if let Some(Some([_, _, w, h])) = self.js_runtime.geometry.get(id) {
                    if *w > 0 && *h > 0 && *w <= 1920 && *h <= 1200
                        && (frame.page.viewport_width != *w || frame.page.viewport_height != *h as u32)
                    {
                        frame.page.resize(*w as u32, *h as u32);
                        frame.dirty = true;
                        frame.layout_pending |= !frame.isolated;
                    }
                }
            }
            // The worker makes the picture after the task that is due.
            if !busy || !frame.gives_way(if cfg!(feature = "host") { FRAME_MS } else { u32::MAX }) {
                frame.prepare_snapshot(id);
            }
            if let Some(image) = frame.prepared.take() {
                self.images.add_prepared(image);
                changed = true;
            }
        }
        if changed {
            self.repaint_from_cached_layout();
        }
        changed
    }
}

impl JsExecutionState {
    pub(crate) fn has_prepared_child_snapshot(&self) -> bool {
        self.runtime.live_frames.values().any(|frame| frame.prepared.is_some())
    }

    /// Finish headless child rendering while this worker exclusively owns
    /// the detached runtime. Call once after the batch of JS callbacks, never
    /// between listeners. Only the UI can publish to its own image cache.
    pub fn prepare_child_snapshots(&mut self) -> usize {
        let mut prepared = 0;
        let busy = self.runtime.has_due_task();
        for (&id, frame) in &mut self.runtime.live_frames {
            if frame.dirty && frame.attached(&self.dom, id) && !(busy && frame.gives_way(FRAME_MS)) {
                frame.prepare_snapshot(id);
                prepared += usize::from(frame.prepared.is_some());
            }
        }
        prepared
    }
}

/// Longest time that due tasks can hold back the picture of a frame.
const FRAME_MS: u32 = 16;

impl LiveFrame {
    /// Whether a task that is due goes ahead of a new picture. It often changes
    /// the document again, and the picture before that would never be shown.
    fn gives_way(&mut self, limit: u32) -> bool {
        // The first picture of a document does not wait. Observers of sizes
        // and intersections may only be told about a finished layout.
        if !self.dirty || self.page.layout_root.is_none() || self.page.js_runtime.awaits_layout() {
            return false;
        }
        let now = anyos_std::sys::uptime_ms();
        now.wrapping_sub(*self.delayed_since.get_or_insert(now)) < limit
    }

    fn attached(&self, dom: &Dom, id: usize) -> bool {
        valid_frame_target(dom, id, &self.source)
            && crate::sandbox::runs_scripts(dom, id)
            && self.is_current()
    }

    fn prepare_snapshot(&mut self, id: usize) {
        if !self.dirty {
            return;
        }
        debug_assert!(self.page.headless);
        self.prepared = None;
        self.delayed_since = None;
        if self.page.update_canvas_pixels() {
            self.page.repaint_from_cached_layout();
        }
        self.flush_layout(true);
        let w = self.page.viewport_width.max(1) as u32;
        let h = self.page.viewport_height.max(1);
        let Some(count) = (w as usize).checked_mul(h as usize) else { return };
        let mut pixels = alloc::vec::Vec::new();
        if pixels.try_reserve_exact(count).is_err() {
            return;
        }
        pixels.resize(count, 0);
        if let Some(projection) = self.projection.as_mut() {
            let view = &mut projection.view;
            core::mem::swap(&mut view.images, &mut self.page.images);
            view.render_viewport_at(0);
            view.snapshot_viewport_pixels(&mut pixels, w as usize, h as usize, 0);
            core::mem::swap(&mut view.images, &mut self.page.images);
        } else {
            self.scroll_y = self.scroll_y.clamp(0, (self.page.total_height() - h as i32).max(0));
            self.page.render_viewport_at(self.scroll_y);
            self.page.snapshot_viewport_pixels(&mut pixels, w as usize, h as usize, self.scroll_y);
        }
        self.prepared = ImageEntry::prepare(crate::iframe_snapshot_key(id), pixels, w, h);
        self.dirty = false;
    }

    pub(in crate::js) fn has_pending_js_work(&self) -> bool {
        self.has_outgoing_messages() || self.page.has_pending_js_work() || self.page.has_active_effects()
    }

    pub(in crate::js) fn next_timer_delay_ms(&self) -> Option<u64> {
        if self.has_outgoing_messages() || self.page.js_runtime.has_pending_microtasks() {
            return Some(0);
        }
        let delay = self.page.js_runtime.next_timer_delay_ms();
        if self.page.has_active_effects() {
            Some(delay.unwrap_or(u64::MAX).min(u64::from(FRAME_MS)))
        } else {
            delay
        }
    }

    pub(in crate::js) fn run_timers(&mut self, delta_ms: u64, max_callbacks: usize) {
        // Headless frames have no UI tick. Advance existing effects before
        // callbacks so a new effect cannot inherit a long timer's elapsed time.
        if self.page.has_active_effects() {
            self.dirty |= self.page.tick_visual_only(delta_ms);
        }
        self.dirty |= self.page.run_timers_with_budget(delta_ms, max_callbacks);
        if self.page.take_late() {
            self.layout_pending = true;
        }
        self.dirty |= self.layout_pending || core::mem::take(&mut self.page.late_paint);
    }

    pub(in crate::js) fn is_current(&self) -> bool {
        self.target
            .get_property("contentDocument")
            .strict_eq(&self.document)
    }

    // Events can arrive in a synchronous batch. Keep DOM and selector results
    // current, but run style/layout only at paint or an explicit geometry read.
    fn flush_layout(&mut self, paint: bool) {
        if self.layout_pending {
            self.layout_pending = false;
            self.page.js_runtime.layout_stale = false;
            self.projection = LayoutProjection::build(self.projection.take(), &mut self.dense, &mut self.page, paint);
            self.paint_pending = self.projection.is_some() && !paint;
            if self.projection.is_none() {
                // The budget brings the first picture of a long page forward.
                // Later passes only visit what changed, and need all styles.
                if self.page.layout_root.is_some() {
                    self.page.clear_deferred_layout_state();
                }
                self.layout_page();
            }
        }
        if paint {
            // New images can change the layout. Painting comes last, once.
            if self.projection.is_none() {
                let new = self.page.update_frame_svgs();
                if new.sized {
                    self.layout_page();
                }
                self.paint_pending |= new.painted;
                if self.page.want_late_fonts() {
                    self.layout_page();
                }
            }
            if self.paint_pending {
                // A geometry read changed the layout without rebuilding
                // display commands. Repainting old commands here leaves the
                // previous frame visible, even with correct JS dimensions.
                if let Some(projection) = &mut self.projection {
                    core::mem::swap(&mut projection.view.images, &mut self.page.images);
                    projection.view.render_cached_geometry();
                    core::mem::swap(&mut projection.view.images, &mut self.page.images);
                } else {
                    self.page.render_cached_geometry();
                }
                self.paint_pending = false;
            }
        }
    }

    fn layout_page(&mut self) {
        if let Some(dom) = self.page.dom_val.take() {
            self.page.layout_document(&dom, None, false);
            self.page.dom_val = Some(dom);
            self.paint_pending = true;
        }
    }

    fn bounds(&self, id: usize) -> Option<(i32, i32, i32, i32)> {
        if let Some(projection) = &self.projection {
            projection.view.node_bounds(*projection.ids.get(&id)?)
        } else {
            self.page.node_bounds(id)
        }
    }

    fn proxy(&mut self, vm: &mut Vm, id: usize) -> JsValue {
        if let Some(node) = self.nodes.get(&id) {
            return node.clone();
        }
        let Some(dom) = self.page.dom() else {
            return JsValue::Null;
        };
        let Some(NodeType::Element { tag, attrs }) = dom.nodes.get(id).map(|n| &n.node_type) else {
            return JsValue::Null;
        };
        let name = dom.raw_tag_name(id).unwrap_or(tag.tag_name()).to_ascii_uppercase();
        let node = super::frame_element_fields(self.document.clone(), name);
        if let (JsValue::Object(obj), JsValue::Object(proto)) = (&node, &self.element_prototype) {
            obj.borrow_mut().prototype = Some(proto.clone());
        }
        for attr in attrs {
            iframe_set_attribute_on(&node, &attr.name, &attr.value);
        }
        node.set_hidden_property("__childNode".into(), JsValue::Number(id as f64));
        node.set_property("textContent".into(), JsValue::String(dom.text_content(id).into()));
        node.set_property(
            "checked".into(),
            JsValue::Bool(dom.attr(id, "checked").is_some()),
        );
        if let Some((x, y, w, h)) = self.bounds(id) {
            for (name, value) in [
                ("offsetLeft", x),
                ("offsetTop", y),
                ("offsetWidth", w),
                ("offsetHeight", h),
            ] {
                node.set_property(name.into(), JsValue::Number(value as f64));
            }
        }
        let shadow = dom.nodes[id]
            .children
            .iter()
            .copied()
            .find(|&child| dom.attr(child, super::components::SHADOW) == Some("open"));
        self.nodes.insert(id, node.clone());
        if let Some(shadow) = shadow {
            node.set_property("shadowRoot".into(), self.proxy(vm, shadow));
        }
        node
    }

    fn query(
        &mut self,
        vm: &mut Vm,
        root: Option<usize>,
        sel: &str,
        all: bool,
        by_id: bool,
    ) -> JsValue {
        let Some(dom) = self.page.dom() else {
            return JsValue::Null;
        };
        let ids = selector::query_nodes(dom, root, sel, all, by_id);
        if option_env!("SURF_TRACE_FRAMES").is_some() {
            anyos_std::println!("[js-frame] selector={} matches={}", sel, ids.len());
        }
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_HOST_TRACE_FRAMES") {
            eprintln!(
                "[frame] selector={sel:?} matches={} nodes={}",
                ids.len(),
                dom.nodes.len()
            );
        }
        if all {
            make_array(ids.into_iter().map(|id| self.proxy(vm, id)).collect())
        } else {
            ids.first().map_or(JsValue::Null, |&id| self.proxy(vm, id))
        }
    }

    /// Expose script-defined values on a same-origin Window. A parent
    /// handle stores only the frame document and name. In particular, it
    /// never retains a pointer into the child VM across a navigation.
    fn expose_window_functions(&mut self) {
        let window = self.target.get_property("contentWindow");
        let JsValue::Object(child) = self.page.js_runtime.engine.vm().get_global("window") else {
            return;
        };
        let JsValue::Object(exports) = &window else { return };
        let count = child.borrow().properties.len();
        if core::mem::replace(&mut self.exported, count) == count {
            return;
        }
        for (name, property) in &child.borrow().properties {
            if name.starts_with("__")
                || property.is_accessor()
                // The child evaluates its own code.
                || name.as_str() != "eval" && !matches!(window.get_property(name), JsValue::Undefined)
                || exports.borrow().properties.contains_key(name)
            {
                continue;
            }
            // Scripts assign variables at any time, e.g. a Promise resolver.
            let get = self.handle(name, child_window_value);
            let mut exports = exports.borrow_mut();
            exports.properties.insert(String::from(name.as_str()), libjs::value::Property::accessor(Some(get), None));
            exports.invalidate_shape();
        }
    }

    fn handle(&self, name: &str, function: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
        let handle = native_fn(name, function);
        if let JsValue::Function(func) = &handle {
            let mut func = func.borrow_mut();
            func.this_binding = Some(self.document.clone());
            func.bound_args.push(JsValue::String(name.into()));
        }
        handle
    }

    fn window_value(&mut self, parent: &mut Vm, name: &str) -> JsValue {
        let value = self.page.js_runtime.engine.vm().get_global("window").get_property(name);
        if value.is_function() {
            return self.handle(name, call_child_window);
        }
        if is_scalar(&value) {
            return detached(&value);
        }
        self.node_number(&value).map_or(JsValue::Undefined, |id| self.proxy(parent, id))
    }

    /// The document node a value of the child stands for.
    fn node_number(&self, value: &JsValue) -> Option<usize> {
        let JsValue::Number(raw) = value.get_property("__nodeId") else { return None };
        let runtime = &self.page.js_runtime;
        runtime.resolve_style_node(raw as i64).filter(|&id| {
            runtime
                .element_wrappers
                .get(&(id as i64))
                .or_else(|| runtime.element_wrappers.get(&(raw as i64)))
                .is_some_and(|node| node.strict_eq(value))
        })
    }

    fn call_window(&mut self, parent: &mut Vm, name: &str, args: &[JsValue]) -> JsValue {
        let _scope = HookScope(super::super::HOOK_TARGET.replace(None));
        let Some(dom) = self.page.dom_val.as_mut() else {
            return JsValue::Undefined;
        };
        let runtime = &mut self.page.js_runtime;
        let mut params = alloc::vec::Vec::with_capacity(args.len());
        for arg in args {
            if is_scalar(arg) {
                params.push(detached(arg));
            } else if let Some(id) = proxy_id(&self.nodes, arg) {
                let Some(node) = runtime.element_wrappers.get(&(id as i64)) else {
                    return JsValue::Undefined;
                };
                params.push(node.clone());
            } else {
                parent.throw_native(
                    parent.make_type_error("Unsupported object passed across frames"),
                );
                return JsValue::Undefined;
            }
        }
        let mut failure = None;
        let held = hold_microtasks(runtime, true);
        let result = runtime.run_with_dom(dom, |engine| {
            let vm = engine.vm();
            vm.steps = 0;
            vm.last_exception = None;
            let receiver = vm.get_global("window");
            let callback = receiver.get_property(name);
            if !callback.is_function() {
                failure = Some(String::from("Frame function is no longer callable"));
                return JsValue::Undefined;
            }
            let value = vm.call_value(&callback, &params, receiver);
            if let Some(exc) = vm.last_exception.as_ref().or(vm.pending_exception.as_ref()) {
                failure = Some(super::super::js_exception_summary(exc));
            }
            value
        });
        hold_microtasks(runtime, held);
        self.commit_changes();
        let result_id = self.node_number(&result);
        self.dirty = true;
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_HOST_TRACE_FRAMES") {
            eprintln!("[frame] call={name} node={result_id:?} error={failure:?}");
        }
        if let Some(error) = failure {
            parent.throw_native(parent.make_error(&error));
            return JsValue::Undefined;
        }
        if is_scalar(&result) {
            return detached(&result);
        }
        result_id.map_or(JsValue::Undefined, |id| self.proxy(parent, id))
    }

    fn run_microtasks(&mut self) {
        let runtime = &mut self.page.js_runtime;
        if !runtime.engine.vm().event_loop.has_microtasks() {
            return;
        }
        let _scope = HookScope(super::super::HOOK_TARGET.replace(None));
        let Some(dom) = self.page.dom_val.as_mut() else { return };
        runtime.run_with_dom(dom, |engine| {
            let vm = engine.vm();
            vm.steps = 0;
            vm.drain_microtasks();
            JsValue::Undefined
        });
        self.commit_changes();
        self.dirty = true;
    }

    fn commit_changes(&mut self) {
        self.expose_window_functions();
        if self.page.js_runtime.mutations.is_empty() { return; }
        let Some(dom) = self.page.dom_val.as_mut() else { return };
        let runtime = &mut self.page.js_runtime;
        use crate::js::DomMutation::*;
        let restyle_inline = runtime.mutations.iter().any(|change| match change {
            SetStyleProperty { .. } => true,
            SetAttribute { name, .. } | RemoveAttribute { name, .. } =>
                name.trim().eq_ignore_ascii_case("style"),
            _ => false,
        });
        let rebuild_sheets = WebView::mutations_may_change_stylesheets(&runtime.mutations);
        runtime.apply_mutations(dom);
        self.page.invalidate_image_usage_cache();
        if restyle_inline || rebuild_sheets {
            self.page.inline_style_cache.clear();
        }
        if rebuild_sheets {
            self.page.inline_sheets_dirty = true;
        }
        self.layout_pending = true;
        self.page.js_runtime.layout_stale = true;
    }

    fn dispatch(&mut self, id: usize, name: &str, event: &JsValue) -> bool {
        let _scope = HookScope(super::super::HOOK_TARGET.replace(None));
        let target = &self.nodes[&id];
        let Some(dom) = self.page.dom_val.as_mut() else {
            return true;
        };
        if !descendant(dom, id, 0) {
            return true;
        }
        let runtime = &mut self.page.js_runtime;
        let is_checkbox = name == "click"
            && dom.tag(id) == Some(Tag::Input)
            && dom
                .attr(id, "type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox"));
        let was_checked = dom.attr(id, "checked").is_some();
        let control = runtime.element_wrappers.get(&(id as i64)).cloned();
        if matches!(dom.tag(id), Some(Tag::Input | Tag::Textarea | Tag::Select)) {
            let raw = target.get_property("value");
            if is_scalar(&raw) && !matches!(raw, JsValue::Undefined) {
                // Reflected control values use DOMString conversion even
                // when a script supplies a numeric slider position.
                let value = if matches!(raw, JsValue::Null) {
                    String::new()
                } else {
                    raw.to_js_string()
                };
                if dom.attr(id, "value").unwrap_or("") != value {
                    self.layout_pending = true;
                    runtime.layout_stale = true;
                    runtime.value_entered(dom, id, &value);
                }
            }
        }
        let set_checked = |dom: &mut Dom, checked| {
            if checked {
                dom.set_attr(id, "checked", "");
            } else {
                dom.remove_attr(id, "checked");
            }
            target.set_property("checked".into(), JsValue::Bool(checked));
            if let Some(node) = &control {
                node.set_property("checked".into(), JsValue::Bool(checked));
            }
        };
        if is_checkbox {
            set_checked(dom, !was_checked);
        }
        let held = hold_microtasks(runtime, true);
        let allowed = runtime.dispatch_event(dom, id, name, &event_data(name, event));
        if is_checkbox {
            if allowed {
                runtime.dispatch_event(dom, id, "input", &EventData::None);
                runtime.dispatch_event(dom, id, "change", &EventData::None);
            } else {
                set_checked(dom, was_checked);
            }
            self.layout_pending = true;
            runtime.layout_stale = true;
        }
        hold_microtasks(runtime, held);
        let target = target.clone();
        self.commit_changes();
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_HOST_TRACE_FRAMES") {
            let listeners = self
                .page
                .js_runtime
                .event_listeners
                .iter()
                .filter(|l| l.node_id == id && l.event == name)
                .count();
            let vm = self.page.js_runtime.engine.vm();
            let exc = vm
                .last_exception
                .as_ref()
                .map(super::super::js_exception_summary);
            eprintln!("[frame] dispatch={name} id={id} listeners={listeners} steps={} nodes={} error={exc:?}",vm.steps, self.page.dom_val.as_ref().map_or(0,|dom| dom.nodes.len()));
        }
        self.dirty = true;
        if let Some(dom) = self.page.dom() {
            if let Some(value) = dom.attr(id, "value") {
                target.set_property("value".into(), JsValue::String(value.into()));
            }
        }
        allowed
    }
}

fn hold_microtasks(runtime: &mut crate::js::JsRuntime, held: bool) -> bool {
    core::mem::replace(&mut runtime.engine.vm().microtasks_held, held)
}

/// Child realms share the microtask checkpoint of their same-origin parent:
/// callbacks queued by a synchronous call from the parent run only after the
/// parent script has left the stack.
pub(in crate::js) fn microtask_checkpoint(vm: &mut Vm) {
    let Some(bridge) = get_bridge(vm) else { return };
    let ids: alloc::vec::Vec<usize> = bridge.live_frames.keys().copied().collect();
    for id in ids {
        let Some(bridge) = get_bridge(vm) else { return };
        let Some(mut frame) = bridge.live_frames.remove(&id) else { continue };
        frame.run_microtasks();
        if let Some(bridge) = get_bridge(vm) {
            // A callback cannot replace its own frame while it is running.
            bridge.live_frames.entry(id).or_insert(frame);
        }
    }
}

fn proxy_id(nodes: &BTreeMap<usize, JsValue>, value: &JsValue) -> Option<usize> {
    let JsValue::Number(raw) = value.get_property("__childNode") else { return None };
    let id = raw as usize;
    nodes.get(&id)?.strict_eq(value).then_some(id)
}

fn child_window_value(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(JsValue::String(name)) = args.first() else {
        return JsValue::Undefined;
    };
    with_frame(vm, |frame, vm, _| frame.window_value(vm, name)).unwrap_or(JsValue::Undefined)
}

fn call_child_window(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((JsValue::String(name), params)) = args.split_first() else {
        return JsValue::Undefined;
    };
    with_frame(vm, |frame, vm, _| frame.call_window(vm, name, params)).unwrap_or(JsValue::Undefined)
}

// Verify identity in addition to the numeric IDs. A stale or forged object
// must never resolve to a newly navigated document with the same node index.
fn with_frame<T>(
    vm: &mut Vm,
    f: impl FnOnce(&mut LiveFrame, &mut Vm, Option<usize>) -> T,
) -> Option<T> {
    let target = vm.current_this.clone();
    let document = if target.get_property("nodeType").to_number() == 9. {
        target.clone()
    } else {
        target.get_property("ownerDocument")
    };
    let JsValue::Number(id) = document.get_property("__frameId") else {
        return None;
    };
    let id = id as usize;
    let bridge = get_bridge(vm)?;
    let frame = bridge.live_frames.get(&id)?;
    if frame.isolated || !frame.document.strict_eq(&document)
        || !frame
            .target
            .get_property("contentDocument")
            .strict_eq(&document)
    {
        return None;
    }
    let node = if target.strict_eq(&document) {
        None
    } else {
        Some(proxy_id(&frame.nodes, &target)?)
    };
    let mut frame = bridge.live_frames.remove(&id)?;
    let answer = f(&mut frame, vm, node);
    get_bridge(vm)?.live_frames.insert(id, frame);
    Some(answer)
}

pub(super) fn query(vm: &mut Vm, selector: &str, all: bool, by_id: bool) -> Option<JsValue> {
    with_frame(vm, |frame, vm, root| {
        frame.query(vm, root, selector, all, by_id)
    })
}

pub(super) fn refresh_bounds(vm: &mut Vm) {
    with_frame(vm, |frame, _, root| {
        let Some(id) = root else { return };
        frame.flush_layout(false);
        let (x, y, w, h) = frame.bounds(id).unwrap_or_default();
        let node = &frame.nodes[&id];
        for (name, value) in [
            ("offsetLeft", x),
            ("offsetTop", y),
            ("offsetWidth", w),
            ("offsetHeight", h),
        ] {
            node.set_property(name.into(), JsValue::Number(value as f64));
        }
    });
}

pub(super) fn dispatch(vm: &mut Vm, name: &str, event: &JsValue) -> bool {
    with_frame(vm, |frame, _, root| {
        root.map_or(true, |id| frame.dispatch(id, name, event))
    })
    .unwrap_or(true)
}

fn event_data(name: &str, e: &JsValue) -> EventData {
    let number = |key| e.get_property(key).to_number();
    let flag = |key| e.get_property(key).to_boolean();
    let string = |key| {
        if let JsValue::String(s) = e.get_property(key) {
            s
        } else {
            String::new().into()
        }
    };
    if name.starts_with("key") {
        EventData::Keyboard {
            key: string("key").into(),
            code: string("code").into(),
            key_code: number("keyCode") as u32,
            which: number("which") as u32,
            char_code: number("charCode") as u32,
            ctrl_key: flag("ctrlKey"),
            shift_key: flag("shiftKey"),
            alt_key: flag("altKey"),
            meta_key: flag("metaKey"),
            repeat: flag("repeat"),
            is_composing: flag("isComposing"),
        }
    } else if name.starts_with("mouse") || name == "click" || name == "dblclick" {
        EventData::Mouse {
            client_x: number("clientX"),
            client_y: number("clientY"),
            page_x: number("pageX"),
            page_y: number("pageY"),
            screen_x: number("screenX"),
            screen_y: number("screenY"),
            offset_x: number("offsetX"),
            offset_y: number("offsetY"),
            related: None,
            button: number("button") as u8,
            buttons: number("buttons") as u8,
            ctrl_key: flag("ctrlKey"),
            shift_key: flag("shiftKey"),
            alt_key: flag("altKey"),
            meta_key: flag("metaKey"),
            detail: number("detail") as u32,
        }
    } else if name == "wheel" {
        EventData::Wheel {
            delta_x: number("deltaX"),
            delta_y: number("deltaY"),
            delta_z: number("deltaZ"),
            delta_mode: number("deltaMode") as u32,
            client_x: number("clientX"),
            client_y: number("clientY"),
            ctrl_key: flag("ctrlKey"),
            shift_key: flag("shiftKey"),
            alt_key: flag("altKey"),
            meta_key: flag("metaKey"),
        }
    } else {
        EventData::None
    }
}

#[cfg(all(test, feature = "host"))]
mod synchronous;

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    pub(super) fn parent() -> (WebView, usize) {
        let mut page = WebView::new(520, 360);
        page.set_url("https://site.test/a/");
        page.set_html_no_js("<body></body>");
        page.execute_js(&[String::from(
            r#"
             const f = document.createElement('iframe');
             f.onload = () => {
                const doc = f.contentDocument;
                const input = doc.querySelector('.entry');
                input.value = 'hello';
                input.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter', bubbles:true}));
                globalThis.ok = doc.querySelectorAll('#saved').length === 1;
             };
             document.body.appendChild(f);
             f.src = 'input.html';
        "#,
        )]);
        let id = selector::find_first(page.dom().unwrap(), "iframe").unwrap();
        assert!(!page.has_pending_js_work());
        (page, id)
    }

    #[test]
    fn frame_response_requires_unchanged_source_and_attachment() {
        let mut page = WebView::new(520, 360);
        page.set_html_no_js("<body><iframe name=reply></iframe></body>");
        let id = selector::find_first(page.dom().unwrap(), "iframe").unwrap();
        assert!(page.accepts_frame_response(id, ""));
        page.dom_val.as_mut().unwrap().set_attr(id, "srcdoc", "");
        assert!(!page.accepts_frame_response(id, ""));
        let dom = page.dom_val.as_mut().unwrap();
        dom.remove_attr(id, "srcdoc");
        dom.set_attr(id, "src", " about:blank ");
        assert!(!page.accepts_frame_response(id, ""));
        assert!(page.accepts_frame_response(id, "about:blank"));
        let dom = page.dom_val.as_mut().unwrap();
        let parent = dom.get(id).parent.unwrap();
        dom.remove_child(parent, id);
        assert!(!page.accepts_frame_response(id, "about:blank"));
    }

    #[test]
    fn a_frame_that_loads_before_the_first_script_leaves_whole_elements() {
        let mut page = WebView::new(520, 360);
        page.set_url("https://site.test/a/");
        page.set_html_no_js("<body><div id=app><iframe src=input.html></iframe></div></body>");
        let id = selector::find_first(page.dom().unwrap(), "iframe").unwrap();
        let url = "https://site.test/a/input.html";
        assert!(page.complete_frame_navigation(id, "input.html", url, child(url)));
        page.execute_js(&[String::from(r#"
            const frame = document.querySelector('iframe'), app = document.querySelector('#app');
            document.title = [app, frame, document.body].map(node =>
                node.hasChildNodes() + ' ' + (node instanceof HTMLElement) + ' ' + node.hasOwnProperty('onclick')).join();
        "#)]);
        assert_eq!(page.get_title().as_deref(), Some("true true false,false true false,true true false"));
    }

    fn child(url: &str) -> Box<WebView> {
        let mut page = WebView::new_headless(320, 180);
        page.set_url(url);
        page.set_html_no_js("<body><input class='entry'><div id='empty'></div></body>");
        page.execute_js(&[String::from(
            r#"
            const input = document.querySelector('.entry');
            window.echoValue = value => { input.value = value; return input; };
            window.readValue = node => node.value;
            document.addEventListener('keydown', e => {
                if (e.target === input && e.key === 'Enter' && input.value === 'hello') {
                    const status = document.getElementById('empty');
                    status.id = 'saved';
                    status.textContent = input.value;
                }
            });
        "#,
        )]);
        Box::new(page)
    }

    #[test]
    fn child_effects_finish_after_the_last_timer_and_stop_waking_the_parent() {
        let (mut page, id) = parent();
        let url = "https://site.test/a/input.html";
        let mut frame = WebView::new_headless(320, 180);
        frame.set_url(url);
        frame.set_html(r#"<style>
            @keyframes pulse { from {opacity:.4} to {opacity:1} }
            .on #a {animation:pulse 100ms}
            #b {opacity:.5;transition:opacity 100ms}
            .on #b {opacity:1}
            </style><body><div id=a>A</div><div id=b>B</div><script>
            document.title = 'ready';
            document.addEventListener('animationend', () => document.title += 'A');
            document.addEventListener('transitionend', () => document.title += 'T');
            setTimeout(() => document.body.className = 'on', 700);
            </script>"#);
        assert!(page.attach_child_frame(id, "input.html", url, Box::new(frame)));
        page.run_timers(700);
        assert_eq!(page.js_runtime.live_frames[&id].page.get_title().as_deref(), Some("ready"));
        for _ in 0..12 {
            let Some(delay) = page.next_js_task_delay_ms() else { break };
            assert!(delay <= 16);
            page.run_timers(16);
        }
        let title = page.js_runtime.live_frames[&id].page.get_title();
        assert!(matches!(title.as_deref(), Some("readyAT" | "readyTA")), "{title:?}");
        assert_eq!(page.next_js_task_delay_ms(), None);
        assert!(!page.has_pending_js_work());
    }

    #[test]
    fn child_runs_its_own_listeners_and_repaints_after_a_worker_handoff() {
        let (mut page, id) = parent();
        let url = "https://SITE.test:443/a/input.html";
        let detached = page.take_js_execution_state().unwrap();
        assert!(page.attach_child_frame(id, "input.html", url, child(url)));
        page.finish_js_execution_state(detached);
        let mut state = page.take_js_execution_state().unwrap();
        assert_eq!(state.run_timers_with_budget(16, 8), 1);
        assert!(page.finish_js_execution_state(state));
        let frame = &page.js_runtime.live_frames[&id];
        let dom = frame.page.dom().unwrap();
        let status = selector::find_first(dom, "#saved").unwrap();
        assert_eq!(dom.text_content(status), "hello");
        assert!(page.js_runtime.engine.vm().get_global("ok").to_boolean());
        assert!(page.has_decoded_image(&crate::iframe_snapshot_key(id)));
    }

    #[test]
    fn window_calls_keep_child_objects_in_the_child_and_invalidate_old_handles() {
        let (mut page, id) = parent();
        let url = "https://site.test/a/input.html";
        assert!(page.attach_child_frame(id, "input.html", url, child(url)));
        let dom = page.dom_val.as_ref().unwrap();
        let result = page.js_runtime.eval_with_dom(
            r#"
            const w = f.contentWindow;
            const saved = w.echoValue;
            const node = w.echoValue("abc");
            const same = node === f.contentDocument.querySelector(".entry");
            const value = w.readValue(node);
            f.src = "other.html";
            same && value === "abc" && saved("stale") === undefined
        "#,
            dom,
        );
        assert!(result.to_boolean(), "{result:?}");
    }

    #[test]
    fn discarded_child_releases_cyclic_nodes_and_preserves_parent_globals() {
        let (mut page, id) = parent();
        let url = "https://site.test/a/input.html";
        let mut frame = child(url);
        let doc = frame.js_runtime.engine.vm().get_global("document");
        let JsValue::Object(doc) = doc else {
            panic!("missing child document")
        };
        let weak = alloc::rc::Rc::downgrade(&doc);
        doc.borrow_mut()
            .set("cycle".into(), JsValue::Object(doc.clone()));
        drop(doc);
        assert!(page.attach_child_frame(id, "input.html", url, frame));
        let child = &mut page.js_runtime.live_frames.get_mut(&id).unwrap().page;
        let detached = child.js_runtime.eval_with_dom(
            "(() => { const node = {}; node.owner = node; node.render = () => node; return node; })()",
            child.dom_val.as_ref().unwrap(),
        );
        let JsValue::Object(detached) = detached else {
            panic!("missing detached object")
        };
        let orphan = alloc::rc::Rc::downgrade(&detached);
        drop(detached);
        assert!(orphan.upgrade().is_some());
        page.js_runtime.live_frames.clear();
        assert!(weak.upgrade().is_none());
        assert!(orphan.upgrade().is_none());
        let value = page.js_runtime.eval_with_dom(
            "document.querySelector('iframe') === f",
            page.dom_val.as_ref().unwrap(),
        );
        assert!(value.to_boolean());
    }

    #[test]
    fn slider_receives_numeric_values_as_strings_before_dispatch() {
        let (mut page, id) = parent();
        let url = "https://site.test/a/input.html";
        let mut frame = WebView::new_headless(320, 180);
        frame.set_url(url);
        frame.set_html_no_js("<body><input type='range' value='6'></body>");
        frame.execute_js(&[String::from(
            r#"
            const input = document.querySelector("input");
            input.defaultValue = "7";
            input.setAttribute("value", "8");
            input.addEventListener("input", () => { window.observed = input.value; });
        "#,
        )]);
        page.execute_js(&[String::from(
            r#"
            f.onload = () => {
                const input = f.contentDocument.querySelector("input");
                input.value = 20;
                input.dispatchEvent(new Event("input"));
            };
        "#,
        )]);
        assert!(page.attach_child_frame(id, "input.html", url, Box::new(frame)));
        page.run_timers(16);
        let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
        let win = frame.page.js_runtime.engine.vm().get_global("window");
        assert!(matches!(win.get_property("observed"),JsValue::String(s) if s=="20"));
    }

    #[test]
    fn checkbox_click_changes_state_and_fires_input_then_change_in_the_child() {
        let (mut page, id) = parent();
        let url = "https://site.test/a/input.html";
        let mut frame = WebView::new_headless(320, 180);
        frame.set_url(url);
        frame.set_html_no_js("<body><input class='entry' type='checkbox'></body>");
        frame.execute_js(&[String::from(
            r#"
          const input=document.querySelector('input');
          globalThis.sequence='';
          input.addEventListener('click',()=> { sequence += input.checked?'c':'C' });
          input.addEventListener('input',()=> { sequence += 'i' });
          input.addEventListener('change',()=> { sequence += 'd' });
        "#,
        )]);
        page.execute_js(&[String::from(
            r#"
            f.onload=()=>f.contentDocument.querySelector('input').click();
        "#,
        )]);
        assert!(page.attach_child_frame(id, "input.html", url, Box::new(frame)));
        page.run_timers(16);
        let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
        assert_eq!(
            frame
                .page
                .js_runtime
                .engine
                .vm()
                .get_global("sequence")
                .to_js_string(),
            "cid"
        );
    }

    #[test]
    fn foreign_frame_load_notifies_parent_without_exposing_child() {
        let (mut page, id) = parent();
        page.eval_js_for_devtools("f.onload = () => { globalThis.loaded = true; };");
        let url = "https://other.test/input.html";
        let state = page.take_js_execution_state().unwrap();
        assert!(page.complete_frame_navigation(id, "input.html", url, child(url)));
        page.finish_js_execution_state(state);
        assert!(page.js_runtime.live_frames.is_empty());
        let mut state = page.take_js_execution_state().unwrap();
        assert_eq!(state.run_timers_with_budget(16, 8), 1);
        page.finish_js_execution_state(state);
        assert!(page.js_runtime.engine.vm().get_global("loaded").to_boolean());
        assert!(!page.complete_frame_navigation(id, "old.html", url, child(url)));
    }

    #[test]
    fn foreign_frame_load_is_discarded_after_navigation() {
        let (mut page, id) = parent();
        page.eval_js_for_devtools("f.onload = () => { globalThis.loaded = true; };");
        let url = "https://other.test/input.html";
        assert!(page.complete_frame_navigation(id, "input.html", url, child(url)));
        page.dom_val.as_mut().unwrap().set_attr(id, "src", "next.html");
        let mut state = page.take_js_execution_state().unwrap();
        assert_eq!(state.run_timers_with_budget(16, 8), 1);
        page.finish_js_execution_state(state);
        assert!(!page.js_runtime.engine.vm().get_global("loaded").to_boolean());
    }

    #[test]
    fn stale_sandboxed_and_cross_origin_frames_are_rejected() {
        let (mut page, id) = parent();
        let url = "https://site.test/a/input.html";
        for bad in [
            "https://other.test/",
            "http://site.test/",
            "https://site.test:5000/",
            "https://account@site.test/",
            "file:///site.test/",
        ] {
            assert!(!page.attach_child_frame(id, "input.html", url, child(bad)));
            assert!(!page.attach_child_frame(id, "input.html", bad, child(url)));
        }
        assert!(!page.attach_child_frame(id, "stale.html", url, child(url)));
        page.dom_val.as_mut().unwrap().set_attr(id, "sandbox", "");
        assert!(!page.attach_child_frame(id, "input.html", url, child(url)));
        assert!(page.js_runtime.live_frames.is_empty());
    }

    #[test]
    fn a_sandbox_decides_whether_the_page_comes_alive() {
        for (flags, alive) in [("allow-scripts allow-same-origin", true), ("allow-scripts", false), ("", false)] {
            for url in ["https://site.test/a/input.html", "https://other.test/input.html"] {
                let (mut page, id) = parent();
                page.eval_js_for_devtools("f.onload = () => { globalThis.loaded = true }");
                page.dom_val.as_mut().unwrap().set_attr(id, "sandbox", flags);
                let mut child = child(url);
                child.enable_frame_messaging();
                assert!(page.complete_frame_navigation(id, "input.html", url, child));
                assert_eq!(page.js_runtime.live_frames.contains_key(&id), alive, "{flags} {url}");
                for _ in 0..4 {
                    page.run_timers_with_budget(16, 8);
                }
                assert!(page.js_runtime.engine.vm().get_global("loaded").to_boolean(), "{flags} {url}");
            }
        }
    }
}
