//! Styles and layout on demand while a script is running.
//!
//! The script's changes are only committed at the end of its turn, and the
//! document is borrowed until then. Geometry reads therefore lay out a
//! private copy which receives the queued changes early. The copy survives
//! between turns, so each pass only styles and measures what is different.
use super::{virtual_element_type, DomBridge, DomMutation};
use crate::{
    dom::{Dom, NodeType, Tag},
    style::{ComputedStyle, Display},
    WebView,
};
use alloc::{boxed::Box, collections::{BTreeMap, BTreeSet}, rc::Rc, string::String, sync::Arc, vec::Vec};
use core::cell::RefCell;

/// Where the copy takes everything from that is not part of the document.
#[derive(Clone)]
pub(super) enum Owner {
    /// A child frame lives on the thread that runs its scripts.
    Frame(*mut WebView),
    /// The page itself may be painting on another thread.
    Page(Arc<Page>),
}

/// State of a page at the start of a script turn.
pub(crate) struct Page {
    pub(crate) viewport: (i32, u32),
    /// Long pages show a scrollbar beside their contents.
    pub(crate) scroll_gutter: bool,
    pub(crate) url: String,
    pub(crate) sheets: Vec<Arc<crate::css::Stylesheet>>,
    pub(crate) preloaded: Arc<Vec<crate::late::preload::Ready>>,
    pub(crate) web_fonts: Arc<crate::WebFonts>,
    pub(crate) system_fonts: Arc<crate::WebFonts>,
    /// None for a frame, which lends its images during the pass.
    pub(crate) images: Option<Arc<ImageSizes>>,
    pub(crate) scroll_offsets: Vec<(usize, i32, i32)>,
    pub(crate) selector_state: crate::style::SelectorState,
    pub(crate) anim_overrides: Vec<(usize, Vec<crate::css::Declaration>)>,
}

/// The styles and boxes of a page and the rules they come from. The copy
/// starts with them, so its first pass also only looks at what is different. Nodes with
/// the same mark are equal in both documents.
pub(crate) struct Seed {
    pub(crate) style_reuse: Arc<crate::style::StyleReuse>,
    pub(crate) layout_reuse: Option<Arc<crate::layout::LayoutReuse>>,
    pub(crate) prepared: Option<Arc<crate::style::PreparedStylesheets>>,
    pub(crate) external: Vec<Arc<crate::css::Stylesheet>>,
    pub(crate) inline: Vec<(crate::css::MediaList, Arc<crate::css::Stylesheet>)>,
    pub(crate) inline_sources: Vec<(usize, String, String)>,
    pub(crate) link_media: Vec<(usize, String, crate::css::MediaList)>,
    pub(crate) places: Vec<usize>,
    pub(crate) cache: crate::style::SheetCache,
}

/// Address, width, height and whether only the ratio counts.
pub(crate) type ImageSizes = Vec<(String, u32, u32, crate::renderer::Extent)>;

pub(super) type Slot = Rc<RefCell<Option<Copy>>>;

pub(super) struct Copy {
    view: Box<WebView>,
    images: Option<Arc<ImageSizes>>,
    /// The state of the document that this copy equals.
    commit: Option<u64>,
    span: Option<Span>,
}

/// The layouts that scripts asked for since the page last took over changes.
/// It never showed them, but transitions start from there: scripts measure
/// something to give an element its first look.
struct Span {
    /// Numbers of the elements that the scripts made.
    made: BTreeMap<i64, usize>,
    /// The first of these layouts: elements with transitions, and all without
    /// a box.
    first: BTreeMap<usize, ComputedStyle>,
    hidden: BTreeSet<usize>,
}

pub(crate) struct Measured {
    span: Span,
    /// Styles of the last one.
    last: Arc<Vec<ComputedStyle>>,
    /// Transitions between the first and the last one.
    pub(crate) between: Vec<super::ActiveTransition>,
    /// Nodes from here on are new and have other numbers in the copy.
    first_new: usize,
    made: BTreeMap<usize, usize>,
}

impl Measured {
    fn number(&self, id: usize) -> Option<usize> {
        if id < self.first_new { Some(id) } else { self.made.get(&id).copied() }
    }

    pub(crate) fn first(&self, id: usize) -> Option<&ComputedStyle> {
        self.span.first.get(&self.number(id)?)
    }

