//! Radio groups in the page's sequential keyboard navigation.
use crate::{js::EventData, WebView};

fn radios(markup: &str) -> WebView {
    let mut page = WebView::new_headless(480, 240);
    page.set_html_no_js(&format!(
        "<body><button id='before'>Before</button>{markup}<button id='after'>After</button></body>"
    ));
    page.execute_js(&[r#"
        const events = [];
        for (const type of ['click', 'input', 'change']) {
            document.addEventListener(type, e => events.push(type + '-' + e.target.id));
        }
        function report() {
            const values = [...document.querySelectorAll('input')].map(r => +r.checked);
            console.log(values.join('') + '|' + events.join(','));
        }
    "#
    .into()]);
    page
}

fn press(page: &mut WebView, key: &str, expected: &str) {
    let (name, code) = match key {
        "Tab" | "Shift-Tab" => ("Tab", 9),
        "ArrowLeft" => (key, 37),
        "ArrowUp" => (key, 38),
        "ArrowRight" => (key, 39),
        "ArrowDown" => (key, 40),
        _ => panic!("unexpected key {key}"),
    };
    let event = EventData::Keyboard {
        key: name.into(),
        code: name.into(),
        key_code: code,
        which: code,
        char_code: 0,
        ctrl_key: false,
        shift_key: key == "Shift-Tab",
        alt_key: false,
        meta_key: false,
        repeat: false,
        is_composing: false,
    };
    for down in [true, false] {
        assert!(!page.dispatch_canvas_key(down, event.clone()), "{key}");
        let node = page.find_node_by_id(expected).unwrap();
        assert_eq!(
            page.selector_state.focus_visible_node,
            Some(node),
            "{key} {expected}"
        );
        assert_eq!(
            page.js_runtime
                .keyboard_target(page.dom_val.as_ref().unwrap()),
            Some(node)
        );
    }
}

fn report(page: &mut WebView, expected: &str) {
    page.execute_js(&["report()".into()]);
    assert_eq!(page.js_console().join("\n"), expected);
}

const GROUP: &str = "<input type=radio name=g id=a>\
    <input type=radio name=g id=b checked>\
    <input type=radio name=g id=skip disabled>\
    <input type=radio name=g id=c>";

#[test]
fn tab_visits_only_the_checked_radio_in_either_direction() {
    let mut page = radios(GROUP);
    for id in ["before", "b", "after"] {
        press(&mut page, "Tab", id);
    }
    for id in ["b", "before"] {
        press(&mut page, "Shift-Tab", id);
    }
    report(&mut page, "0100|");
}

#[test]
fn tab_enters_an_unchecked_group_from_the_nearest_end_without_selecting() {
    let mut page = radios("<input type=radio name=g id=a><input type=radio name=g id=b>");
    for id in ["before", "a", "after"] {
        press(&mut page, "Tab", id);
    }
    for id in ["a", "before"] {
        press(&mut page, "Shift-Tab", id);
    }
    report(&mut page, "00|");
    let mut fresh = radios("<input type=radio name=g id=a><input type=radio name=g id=b>");
    fresh.execute_js(&["document.getElementById('after').focus()".into()]);
    press(&mut fresh, "Shift-Tab", "b");
}

#[test]
fn tab_between_unselected_radios_remembers_focus_in_each_direction() {
    let markup =
        "<input type=radio name=g id=a><input type=checkbox id=b><input type=radio name=g id=c>";
    let mut page = radios(markup);
    for id in ["before", "a", "b", "after"] {
        press(&mut page, "Tab", id);
    }
    for id in ["b", "a", "before"] {
        press(&mut page, "Shift-Tab", id);
    }
    report(&mut page, "000|");
    for (prior, key, expected) in [
        ("", "Tab", "c"),
        ("", "Shift-Tab", "a"),
        ("a", "Tab", "after"),
        ("a", "Shift-Tab", "a"),
        ("c", "Tab", "c"),
        ("c", "Shift-Tab", "before"),
    ] {
        let mut fresh = radios(markup);
        if !prior.is_empty() {
            fresh.execute_js(&[format!("document.getElementById('{prior}').focus()")]);
        }
        fresh.execute_js(&["document.getElementById('b').focus()".into()]);
        press(&mut fresh, key, expected);
        report(&mut fresh, "000|");
    }
}

