//! Pseudo-classes and pseudo-elements that a selector may name. One unknown
//! name makes the whole list invalid (Selectors 4, 3.9). Pages rely on that
//! for rules that are meant for a single browser.

/// Elements never match a pseudo-element, yet asking for one is no error.
pub(super) fn is_element(name: &str, function: bool) -> bool {
    if function {
        return matches!(name, "part" | "slotted" | "highlight" | "cue" | "picker" | "scroll-button"
            | "view-transition-group" | "view-transition-image-pair" | "view-transition-old" | "view-transition-new");
    }
    name.starts_with("-webkit-") || matches!(name, "before" | "after" | "first-line" | "first-letter" | "marker"
        | "placeholder" | "selection" | "backdrop" | "file-selector-button" | "cue" | "view-transition"
        | "details-content" | "spelling-error" | "grammar-error" | "target-text" | "search-text" | "checkmark"
        | "picker-icon" | "column" | "scroll-marker" | "scroll-marker-group")
}

/// Whether a pseudo-element, or else a pseudo-class, may stand after another
/// pseudo-element.
pub(super) fn may_follow(before: &str, element: bool, name: &str) -> bool {
    match before {
        "part" | "details-content" => true,
        "slotted" => element,
        "before" | "after" => element && name == "marker",
        "selection" => !element && name == "window-inactive",
        "first-line" | "first-letter" | "marker" | "placeholder" | "backdrop" | "cue" | "highlight"
        | "spelling-error" | "grammar-error" | "target-text" | "search-text" => false,
        _ => !element,
    }
}

/// States without a meaning here: nothing is ever in one of them.
pub(super) fn is_idle_state(name: &str) -> bool {
    matches!(name, "visited" | "hover" | "active" | "target" | "host" | "autofill" | "-webkit-autofill"
        | "fullscreen" | "-webkit-full-screen" | "-webkit-full-screen-ancestor" | "-webkit-drag"
        | "before" | "after" | "first-line" | "first-letter" | "open" | "user-valid" | "user-invalid"
        | "playing" | "paused" | "seeking" | "buffering" | "stalled" | "muted" | "volume-locked"
        | "picture-in-picture" | "interest-source" | "current" | "past" | "future" | "xr-overlay"
        | "active-view-transition"
        // Parts of a scroll bar.
        | "horizontal" | "vertical" | "window-inactive" | "start" | "end" | "corner-present" | "increment"
        | "decrement" | "double-button" | "single-button" | "no-button")
}

/// The same for names with an argument.
pub(super) fn is_idle_function(name: &str) -> bool {
    matches!(name, "host" | "host-context" | "dir" | "state" | "active-view-transition-type")
}

/// Whether a style sheet may use this list.
pub(crate) fn is_valid(list: &str) -> bool {
    super::Selector::new(list).is_valid()
}

#[test]
fn lists_are_valid_as_a_whole() {
    // The answers of Chrome.
    for list in ["p", "p::before", "::-webkit-foo", "::-webkit-scrollbar-thumb:hover", "::part(x):hover", "::slotted(p)::before",
        ":is(:foo, p)", ":host(.a)", ":open", "::selection:window-inactive", ":nth-child(-n + 3 of .a)", "&:hover", ".a:not(&)",
        "::view-transition-old(root)", "::-webkit-scrollbar-button:start:decrement", "::details-content", "*|p"] {
        assert!(is_valid(list), "{list}");
    }
    for list in ["p, _:-ms-fullscreen", ":-ms-input-placeholder", "::-moz-focus-inner, p", "p, :-moz-focusring", "::foo", ":foo(1)",
        ":not(:foo)", ":matches(p)", "p >", "> p", "p..a", "p,", "", "#1", "p!", "::before:hover", "::after p", "::after.a",
        ":not(::before)", "p::before::before", ":nth-child(x)", "a|p"] {
        assert!(!is_valid(list), "{list}");
    }
}
