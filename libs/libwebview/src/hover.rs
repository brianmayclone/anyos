//! Events of a mouse that moves: what it leaves and enters, in the order of
//! https://www.w3.org/TR/pointerevents3/ and https://www.w3.org/TR/uievents/.
use alloc::{string::String, vec::Vec};

use crate::{dom, js::{self, EventData}, WebView};

/// Where the mouse is, and what else its events tell.
#[derive(Clone, Copy)]
pub(super) struct MouseAt {
    pub x: i32,
    pub y: i32,
    pub scroll: i32,
    pub pressed: bool,
    /// Number of presses in a row at this place, 0 for a movement.
    pub clicks: u32,
}

impl MouseAt {
    /// `related` is the element the mouse came from or goes to.
    pub(super) fn mouse(&self, related: Option<usize>) -> EventData {
        EventData::Mouse {
            client_x: self.x as f64,
            client_y: self.y as f64,
            page_x: self.x as f64,
            page_y: (self.scroll + self.y) as f64,
            screen_x: self.x as f64,
            screen_y: self.y as f64,
            offset_x: 0.0,
            offset_y: 0.0,
            button: 0,
            buttons: self.pressed as u8,
            ctrl_key: false,
            shift_key: false,
            alt_key: false,
            meta_key: false,
            detail: self.clicks,
            related,
        }
    }

    pub(super) fn pointer(&self, changes_button: bool, related: Option<usize>) -> EventData {
        EventData::Pointer {
            client_x: self.x as f64,
            client_y: self.y as f64,
            page_x: self.x as f64,
            page_y: (self.scroll + self.y) as f64,
            screen_x: self.x as f64,
            screen_y: self.y as f64,
            pointer_id: 1,
            pointer_type: String::from("mouse"),
            pressure: if self.pressed { 0.5 } else { 0.0 },
            tilt_x: 0.0,
            tilt_y: 0.0,
            is_primary: true,
            button: if changes_button { 0 } else { -1 },
            buttons: self.pressed as u8,
            ctrl_key: false,
            shift_key: false,
            alt_key: false,
            meta_key: false,
            related,
        }
    }
}

/// The elements left and entered on the way from one target to another. The
/// innermost comes first. Common ancestors are left out.
fn crossed(dom: &dom::Dom, old: Option<usize>, new: Option<usize>) -> [Vec<usize>; 2] {
    let mut paths = [old, new].map(|mut node| {
        let mut path = Vec::new();
        while let Some(id) = node {
            let Some(n) = dom.nodes.get(id) else { break };
            if matches!(n.node_type, dom::NodeType::Element { .. }) && !dom.is_shadow_root(id) {
                path.push(id);
            }
            node = n.parent;
        }
        path
    });
    while !paths[0].is_empty() && paths[0].last() == paths[1].last() {
        paths.iter_mut().for_each(|path| {
            path.pop();
        });
    }
    paths
}

/// The page consists of several controls. This long after the mouse has left
/// one without entering another, it is outside of the page.
const GONE_AFTER_MS: u64 = 40;

impl WebView {
    pub(crate) fn dispatch_button_events(&mut self, target: Option<usize>, down: bool, at: MouseAt) -> bool {
        let (pointer_name, mouse_name) = if down { ("pointerdown", "mousedown") } else { ("pointerup", "mouseup") };
        let mut changed = false;
        if let Some(id) = target {
            if let Some(control) = down.then(|| self.press_control(id)).flatten() {
                if !self.dispatch_dom_event_and_apply(id, pointer_name, &at.pointer(true, None)) {
                    let mut pointer = self.js_runtime.mouse_pointer.get();
                    pointer.suppress_mouse = true;
                    self.js_runtime.mouse_pointer.set(pointer);
                } else if self.dispatch_dom_event_and_apply(id, mouse_name, &at.mouse(None)) {
                    self.focus_pressed_control(control);
                }
                return true;
            }
            changed |= self.dispatch_mouse_event_if_listened(id, pointer_name, &at.pointer(true, None));
        }
        if !down {
            let suppress_mouse = self.js_runtime.mouse_pointer.get().suppress_mouse;
            self.js_runtime.mouse_pointer.set(js::MousePointer::default());
            if suppress_mouse { return changed; }
        }
        if let Some(id) = target {
            changed |= self.dispatch_mouse_event_if_listened(id, mouse_name, &at.mouse(None));
        }
        changed
    }

    /// The mouse left the control it was over.
    pub fn mouse_left(&mut self) {
        self.mouse_gone = Some(0);
    }

    /// Returns whether it is not decided yet or something changed.
    pub(super) fn notice_mouse_gone(&mut self, delta_ms: u64) -> bool {
        let Some(waited) = self.mouse_gone.as_mut() else { return false };
        *waited += delta_ms;
        // A script may still own the document that hears the events.
        if *waited >= GONE_AFTER_MS && self.dom_val.is_some() {
            self.set_active_node(None);
            self.move_mouse(None, MouseAt { x: -1, y: -1, scroll: self.scroll_state_y(), pressed: false, clicks: 0 });
        }
        true
    }