#[test]
fn checked_radio_behind_the_start_still_excludes_its_peer() {
    for (a, c, forward) in [("checked", "", true), ("", "checked", false)] {
        let mut page = radios(&format!(
            "<input type=radio name=g id=a {a}><input type=checkbox id=b><input type=radio name=g id=c {c}>",
        ));
        press(&mut page, "Tab", "before");
        if forward {
            press(&mut page, "Tab", "a");
        }
        press(&mut page, "Tab", "b");
        if forward {
            press(&mut page, "Tab", "after");
        } else {
            press(&mut page, "Shift-Tab", "before");
        }
    }
}

#[test]
fn remembered_radio_never_overrides_an_eligible_checked_peer() {
    for (key, target) in [("Shift-Tab", "a"), ("Tab", "after")] {
        let mut page = radios(
            "<input type=radio name=g id=a checked><input type=checkbox id=b><input type=radio name=g id=c>",
        );
        page.execute_js(&[
            "document.getElementById('c').focus();document.getElementById('b').focus()".into(),
        ]);
        press(&mut page, key, target);
        report(&mut page, "100|");
    }
}

#[test]
fn focus_on_newly_inserted_radio_is_remembered_after_committing_the_dom() {
    let mut page = radios("<input type=radio name=g id=a><input type=checkbox id=b>");
    page.execute_js(&["const c=document.createElement('input');
        c.setAttribute('type','radio'); c.setAttribute('name','g');
        document.body.insertBefore(c,document.getElementById('after'));
        c.focus(); document.getElementById('b').focus()"
        .into()]);
    press(&mut page, "Shift-Tab", "before");
    report(&mut page, "000|");
}

#[test]
fn arrows_wrap_skip_disabled_radios_and_move_the_tab_stop() {
    let mut page = radios(GROUP);
    press(&mut page, "Tab", "before");
    press(&mut page, "Tab", "b");
    press(&mut page, "ArrowRight", "c");
    press(&mut page, "ArrowDown", "a");
    press(&mut page, "ArrowLeft", "c");
    press(&mut page, "ArrowUp", "b");
    press(&mut page, "ArrowDown", "c");
    press(&mut page, "Tab", "after");
    press(&mut page, "Shift-Tab", "c");
    report(
        &mut page,
        "0001|click-c,input-c,change-c,click-a,input-a,change-a,click-c,input-c,change-c,\
         click-b,input-b,change-b,click-c,input-c,change-c",
    );
}

#[test]
fn cancelled_arrow_does_not_move_or_select() {
    let mut page = radios(GROUP);
    page.execute_js(&[
        "document.getElementById('b').addEventListener('keydown', e => e.preventDefault())".into(),
    ]);
    press(&mut page, "Tab", "before");
    press(&mut page, "Tab", "b");
    press(&mut page, "ArrowRight", "b");
    report(&mut page, "0100|");
}

#[test]
fn redirected_radio_focus_does_not_activate_the_abandoned_target() {
    let mut page = radios(GROUP);
    page.execute_js(&["document.getElementById('c').addEventListener('focus', () => document.getElementById('after').focus())".into()]);
    press(&mut page, "Tab", "before");
    press(&mut page, "Tab", "b");
    press(&mut page, "ArrowRight", "after");
    report(&mut page, "0100|");
}

#[test]
fn matching_names_in_different_forms_are_independent_radio_groups() {
    let mut page = radios(
        "<form><input type=radio name=g id=a><input type=radio name=g id=b checked></form>\
         <form><input type=radio name=g id=c checked><input type=radio name=g id=d></form>",
    );
    press(&mut page, "Tab", "before");
    press(&mut page, "Tab", "b");
    press(&mut page, "ArrowRight", "a");
    press(&mut page, "Tab", "c");
    press(&mut page, "ArrowLeft", "d");
    press(&mut page, "Tab", "after");
    report(
        &mut page,
        "1001|click-a,input-a,change-a,click-d,input-d,change-d",
    );
}

#[test]
fn explicit_form_owner_and_name_both_define_the_group() {
    let mut page = radios(
        "<form id=f><input type=radio name=g id=a checked><input type=radio name=h id=b checked></form>\
         <input type=radio name=g id=c form=f><input type=radio name=g id=d checked>",
    );
    press(&mut page, "Tab", "before");
    press(&mut page, "Tab", "a");
    press(&mut page, "ArrowRight", "c");
    press(&mut page, "Tab", "d");
    press(&mut page, "ArrowRight", "d");
    report(&mut page, "0111|click-c,input-c,change-c");
}

