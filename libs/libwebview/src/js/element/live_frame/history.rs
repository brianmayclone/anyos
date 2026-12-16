//! Reversible attribute changes during synchronous geometry reads.
//!
//! A menu or disclosure widget can repeatedly switch between two states in a
//! single script. Keep at most one previous *complete* layout, only between
//! geometry reads inside that batch. The live DOM and its JS identities are
//! never exchanged. Effects outside the attribute journal end the batch.

use crate::{
    dom::{Dom, NodeType},
    js::DomMutation,
    style::{ComputedStyle, PseudoStyles, SelectorState},
    LayoutBox, WebView,
};
use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};
use core::mem::{replace, swap};

struct Context {
    width: i32,
    height: u32,
    selectors: SelectorState,
    fonts: u64,
    styles: alloc::sync::Weak<Vec<ComputedStyle>>,
}

impl PartialEq for Context {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.selectors == other.selectors
            && self.fonts == other.fonts
            && self.styles.ptr_eq(&other.styles)
    }
}

impl Context {
    fn current(page: &WebView) -> Option<Self> {
        let dom = page.dom()?;
        let js = &page.js_runtime;
        // Don't retain a second tree for large, projected, or partially
        // laid out documents. Only fully resolved, stable styles qualify.
        // Keep the journal limited to one complete tree below the
        // projection threshold. A growing arena with detached nodes can
        // cross the initial style budget even when its layout is complete.
        if dom.nodes.len() >= super::PROJECTION_THRESHOLD
            || page.layout_root.is_none()
            || page.deferred_full_layout_pending
            || page.prepared_stylesheets.is_none()
            || !page.can_reuse_cached_styles_for_full_relayout(dom)
            || !Arc::ptr_eq(&page.prev_styles, &page.resolved_styles_cache)
            || !page.anim_overrides.is_empty()
            || !page.smooth_scrolls.is_empty()
            || !page.scroll_offsets.is_empty()
            || !js.active_animations.is_empty()
            || !js.completed_animations.is_empty()
            || !js.active_transitions.is_empty()
            || !js.active_style_animations.is_empty()
        {
            return None;
        }
        Some(Self {
            width: page.viewport_width,
            height: page.viewport_height,
            selectors: page.selector_state,
            fonts: crate::font_generation(),
            styles: Arc::downgrade(&page.resolved_styles_cache),
        })
    }
}

/// Save the exact ordered attributes of each touched node, including
/// duplicate names and casing. Never infer equality from a hash.
type Attributes = Vec<(usize, Vec<(String, String)>)>;

fn capture(page: &WebView) -> Option<Attributes> {
    let dom = page.dom()?;
    let mut before = Attributes::new();
    let mut remaining = 8192usize;
    for mutation in &page.js_runtime.mutations {
        let id = match mutation {
            DomMutation::SetAttribute { node_id, .. }
            | DomMutation::RemoveAttribute { node_id, .. }
            | DomMutation::SetStyleProperty { node_id, .. } => {
                page.js_runtime.resolve_style_node(*node_id)?
            }
            _ => return None,
        };
        if before.iter().any(|(node, _)| *node == id) {
            continue;
        }
        if before.len() >= 16 {
            return None;
        }
        let NodeType::Element { attrs, .. } = &dom.nodes.get(id)?.node_type else {
            return None;
        };
        let mut values = Vec::new();
        for attr in attrs {
            remaining = remaining.checked_sub(attr.name.len() + attr.value.len() + 1)?;
            values.push((attr.name.clone(), attr.value.clone()));
        }
        before.push((id, values));
    }
    before.sort_unstable_by_key(|(id, _)| *id);
    (!before.is_empty()).then_some(before)
}

struct Previous {
    before: Attributes,
    root: LayoutBox,
    styles: Arc<Vec<ComputedStyle>>,
    pseudo: PseudoStyles,
    geometry: Arc<Vec<Option<[i32; 4]>>>,
    background: u32,
    height: i32,
}

impl Previous {
    fn matches(&self, dom: &Dom, touched: &Attributes) -> bool {
        self.before.len() == touched.len()
            && self
                .before
                .iter()
                .zip(touched)
                .all(|((id, saved), (other, _))| {
                    if id != other {
                        return false;
                    }
                    let NodeType::Element { attrs, .. } = &dom.nodes[*id].node_type else {
                        return false;
                    };
                    attrs.len() == saved.len()
                        && attrs
                            .iter()
                            .zip(saved)
                            .all(|(a, (name, value))| a.name == *name && a.value == *value)
                })
    }
}

#[derive(Default)]
pub(super) struct History {
    last_read: Option<Context>,
    before: Option<Attributes>,
    previous: Option<Box<Previous>>,
}

impl History {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn begin(&mut self, page: &WebView) {
        // Only a single fully observed commit between geometry reads is
        // eligible. Multiple writes in the same commit are fine.
        if self.last_read.is_some()
            && self.before.is_none()
            && self.last_read == Context::current(page)
        {
            self.before = capture(page);
            if self.before.is_some() {
                return;
            }
        }
        self.clear();
    }

    /// Called only on a synchronous geometry read. A miss hands the old
    /// tree to the history immediately before layout would discard it.
    pub(super) fn exchange(&mut self, page: &mut WebView) -> bool {
        let Some(before) = self.before.take() else {
            return false;
        };
        if self.last_read != Context::current(page) {
            self.clear();
            return false;
        }
        if let Some(old) = &mut self.previous {
            if page.dom().is_some_and(|dom| old.matches(dom, &before)) {
                old.before = before;
                swap(&mut old.root, page.layout_root.as_mut().unwrap());
                swap(&mut old.styles, &mut page.resolved_styles_cache);
                swap(&mut old.pseudo, &mut page.resolved_pseudo_styles);
                swap(&mut old.geometry, &mut page.js_runtime.geometry);
                swap(&mut old.background, &mut page.bg_color_cached);
                swap(&mut old.height, &mut page.total_height_val);
                let styles = &page.resolved_styles_cache;
                page.js_runtime.start_animations(styles);
                page.js_runtime.start_transitions(&page.prev_styles, styles);
                page.prev_styles = styles.clone();
                return true;
            }
        }
        self.previous = None;
        self.previous = Some(Box::new(Previous {
            before,
            root: page.layout_root.take().unwrap(),
            styles: page.resolved_styles_cache.clone(),
            pseudo: replace(&mut page.resolved_pseudo_styles, PseudoStyles::empty(0)),
            geometry: page.js_runtime.geometry.clone(),
            background: page.bg_color_cached,
            height: page.total_height_val,
        }));
        false
    }

    pub(super) fn finish(&mut self, page: &WebView, fonts: u64) {
        self.last_read = Context::current(page);
        if self
            .last_read
            .as_ref()
            .is_none_or(|context| context.fonts != fonts)
        {
            self.clear();
        }
    }
}