    /// The mouse moved, and is now over `new`.
    pub(super) fn move_mouse(&mut self, new: Option<usize>, at: MouseAt) -> bool {
        self.mouse_gone = None;
        if self.dom_val.is_none() {
            // A script runs and owns the document. The next movement after
            // it still finds the borders that were crossed.
            return self.set_hovered_node(new);
        }
        let old = core::mem::replace(&mut self.mouse_over, new);
        let mut changed = false;
        if old == new {
            changed |= self.set_hovered_node(new);
        } else {
            changed |= self.cross_borders(old, new, "pointer", |related| at.pointer(false, related));
        }
        if let Some(id) = new {
            changed |= self.dispatch_mouse_event_if_listened(id, "pointermove", &at.pointer(false, None));
        }
        if old != new {
            changed |= self.cross_borders(old, new, "mouse", |related| at.mouse(related));
        }
        if let Some(id) = new.filter(|_| !self.js_runtime.mouse_pointer.get().suppress_mouse) {
            changed |= self.dispatch_mouse_event_if_listened(id, "mousemove", &at.mouse(None));
        }
        changed
    }

    /// Out, leave, over and enter of one kind. The page takes on its new
    /// state of `:hover` in between.
    fn cross_borders(
        &mut self,
        old: Option<usize>,
        new: Option<usize>,
        kind: &str,
        data: impl Fn(Option<usize>) -> EventData,
    ) -> bool {
        let names = ["out", "leave", "over", "enter"].map(|step| alloc::format!("{kind}{step}"));
        // Snapshot both paths before callbacks change the document.
        let listened = self.js_runtime.event_listeners.iter().any(|l| l.event == names[1] || l.event == names[3]);
        let [left, entered] = match &self.dom_val {
            Some(dom) if listened => crossed(dom, old, new),
            _ => Default::default(),
        };
        let mut changed = false;
        if let Some(id) = old {
            changed |= self.dispatch_mouse_event_if_listened(id, &names[0], &data(new));
        }
        for id in left {
            changed |= self.dispatch_mouse_event_if_listened(id, &names[1], &data(new));
        }
        changed |= self.set_hovered_node(new);
        if let Some(id) = new {
            changed |= self.dispatch_mouse_event_if_listened(id, &names[2], &data(old));
        }
        for id in entered.into_iter().rev() {
            changed |= self.dispatch_mouse_event_if_listened(id, &names[3], &data(old));
        }
        changed
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_leaves_the_page_after_a_moment_outside() {
        let mut view = WebView::new_headless(300, 200);
        view.set_html_no_js("<p>x</p>");
        let at = MouseAt { x: 1, y: 1, scroll: 0, pressed: false, clicks: 0 };
        view.move_mouse(Some(1), at);
        view.mouse_left();
        assert!(view.tick_visual_only(20) && view.selector_state.hovered_node == Some(1));
        // On to the next control of the same page.
        view.move_mouse(Some(1), at);
        view.tick_visual_only(100);
        assert_eq!(view.selector_state.hovered_node, Some(1));
        view.mouse_left();
        view.tick_visual_only(50);
        assert_eq!((view.selector_state.hovered_node, view.mouse_gone), (None, None));
    }

    #[test]
    fn the_mouse_crosses_borders_with_pointer_and_mouse_events() {
        let mut view = WebView::new_headless(300, 200);
        view.set_html("<!doctype html><div id=a><i id=b></i><b id=c></b></div><script>var log=[];\
            ['pointer','mouse'].forEach(k=>['over','enter','out','leave','move'].forEach(s=>[a,b,c].forEach(e=>\
            e.addEventListener(k+s,v=>{if(v.target==e)log.push(k[0]+s+' '+e.id+(v.relatedTarget?'<'+v.relatedTarget.id:''))}))));\
            b.onpointerenter=v=>log.push('on')</script>");
        let node = |view: &WebView, id: &str| {
            let dom = view.dom().unwrap();
            (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id))
        };
        let (b, c) = (node(&view, "b"), node(&view, "c"));
        let at = MouseAt { x: 1, y: 1, scroll: 0, pressed: false, clicks: 0 };
        let log = |view: &mut WebView| {
            view.eval_js_for_devtools("console.log('L'+log.splice(0).join(','))");
            view.js_console().iter().rev().find_map(|line| line.split_once('L').map(|(_, rest)| String::from(rest))).unwrap()
        };
        view.move_mouse(b, at);
        assert_eq!(log(&mut view), "pover b,penter a,penter b,on,pmove b,mover b,menter a,menter b,mmove b");
        view.move_mouse(c, at);
        assert_eq!(log(&mut view), "pout b<c,pleave b<c,pover c<b,penter c<b,pmove c,mout b<c,mleave b<c,mover c<b,menter c<b,mmove c");
        view.move_mouse(None, at);
        assert_eq!(log(&mut view), "pout c,pleave c,pleave a,mout c,mleave c,mleave a");
    }
}