#[test]
fn mouse_down_focuses_the_checked_radio_unless_cancelled() {
    let mut page = radios(GROUP);
    let b = page.find_node_by_id("b").unwrap();
    let a = page.find_node_by_id("a").unwrap();
    page.execute_js(&[
        "document.getElementById('a').addEventListener('mousedown', e => e.preventDefault())"
            .into(),
    ]);
    for id in [b, a] {
        page.dispatch_mouse_input(Some(id), 1, 1, 0, Some(true));
        page.dispatch_mouse_input(Some(id), 1, 1, 0, Some(false));
    }
    press(&mut page, "ArrowRight", "c");
    report(&mut page, "0001|click-c,input-c,change-c");
}

#[test]
fn tab_can_leave_a_negative_tabindex_radio_after_arrow_navigation() {
    for (key, expected) in [("Tab", "after"), ("Shift-Tab", "before")] {
        let mut page = radios(
            "<input type=radio name=g id=a checked><input type=radio name=g id=b tabindex=-1>",
        );
        press(&mut page, "Tab", "before");
        press(&mut page, "Tab", "a");
        press(&mut page, "ArrowRight", "b");
        press(&mut page, key, expected);
    }
}

#[test]
fn cancelled_pointer_down_suppresses_radio_mouse_down_and_focus() {
    let mut page = radios(GROUP);
    press(&mut page, "Tab", "before");
    page.execute_js(&[
        "document.addEventListener('pointerdown', e => e.preventDefault());
         document.addEventListener('mousedown', () => console.log('unexpected'));
         document.addEventListener('mouseup', () => console.log('unexpected up'))"
            .into(),
    ]);
    let b = page.find_node_by_id("b").unwrap();
    page.dispatch_mouse_input(Some(b), 1, 1, 0, Some(true));
    page.dispatch_mouse_input(Some(b), 1, 1, 0, Some(false));
    assert_eq!(
        page.selector_state.focus_visible_node,
        page.find_node_by_id("before")
    );
    report(&mut page, "0100|");
}

#[test]
fn label_focus_precedes_forwarded_click_and_respects_cancellation_and_disabled() {
    let mut page = radios(
        "<label id=l for=b>Check</label><input id=b type=checkbox>\
         <label id=no for=c>Cancel</label><input id=c type=radio>\
         <label id=off for=d>Disabled</label><input id=d type=radio disabled>",
    );
    press(&mut page, "Tab", "before");
    page.execute_js(&[
        "document.getElementById('no').addEventListener('click', e => e.preventDefault());
         document.getElementById('b').addEventListener('click', () => events.push('active-' + document.activeElement.id))".into(),
    ]);
    for id in ["l", "no", "off"] {
        let label = page.find_node_by_id(id).unwrap();
        page.dispatch_click(Some(label), 1, 1, 0);
        let b = page.find_node_by_id("b");
        assert_eq!(
            page.js_runtime
                .focused_element(page.dom_val.as_ref().unwrap()),
            b
        );
        assert_eq!(page.selector_state.focused_node, b);
    }
    report(
        &mut page,
        "100|click-l,active-b,click-b,input-b,change-b,click-no,click-off",
    );
}

#[test]
fn label_cannot_activate_a_disabled_group_but_can_toggle_hidden_checkbox() {
    let mut page = radios(
        "<label id=l for=b>Check</label><fieldset disabled><input id=b type=checkbox></fieldset>\
         <label id=h for=c>Hidden</label><input id=c type=checkbox hidden>",
    );
    press(&mut page, "Tab", "before");
    for id in ["l", "h"] {
        let label = page.find_node_by_id(id).unwrap();
        page.dispatch_click(Some(label), 1, 1, 0);
        assert_eq!(
            page.selector_state.focused_node,
            page.find_node_by_id("before")
        );
    }
    report(&mut page, "01|click-l,click-h,click-c,input-c,change-c");
}

#[test]
fn cancelling_mouse_down_blocks_focus_while_cancelling_click_blocks_change() {
    let mut page = radios("<input id=c type=radio><input id=d type=checkbox>");
    press(&mut page, "Tab", "before");
    page.execute_js(&[
        "document.getElementById('c').addEventListener('mousedown', e => e.preventDefault());
         document.getElementById('d').addEventListener('click', e => e.preventDefault())"
            .into(),
    ]);
    for (id, expected) in [("c", "before"), ("d", "d")] {
        let hit = page.find_node_by_id(id);
        page.dispatch_mouse_input(hit, 1, 1, 0, Some(true));
        page.dispatch_mouse_input(hit, 1, 1, 0, Some(false));
        page.dispatch_click(hit, 1, 1, 0);
        assert_eq!(
            page.selector_state.focused_node,
            page.find_node_by_id(expected)
        );
    }
    report(&mut page, "10|click-c,input-c,change-c,click-d");
}