    pub(crate) fn first_displays(&self, id: usize) -> bool {
        self.number(id).is_some_and(|id| !self.span.hidden.contains(&id))
    }

    pub(crate) fn last(&self, id: usize) -> Option<&ComputedStyle> {
        self.last.get(self.number(id)?)
    }
}

impl super::JsRuntime {
    /// Call this once the changes of the script are part of the document,
    /// which had `first_new` nodes before.
    pub(crate) fn take_measured(&mut self, first_new: usize) -> Option<Measured> {
        let slot = self.layout_copy.clone();
        let mut slot = slot.try_borrow_mut().ok()?;
        let copy = slot.as_mut()?;
        let span = copy.span.take()?;
        let mut numbers = BTreeMap::new();
        let mut made = BTreeMap::new();
        for (&script, &id) in &span.made {
            if let Some(real) = self.resolve_style_node(script) {
                made.insert(real, id);
                numbers.insert(id, real);
            }
        }
        let between = core::mem::take(&mut copy.view.js_runtime.active_transitions).into_iter().filter_map(|mut transition| {
            if transition.node_id >= first_new {
                transition.node_id = *numbers.get(&transition.node_id)?;
            }
            Some(transition)
        }).collect();
        Some(Measured { span, last: copy.view.prev_styles.clone(), between, first_new, made })
    }
}

static TOTAL_MS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Time spent on layouts that scripts asked for, for measurements.
pub fn total_ms() -> u32 {
    TOTAL_MS.load(core::sync::atomic::Ordering::Relaxed)
}

/// Progress within one script turn.
#[derive(Default)]
pub(super) struct Turn {
    pub(super) owner: Option<Owner>,
    pub(super) seed: Option<Arc<Seed>>,
    pub(super) document: Option<libjs::JsValue>,
    pub(super) slot: Slot,
    /// The committed document has changes its last layout does not include.
    pub(super) stale: bool,
    /// Counts the changes of the committed document.
    pub(super) commit: u64,
    pub(super) spent_ms: u32,
    pub(super) synced: bool,
    pub(super) applied: usize,
    pub(super) ids: BTreeMap<i64, usize>,
    /// Left and top offsets of elements the script scrolled in this turn.
    pub(super) scrolled: Vec<(i64, [i32; 2])>,
}

/// A page with more nodes keeps the values of its last layout.
const NODE_LIMIT: usize = 40_000;
/// Scripts that change and measure in turns must not stop the page.
const TIME_LIMIT_MS: u32 = 400;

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

/// Make `copy` equal to `dom`. Node numbers are the same in both.
fn synchronize(copy: &mut Dom, dom: &Dom) {
    copy.nodes.truncate(dom.nodes.len());
    for (id, node) in dom.nodes.iter().enumerate() {
        let mark = dom.nodes.marks()[id];
        if copy.nodes.marks().get(id) == Some(&mark) {
            continue;
        }
        if id == copy.nodes.len() {
            copy.add_node(node.node_type.clone(), None);
        }
        if !same_node(&copy.nodes[id].node_type, &node.node_type) {
            copy.set_node_type(id, node.node_type.clone());
        }
        let target = &mut copy.nodes[id];
        target.parent = node.parent;
        if target.children != node.children {
            target.children.clone_from(&node.children);
        }
        copy.nodes.set_mark(id, mark);
    }
    copy.has_doctype = dom.has_doctype;
    copy.legacy_doctype = dom.legacy_doctype;
    copy.modal_dialogs.clone_from(&dom.modal_dialogs);
}

fn affects_layout(change: &DomMutation) -> bool {
    !matches!(
        change,
        DomMutation::SetCookie { .. }
            | DomMutation::SetScrollTop { .. }
            | DomMutation::SetScrollLeft { .. }
            | DomMutation::FormSubmit { .. }
            | DomMutation::FormReset { .. }
            | DomMutation::ChooseFiles { .. }
    )
}

fn replace_children(dom: &mut Dom, parent: usize, html: &str) {
    for child in dom.nodes[parent].children.clone() {
        dom.remove_child(parent, child);
    }
    if !html.is_empty() {
        dom.adopt_children_from(parent, &crate::html::parse_fragment(html));
    }
}

