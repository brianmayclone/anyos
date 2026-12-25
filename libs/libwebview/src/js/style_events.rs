//! Events of transitions and animations.
//! https://www.w3.org/TR/css-transitions-2/#transition-events
//! https://www.w3.org/TR/css-animations-1/#events
use alloc::string::String;

use super::{EventData, JsRuntime};
use crate::dom::{Dom, NodeId};

pub(super) struct StyleEvent {
    node: NodeId,
    event: &'static str,
    /// Property of a transition, name of an animation.
    name: String,
    /// Time that the effect has run, without its delay.
    elapsed_ms: u64,
}

/// Names from before the standard, for pages that only know these.
fn legacy(event: &str) -> Option<&'static str> {
    Some(match event {
        "transitionend" => "webkitTransitionEnd",
        "animationstart" => "webkitAnimationStart",
        "animationiteration" => "webkitAnimationIteration",
        "animationend" => "webkitAnimationEnd",
        _ => return None,
    })
}

/// How style sheets write the name of a property, from its Rust name.
pub(super) fn css_name(property: &crate::css::Property) -> String {
    let mut name = String::new();
    for ch in alloc::format!("{property:?}").chars() {
        if ch.is_ascii_uppercase() && !name.is_empty() {
            name.push('-');
        }
        name.push(ch.to_ascii_lowercase());
    }
    name
}

impl JsRuntime {
    /// Queue an event if anything listens for its kind.
    pub(super) fn note_style_event(&mut self, node: NodeId, event: &'static str, name: impl FnOnce() -> String, elapsed_ms: u64) {
        let known = |wanted: &str| self.event_listeners.iter().any(|listener| listener.event == wanted);
        if known(event) || legacy(event).is_some_and(known) {
            self.style_events.push_back(StyleEvent { node, event, name: name(), elapsed_ms });
        }
    }

    pub(super) fn deliver_style_event(&mut self, dom: &Dom) -> bool {
        let Some(StyleEvent { node, event, name, elapsed_ms }) = self.style_events.pop_front() else { return false };
        if node >= dom.nodes.len() {
            return true;
        }
        let transition = event.starts_with("transition");
        let data = EventData::Style { transition, name, elapsed_ms };
        for event in core::iter::once(event).chain(legacy(event)) {
            if self.has_event_listener_for_node_path(dom, node, event) {
                self.dispatch_event(dom, node, event, &data);
                break;
            }
        }
        true
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;
    use alloc::string::String;

    #[test]
    fn a_font_that_arrives_does_not_prevent_transitions() {
        let mut view = WebView::new_headless(300, 200);
        view.set_html("<!doctype html><style>#a{max-height:10px;transition:max-height .1s}</style><div id=a>x</div><script>var log=[];\
            document.addEventListener('transitionend',e=>log.push(e.propertyName))</script>");
        view.tick(20);
        view.eval_js_for_devtools("a.style.maxHeight='50px'");
        crate::bump_font_generation();
        for _ in 0..10 {
            view.tick(20);
        }
        view.eval_js_for_devtools("console.log('L'+log.join())");
        assert!(view.js_console().iter().any(|line| line.ends_with("Lmax-height")), "{:?}", view.js_console());
    }

    #[test]
    fn effects_report_their_start_and_end() {
        let mut view = WebView::new_headless(300, 200);
        view.set_html("<!doctype html><style>@keyframes k{from{opacity:0}to{opacity:1}}#a{max-height:10px;transition:max-height .1s}\
            .on{animation:k .05s 2}</style><div id=a></div><div id=b></div><p id=c></p><script>var log=[];\
            ['transitionrun','transitionstart','transitionend','animationstart','animationiteration','animationend'].forEach(n=>\
            document.addEventListener(n,e=>log.push(e.type+' '+(e.propertyName||e.animationName)+' '+e.elapsedTime+(e instanceof \
            (e.propertyName?TransitionEvent:AnimationEvent)))));c.addEventListener('webkitAnimationEnd',e=>log.push('old '+e.type))</script>");
        view.eval_js_for_devtools("a.style.maxHeight='50px';b.className='on'");
        for _ in 0..12 {
            view.tick(20);
        }
        view.eval_js_for_devtools("console.log('L'+log.sort().join(','))");
        let log: String = view.js_console().iter().rev().find_map(|line| line.split_once('L').map(|(_, rest)| rest.into())).unwrap();
        assert_eq!(log, "animationend k 0.1true,animationiteration k 0.05true,animationstart k 0true,\
            transitionend max-height 0.1true,transitionrun max-height 0true,transitionstart max-height 0true");
    }
}
