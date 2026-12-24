//! Transitions of properties that scripts set on elements.
use super::*;

impl WebView {
    /// Changes of a few properties are painted without a pass of the cascade,
    /// which is what starts transitions. Elements with one need that pass.
    pub(crate) fn with_transitions(&mut self, impact: MutationImpact, mutations: &[js::DomMutation]) -> MutationImpact {
        if !matches!(impact, MutationImpact::Paint | MutationImpact::LayoutReuseStyles) {
            return impact;
        }
        let changed = mutations.iter().filter_map(|change| match change {
            js::DomMutation::SetStyleProperty { node_id, property, .. } => Some((usize::try_from(*node_id).ok()?, property)),
            _ => None,
        });
        for (id, property) in changed.clone() {
            let Some(style) = self.resolved_styles_cache.get(id) else { continue };
            let property = property.trim();
            // Hiding a box ends the transitions within it.
            if property == "display" && !self.js_runtime.active_transitions.is_empty() {
                return MutationImpact::LayoutRestyle;
            }
            // A shorthand such as "margin" stands for its parts.
            let concerns = |name: &str| name == "all" || name.starts_with(property) || property.starts_with(name);
            if style.effects.transitions.iter().any(|known| known.duration_ms != 0 && concerns(&known.property)) {
                return MutationImpact::LayoutRestyle;
            }
        }
        self.patched_styles.extend(changed.map(|(id, _)| id));
        self.measured = None;
        impact
    }

    /// What the page showed before the next pass of the cascade.
    pub(crate) fn take_shown_styles(&mut self) -> Shown {
        Shown {
            known: self.style_reuse.previous().len().max(self.prev_styles.len()),
            measured: self.measured.take(),
            styles: core::mem::take(&mut self.patched_styles).into_iter()
                .filter_map(|id| Some((id, self.resolved_styles_cache.get(id)?.clone())))
                .collect(),
        }
    }
}

pub(crate) struct Shown {
    /// Styles that the last pass does not know about.
    styles: BTreeMap<usize, style::ComputedStyle>,
    /// Number of nodes with a style.
    known: usize,
    measured: Option<js::forced::Measured>,
}

impl Shown {
    /// `replaced` are the styles of the nodes that differ from `rest`.
    pub(crate) fn start_transitions(
        &self,
        runtime: &mut js::JsRuntime,
        dom: &dom::Dom,
        replaced: Option<&[(usize, style::ComputedStyle)]>,
        rest: &[style::ComputedStyle],
        now: &[style::ComputedStyle],
    ) {
        let mut old: BTreeMap<usize, &style::ComputedStyle> = replaced.unwrap_or_default().iter().map(|(id, style)| (*id, style)).collect();
        old.extend(self.styles.iter().map(|(id, style)| (*id, style)));
        let before = Look::Page { changed: &old, rest: &rest[..rest.len().min(self.known)] };
        if let Some(measured) = &self.measured {
            runtime.start_transitions(dom, 0..now.len(), before, Look::First(measured));
            for transition in &measured.between {
                runtime.start_transition(transition.clone());
            }
            runtime.start_transitions(dom, 0..now.len(), Look::Last(measured), Look::All(now));
        } else if replaced.is_some() {
            runtime.start_transitions(dom, old.keys().copied(), before, Look::All(now));
        } else {
            runtime.start_transitions(dom, 0..now.len(), before, Look::All(now));
        }
    }
}