fn apply(dom: &mut Dom, change: &DomMutation, resolve: impl Fn(&i64) -> Option<usize>) -> Option<()> {
    use DomMutation::*;
    match change {
        PromoteDialog { node_id } => {
            let id = resolve(node_id)?;
            dom.modal_dialogs.retain(|&other| other != id);
            dom.modal_dialogs.push(id);
        }
        SetAttribute { node_id, name, value } => dom.set_attr(resolve(node_id)?, name, value),
        RemoveAttribute { node_id, name } => dom.remove_attr(resolve(node_id)?, name),
        SetTextContent { node_id, text } => dom.set_text(resolve(node_id)?, text),
        AppendChild { parent_id, child_id } => dom.append_child(resolve(parent_id)?, resolve(child_id)?),
        RemoveChild { parent_id, child_id } => dom.remove_child(resolve(parent_id)?, resolve(child_id)?),
        InsertBefore { parent_id, new_child_id, ref_child_id } => {
            let (parent, child) = (resolve(parent_id)?, resolve(new_child_id)?);
            match resolve(ref_child_id) {
                Some(reference) => dom.insert_before(parent, child, reference),
                None => dom.append_child(parent, child),
            }
        }
        ReplaceChild { parent_id, new_child_id, old_child_id } => {
            let (parent, new, old) = (resolve(parent_id)?, resolve(new_child_id)?, resolve(old_child_id)?);
            if new != old && dom.get(old).parent == Some(parent) {
                dom.insert_before(parent, new, old);
                if dom.get(new).parent == Some(parent) {
                    dom.remove_child(parent, old);
                }
            }
        }
        RemoveNode { node_id } => {
            let id = resolve(node_id)?;
            dom.remove_child(dom.nodes.get(id)?.parent?, id);
        }
        SetInnerHTML { node_id, html } => replace_children(dom, resolve(node_id)?, html),
        SetOuterHTML { node_id, html } => {
            let id = resolve(node_id)?;
            let parent = dom.nodes.get(id)?.parent?;
            let at = dom.nodes[parent].children.iter().position(|&child| child == id)?;
            dom.remove_child(parent, id);
            let before = dom.nodes[parent].children.len();
            dom.adopt_children_from(parent, &crate::html::parse_fragment(html));
            let added = dom.nodes[parent].children.split_off(before);
            dom.nodes[parent].children.splice(at..at, added);
        }
        SetStyleProperty { node_id, property, value } => {
            let id = resolve(node_id)?;
            let style = crate::css::update_inline_style(dom.attr(id, "style").unwrap_or(""), property, value);
            dom.set_attr(id, "style", &style);
        }
        _ => {}
    }
    Some(())
}

/// Whether `apply` would leave the document as it is. Libraries often set
/// the same size again before they measure.
fn is_idle(dom: &Dom, change: &DomMutation, resolve: impl Fn(&i64) -> Option<usize>) -> bool {
    use DomMutation::*;
    match change {
        SetAttribute { node_id, name, value } => {
            resolve(node_id).is_some_and(|id| dom.attr(id, name) == Some(value.as_str()))
        }
        RemoveAttribute { node_id, name } => {
            resolve(node_id).is_some_and(|id| dom.tag(id).is_some() && dom.attr(id, name).is_none())
        }
        SetStyleProperty { node_id, property, value } => resolve(node_id).is_some_and(|id| {
            let style = dom.attr(id, "style").unwrap_or("");
            crate::css::update_inline_style(style, property, value) == style
        }),
        other => !affects_layout(other),
    }
}

impl DomBridge {
    /// The number a node has in `geometry`.
    pub(super) fn geometry_id(&self, id: i64) -> Option<usize> {
        self.resolve_node_id(id).or_else(|| self.forced.ids.get(&id).copied())
    }

    /// Computed value of a custom property.
    pub(super) fn variable(&mut self, id: i64, name: &str) -> Option<alloc::string::String> {
        if let Some(value) = self.new_style(id).and_then(|style| style.variable(name)) {
            return Some(value);
        }
        if self.style_pending(id) {
            return None;
        }
        if let Some(known) = self.geometry_id(id).filter(|&id| id < self.geometry.controls.len()) {
            return self.with_layout_dom(|dom| {
                crate::style::custom_property_value(name, dom, known, &self.geometry.variables)
            });
        }
        // A new element inherits from the nearest one with a layout.
        let mut node = id;
        let id = loop {
            match self.resolve_node_id(node) {
                Some(known) if known < self.geometry.controls.len() => break known,
                Some(known) => node = self.dom().nodes.get(known)?.parent? as i64,
                None => node = self.snapshot_parent(node)?,
            }
        };
        let dom = self.dom();
        crate::style::custom_property_value(name, dom, id, &self.geometry.variables)
    }

    /// `geometry` includes all changes, so an element that is missing there
    /// has no box.
    pub(super) fn layout_is_current(&self) -> bool {
        self.forced.owner.is_some()
            && !self.geometry.controls.is_empty()
            && self.forced.spent_ms <= TIME_LIMIT_MS
            && self.dom().nodes.len() <= NODE_LIMIT
    }

    /// The number scripts use for a node of `geometry`.
    pub(super) fn script_id(&self, id: usize) -> i64 {
        self.forced.ids.iter().find(|(_, copy)| **copy == id).map_or(id as i64, |(virtual_id, _)| *virtual_id)
    }

    /// The document that `geometry` describes: the copy with the changes of
    /// this turn, or the committed one.
    pub(super) fn with_layout_dom<R>(&self, read: impl FnOnce(&Dom) -> R) -> R {
        if let Ok(slot) = self.forced.slot.try_borrow() {
            if let Some(copy) = slot.as_ref().filter(|copy| Arc::ptr_eq(&copy.view.js_runtime.geometry, &self.geometry)) {
                if let Some(dom) = &copy.view.dom_val {
                    return read(dom);
                }
            }
        }
        read(self.dom())
    }

    /// The script changed the inline style and no layout has seen it.
    pub(super) fn style_pending(&self, id: i64) -> bool {
        let seen = if self.forced.owner.is_some() { self.forced.applied.min(self.mutations.len()) } else { 0 };
        self.mutations[seen..].iter().any(|change| match change {
            DomMutation::SetStyleProperty { node_id, .. } => *node_id == id,
            DomMutation::SetAttribute { node_id, name, .. } => *node_id == id && name == "style",
            _ => false,
        })
    }