/// Styles of the page at some moment.
#[derive(Clone, Copy)]
pub(crate) enum Look<'a> {
    All(&'a [style::ComputedStyle]),
    Page { changed: &'a BTreeMap<usize, &'a style::ComputedStyle>, rest: &'a [style::ComputedStyle] },
    /// The first and the last layout that a script asked for.
    First(&'a js::forced::Measured),
    Last(&'a js::forced::Measured),
}

impl<'a> Look<'a> {
    /// None for nodes that did not exist. `First` has only elements with
    /// transitions.
    pub(crate) fn style(&self, id: usize) -> Option<&'a style::ComputedStyle> {
        match *self {
            Look::All(styles) => styles.get(id),
            Look::Page { changed, rest } => rest.get(id).map(|style| changed.get(&id).copied().unwrap_or(style)),
            Look::First(measured) => measured.first(id),
            Look::Last(measured) => measured.last(id),
        }
    }

    /// Whether the node existed and has no `display: none`.
    pub(crate) fn displays(&self, id: usize) -> bool {
        match *self {
            Look::First(measured) => measured.first_displays(id),
            _ => self.style(id).is_some_and(|style| style.display != style::Display::None),
        }
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    /// Messages of a page after a script ran and half a second passed.
    fn run(body: &str, scripts: &[&str]) -> String {
        let mut view = WebView::new_headless(300, 200);
        view.set_html(&alloc::format!("<!doctype html><style>#a{{height:20px;transition:all .1s}}</style>{body}<script>var log=[];\
            document.addEventListener('transitionend',e=>log.push(e.target.id+' '+e.propertyName));\
            document.addEventListener('transitioncancel',e=>log.push('cancel '+e.target.id))</script>"));
        for script in scripts {
            view.eval_js_for_devtools(script);
            for _ in 0..12 {
                view.tick(20);
            }
        }
        view.eval_js_for_devtools("console.log('L'+log.join())");
        view.js_console().iter().rev().find_map(|line| line.split_once('L').map(|(_, rest)| rest.into())).unwrap()
    }

    #[test]
    fn styles_set_by_a_script_have_transitions() {
        for (scripts, wanted) in [
            (&["a.style.opacity=0"][..], "a opacity"),
            (&["a.style.transform='translateX(9px)'"], "a transform"),
            (&["a.style.height='50px'"], "a height"),
            (&["a.style.marginLeft='50px'"], "a margin-left"),
            // Without a transition the value is there at once, and the next
            // one starts from it.
            (&["a.style.transition='none'", "a.style.opacity=0", "a.style.transition='';a.style.opacity=1"], "a opacity"),
            (&["a.style.transition='none'", "a.style.opacity=0", "a.style.transition='';a.style.opacity=0"], ""),
        ] {
            assert_eq!(run("<div id=a>x</div>", scripts), wanted, "{scripts:?}");
        }
    }

    #[test]
    fn only_shown_elements_have_transitions() {
        for (body, scripts, wanted) in [
            ("<div id=a style='display:none;opacity:0'></div>", &["a.style.display='block';a.style.opacity=1"][..], ""),
            ("<div id=p style='display:none'><div id=a></div></div>", &["p.style.display='block';a.style.opacity=.5"], ""),
            ("<div id=a></div>", &["a.style.opacity=0;setTimeout(()=>a.style.display='none',40)"], "cancel a"),
            ("<div id=p><div id=a></div></div>", &["a.style.opacity=0;setTimeout(()=>p.style.display='none',40)"], "cancel a"),
        ] {
            assert_eq!(run(body, scripts), wanted, "{scripts:?}");
        }
    }

    #[test]
    fn none_takes_animations_away() {
        for (style, wanted) in [("", "a"), ("animation:none", ""), ("animation-name:none", "")] {
            let body = alloc::format!("<style>@keyframes k{{from{{opacity:0}}}}#a{{animation:k .1s}}</style><div id=a style='{style}'>x</div>");
            assert_eq!(run(&body, &["document.addEventListener('animationend',e=>log.push(e.target.id))"]), wanted, "{style}");
        }
    }

    #[test]
    fn measuring_ends_a_change() {
        let make = "a.style.transition='opacity .1s,height .1s';var n=a.cloneNode();n.id='n';n.style.opacity=0;a.after(n);";
        for (body, script, wanted) in [
            ("", "a.style.opacity=0;a.offsetHeight;a.style.opacity=1", "cancel a"),
            ("display:none;opacity:0", "a.style.display='block';a.offsetHeight;a.style.opacity=1", "a opacity"),
            ("", "a.style.height='0px';a.offsetHeight;a.style.height='50px'", "cancel a,a height"),
            // One element after the other.
            ("display:none;opacity:0", &alloc::format!("a.style.display='block';a.offsetHeight;a.style.opacity=1;{make}n.style.display='block';n.offsetHeight;n.style.opacity=1"),
                "a opacity,n opacity"),
            // Without the first one there is nothing to start from.
            ("", &alloc::format!("{make}n.offsetHeight;n.style.opacity=1"), "n opacity"),
            ("", &alloc::format!("{make}n.style.opacity=1"), ""),
            ("", &alloc::format!("{make}n.style.opacity=1;n.offsetHeight"), ""),
        ] {
            assert_eq!(run(&alloc::format!("<div id=a style='{body}'>x</div>"), &[script]), wanted, "{script}");
        }
    }
}