    /// Bring `geometry` up to date with everything the script did so far.
    pub(super) fn update_layout(&mut self) {
        let Some(owner) = self.forced.owner.clone() else { return };
        if self.mutations.len() < self.forced.applied {
            // Committed in between. The document contains the changes now.
            self.forced.synced = false;
            self.forced.stale = true;
            self.forced.applied = 0;
            self.forced.commit += 1;
            if let Some(copy) = self.forced.slot.borrow_mut().as_mut() {
                copy.span = None;
            }
        }
        let changed = self.mutations[self.forced.applied..].iter().any(affects_layout);
        if !changed && (self.forced.synced || !self.forced.stale)
            || self.dom().nodes.len() > NODE_LIMIT
            || self.forced.spent_ms > TIME_LIMIT_MS
        {
            return;
        }
        let started = anyos_std::sys::uptime_ms();
        let seed = self.forced.seed.take();
        let Ok(copy) = self.forced.slot.clone().try_borrow_mut().map(|mut slot| slot.take()) else { return };
        let page = match &owner {
            // SAFETY: the frame owns this runtime and stays in its box while
            // a script runs. Only fields apart from the runtime are touched.
            Owner::Frame(frame) => Arc::new(unsafe { &**frame }.layout_source(None)),
            Owner::Page(page) => page.clone(),
        };
        let mut copy = copy
            .filter(|copy| (copy.view.viewport_width, copy.view.viewport_height) == page.viewport
                && copy.view.current_url == page.url)
            .unwrap_or_else(|| {
                let mut view = Box::new(WebView::new_headless(page.viewport.0 as u32, page.viewport.1));
                view.current_url = page.url.clone();
                view.skip_progressive_layout = true;
                if let Some(seed) = &seed {
                    view.plant(seed);
                }
                Copy { view, images: None, commit: None, span: None }
            });
        if !self.forced.synced && !changed && copy.commit == Some(self.forced.commit) {
            // An earlier turn already asked for this state.
            self.geometry = copy.view.js_runtime.geometry.clone();
            self.forced.synced = true;
            self.forced.ids.clear();
            *self.forced.slot.borrow_mut() = Some(copy);
            return;
        }
        let view = &mut copy.view;
        let held = &view.external_sheets;
        if held.len() != page.sheets.len() || held.iter().zip(&page.sheets).any(|(a, b)| !Arc::ptr_eq(a, b)) {
            view.external_sheets = page.sheets.clone();
            view.prepared_stylesheets = None;
            view.keyframes_dirty = true;
        }
        view.set_preloaded_sheets(page.preloaded.clone());
        view.scroll_gutter = page.scroll_gutter;
        view.web_fonts = page.web_fonts.clone();
        view.system_fonts = page.system_fonts.clone();
        view.selector_state = page.selector_state;
        view.scroll_offsets.clone_from(&page.scroll_offsets);
        view.anim_overrides.clone_from(&page.anim_overrides);
        let mut dom = view.dom_val.take().unwrap_or_else(Dom::new);
        dom.viewport = (page.viewport.0, page.viewport.1 as i32);
        dom.gutter = view.gutter();
        // The last pass of this turn, or the page itself, already measured
        // everything before the queued changes.
        let known = self.forced.synced || !self.forced.stale;
        if !self.forced.synced {
            synchronize(&mut dom, self.dom());
            self.forced.synced = true;
            self.forced.ids.clear();
        }
        let changed = self.apply_queued(&mut dom);
        copy.commit = (self.forced.applied == 0).then_some(self.forced.commit);
        if known && !changed {
            view.dom_val = Some(dom);
            *self.forced.slot.borrow_mut() = Some(copy);
            return;
        }

        view.inline_style_cache.clear();
        view.inline_sheets_dirty = true;
        let made: BTreeMap<usize, i64> = self.forced.ids.iter().map(|(&script, &id)| (id, script)).collect();
        for id in 0..dom.nodes.len() {
            // Rules edited by script belong to the wrapper of the style or link
            // element, adopted sheets to that of the shadow root.
            if matches!(dom.tag(id), Some(Tag::Style | Tag::Link)) || dom.is_shadow_root(id) {
                let script = made.get(&id).copied().unwrap_or(id as i64);
                if let Some(wrapper) = self.element_wrappers.get(&script) {
                    view.js_runtime.element_wrappers.insert(id as i64, wrapper.clone());
                }
            }
        }
        view.js_runtime.sheet_document = self.forced.document.clone();
        // Only the cascade keeps the old styles, so it can change them in
        // place. Any other owner makes it copy those of the whole page.
        view.prev_styles = Default::default();
        view.resolved_styles_cache = Default::default();
        view.js_runtime.active_animations.clear();
        view.js_runtime.completed_animations.clone_from(&self.completed_animations);
        if let Some(images) = &page.images {
            if !copy.images.as_ref().is_some_and(|known| Arc::ptr_eq(known, images)) {
                view.images = crate::ImageCache::with_sizes(images);
                copy.images = Some(images.clone());
            }
        }
        // The last result is replaced below. While both sides hold it, the
        // layout would have to fill a copy.
        self.geometry = Default::default();
        // SAFETY: see above.
        let lender = match owner {
            Owner::Frame(frame) => Some(unsafe { &mut *frame }),
            Owner::Page(_) => None,
        };
        if let Some(frame) = lender {
            core::mem::swap(&mut view.images, &mut frame.images);
            view.layout_document(&dom, None, false);
            core::mem::swap(&mut view.images, &mut frame.images);
        } else {
            view.layout_document(&dom, None, false);
        }
        // The copy outlives the turn and must not hold on to its objects.
        view.js_runtime.element_wrappers = Default::default();
        view.js_runtime.sheet_document = None;
        view.dom_val = Some(dom);
        if let Some(span) = &mut copy.span {
            span.made.clone_from(&self.forced.ids);
        } else {
            // From here to the previous layout is up to the page.
            view.js_runtime.active_transitions.clear();
            let mut span = Span { made: self.forced.ids.clone(), first: BTreeMap::new(), hidden: BTreeSet::new() };
            for (id, style) in view.prev_styles.iter().enumerate() {
                if style.display == Display::None {
                    span.hidden.insert(id);
                } else if style.effects.transitions.iter().any(|known| known.duration_ms != 0) {
                    span.first.insert(id, style.clone());
                }
            }
            copy.span = Some(span);
        }
        self.geometry = view.js_runtime.geometry.clone();
        *self.forced.slot.borrow_mut() = Some(copy);
        let took = anyos_std::sys::uptime_ms().wrapping_sub(started) as u32;
        self.forced.spent_ms += took;
        TOTAL_MS.fetch_add(took, core::sync::atomic::Ordering::Relaxed);
        #[cfg(feature = "host")]
        if std::env::var_os("LIBWEBVIEW_TIMING").is_some() {
            std::eprintln!("[webview] layout for script: {} ms, {} in this turn", anyos_std::sys::uptime_ms().wrapping_sub(started), self.forced.spent_ms);
        }
    }

    /// Whether the queued changes made a difference.
    fn apply_queued(&mut self, dom: &mut Dom) -> bool {
        let mut changed = false;
        let queued: &[DomMutation] = &self.mutations[self.forced.applied..];
        for change in queued {
            let (id, node) = match change {
                DomMutation::CreateElement { virtual_id, tag } =>
                    (*virtual_id, virtual_element_type(tag, self.virtual_nodes.find(*virtual_id).map(|node| node.attrs.clone()).unwrap_or_default())),
                DomMutation::CreateTextNode { virtual_id, text } => (*virtual_id, NodeType::Text(text.clone())),
                DomMutation::CreateComment { virtual_id, text } => (*virtual_id, NodeType::Comment(text.clone())),
                _ => continue,
            };
            let copy = dom.add_node(node, None);
            self.forced.ids.insert(id, copy);
        }
        for change in queued {
            // Numbers such as -9999 stand for a missing node.
            let count = dom.nodes.len();
            let resolve = |&id: &i64| self.geometry_id(id).filter(|&id| id < count);
            if !is_idle(dom, change, resolve) {
                changed = true;
                let _ = apply(dom, change, resolve);
            }
        }
        self.forced.applied = self.mutations.len();
        changed
    }
}

#[cfg(test)]
mod tests {
    use crate::WebView;

    impl WebView {
        /// Drop the copy, so that the next measurement makes a new one.
        fn forget_copy(&mut self) {
            *self.js_runtime.layout_copy.borrow_mut() = None;
        }
    }

    // Tests compare every style and box that a pass takes over with a new one.
    #[test]
    fn first_layout_builds_on_the_page() {
        let mut page = WebView::new_headless(500, 400);
        page.set_html(
            "<style>.a{float:left;width:80px}.b{display:flex;gap:3px}.c{position:absolute;right:0}\
             .d{display:none}.b>.a{color:red}.e::before{content:'x '}.a+p{padding:4px}</style>\
             <style id=s>.f{width:50%}</style><body><div id=r></div><script>var ready=1</script>",
        );
        page.eval_js_for_devtools(
            "var r=document.getElementById('r'),seed=5,all=[];\
             function rnd(n){seed=(seed*1103515245+12345)%2147483648;return Math.floor(seed/65536)%n}\
             function make(d){var e=document.createElement(['div','p','ol','li','a','span'][rnd(6)]);\
               e.className='abcdef'[rnd(6)];e.appendChild(document.createTextNode('word '.repeat(rnd(9))));\
               all.push(e);for(var i=0;d&&i<3;i++)e.appendChild(make(d-1));return e}\
             for(var i=0;i<5;i++)r.appendChild(make(3));\
             function sum(){var t='';for(var e of all){var b=e.getBoundingClientRect();t+=[b.x,b.y,b.width,b.height,getComputedStyle(e).color]+';'}return t}\
             function step(n){var e=all[rnd(all.length)];switch(rnd(6)){\
               case 0:e.className='abcdef'[rnd(6)];break;case 1:e.firstChild.data='other text '+rnd(99);break;\
               case 2:e.appendChild(make(1));break;case 3:e.style.height=rnd(90)+'px';break;\
               case 4:document.getElementById('s').textContent='.f{width:'+rnd(90)+'%}';break;\
               case 5:r.insertBefore(make(1),r.firstChild)}return sum()}",
        );
        page.relayout();
        let mut shared = 0;
        for step in 0..150 {
            page.forget_copy();
            page.eval_js_for_devtools("var seen=step()");
            shared += page.js_runtime.layout_copy.borrow().as_ref()
                .is_some_and(|copy| copy.view.style_reuse.last_pass().1.is_some()) as u32;
            page.relayout();
            page.eval_js_for_devtools("var now=sum()");
            let [seen, now] = ["seen", "now"].map(|name| page.js_runtime.engine.get_global(name).to_js_string());
            assert!(seen.len() > 1000 && seen == now, "step {step}");
        }
        assert!(shared > 100, "{shared}");
    }
}
