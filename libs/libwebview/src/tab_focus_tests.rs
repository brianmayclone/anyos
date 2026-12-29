//! Keyboard navigation through the rendered document, without native controls.
use crate::{js::EventData, WebView};

fn tab(reverse: bool) -> EventData {
    EventData::Keyboard {
        key: "Tab".into(),
        code: "Tab".into(),
        key_code: 9,
        which: 9,
        char_code: 0,
        ctrl_key: false,
        shift_key: reverse,
        alt_key: false,
        meta_key: false,
        repeat: false,
        is_composing: false,
    }
}

fn focused(page: &mut WebView, id: &str) {
    let node = page.find_node_by_id(id).unwrap();
    assert_eq!(page.selector_state.focus_visible_node, Some(node), "{id}");
    let dom = page.dom_val.as_ref().unwrap();
    assert_eq!(page.js_runtime.keyboard_target(dom), Some(node), "{id}");
}

#[test]
fn tab_visits_eligible_nodes_in_both_directions_without_clicking() {
    let mut page = WebView::new_headless(640, 480);
    page.set_html_no_js(
        r#"<body>
        <button id="ordinary">First in markup</button>
        <button tabindex="-1">Skipped</button>
        <button tabindex="1" disabled>Disabled</button>
        <a id="link" href="/local" tabindex="2">Link</a>
        <a>Anchor without a destination</a>
        <input type="hidden" tabindex="1">
        <div inert><button>Inert</button></div>
        <button style="visibility:hidden">Invisible</button>
        <div style="display:none"><input></div>
        <input id="field" type="text" tabindex="1">
        <div id="custom" tabindex="0">Custom</div>
        <button id="same" tabindex="2">Same priority as link</button>
        </body>"#,
    );
    page.execute_js(&[r#"
        document.addEventListener("click", () => console.log("unexpected activation"));
        document.getElementById("custom").addEventListener("blur", () => console.log("left last"));
        document.getElementById("field").addEventListener("blur", () => console.log("left first"));
    "#
    .into()]);
    let order = ["field", "link", "same", "ordinary", "custom"];
    for reverse in [false, true] {
        for i in 0..order.len() {
            let id = order[if reverse { order.len() - 1 - i } else { i }];
            assert!(!page.dispatch_canvas_key(true, tab(reverse)));
            focused(&mut page, id);
            assert!(!page.dispatch_canvas_key(false, tab(reverse)));
            focused(&mut page, id);
        }
        assert!(page.dispatch_canvas_key(true, tab(reverse)));
        assert_eq!(page.selector_state.focus_visible_node, None);
        let dom = page.dom_val.as_ref().unwrap();
        assert_eq!(page.js_runtime.keyboard_target(dom), dom.find_body());
    }
    assert_eq!(
        page.js_console().join("|"),
        "left first|left last|left last|left first"
    );
}

#[test]
fn cancelled_tab_stays_on_target_even_at_the_page_boundary() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><button id='a'>A</button><button id='b'>B</button></body>");
    page.execute_js(&[r#"
        document.getElementById("a").addEventListener("keydown", event => {
            if (event.key === "Tab") {
                console.log(document.activeElement.id, event.shiftKey);
                event.preventDefault();
            }
        });
    "#
    .into()]);
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "a");
    for reverse in [false, true] {
        assert!(!page.dispatch_canvas_key(true, tab(reverse)));
        assert!(!page.dispatch_canvas_key(false, tab(reverse)));
        focused(&mut page, "a");
    }
    assert_eq!(page.js_console().join("|"), "a false|a true");
}

#[test]
fn tab_stays_inside_modal_until_the_browser_boundary() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js(
        "<body><button>Outside</button><dialog><button id='inside'>Inside</button></dialog></body>",
    );
    page.execute_js(&["document.querySelector('dialog').showModal()".into()]);
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "inside");
    assert!(page.dispatch_canvas_key(true, tab(false)));
}

#[test]
fn tab_respects_focus_redirected_by_a_listener() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><button id='a'>First</button><button id='b'>Second</button></body>");
    page.execute_js(&["document.getElementById('a').addEventListener('focus', () => document.getElementById('b').focus())".into()]);
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "b");
    assert!(page.dispatch_canvas_key(true, tab(false)));
}

#[test]
fn boundary_blur_can_redirect_focus_in_both_directions() {
    for reverse in [false, true] {
        let mut page = WebView::new_headless(400, 240);
        page.set_html_no_js(
            "<body><button id='a'>First</button><button id='b'>Second</button></body>",
        );
        let (first, last) = if reverse { ("b", "a") } else { ("a", "b") };
        page.execute_js(&[format!("document.getElementById('{last}').addEventListener('blur', () => document.getElementById('{first}').focus())")]);
        for id in [first, last, first] {
            assert!(!page.dispatch_canvas_key(true, tab(reverse)));
            focused(&mut page, id);
        }
    }
}

#[test]
fn redirected_focus_reveals_nested_scroll_target() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><button id='a'>First</button><div id='pane' style='height:80px;overflow:auto'><div style='height:300px'></div><button id='b'>Second</button></div></body>");
    page.execute_js(&["document.getElementById('a').addEventListener('focus', () => document.getElementById('b').focus())".into()]);
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "b");
    page.execute_js(&["console.log(document.getElementById('pane').scrollTop > 0)".into()]);
    assert_eq!(page.js_console().join("|"), "true");
}

#[test]
fn edit_completion_can_disable_the_next_control() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><input id='first'><button id='skip'>Skip</button><button id='last'>Last</button></body>");
    page.execute_js(&["document.getElementById('first').addEventListener('change', () => document.getElementById('skip').setAttribute('disabled', ''))".into()]);
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "first");
    page.edited_node = page.find_node_by_id("first");
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "last");
}

#[test]
fn cancelled_tab_keeps_the_focus_chosen_by_keydown() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><input id='first'><button id='skip'>Skip</button><button id='last'>Last</button></body>");
    page.execute_js(&["document.getElementById('first').addEventListener('keydown', e => { e.preventDefault(); document.getElementById('last').focus() })".into()]);
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "first");
    assert!(!page.dispatch_canvas_key(true, tab(false)));
    focused(&mut page, "last");
}

fn activation_key(name: &str, value: u32) -> EventData {
    let mut event = tab(false);
    if let EventData::Keyboard {
        key,
        code,
        key_code,
        which,
        char_code,
        ..
    } = &mut event
    {
        *key = if name == "Space" { " " } else { name }.into();
        *code = name.into();
        *key_code = value;
        *which = value;
        *char_code = value;
    }
    event
}

fn space() -> EventData {
    activation_key("Space", 32)
}

fn enter() -> EventData {
    activation_key("Enter", 13)
}

fn buttons() -> WebView {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js(
        "<body><button id='a'>A</button><input id='b' type='button' value='B'></body>",
    );
    page.execute_js(&["document.addEventListener('click', e => console.log(e.target.id))".into()]);
    page
}

#[test]
fn buttons_click_on_enter_down_and_space_up_only() {
    let mut page = buttons();
    for id in ["a", "b"] {
        page.dispatch_canvas_key(true, tab(false));
        focused(&mut page, id);
        page.dispatch_canvas_key(false, enter());
        page.dispatch_canvas_key(false, space());
        assert!(page.js_console().is_empty());
        page.dispatch_canvas_key(true, enter());
        assert_eq!(page.js_console().join("|"), id);
        page.dispatch_canvas_key(false, enter());
        page.dispatch_canvas_key(true, space());
        assert_eq!(page.js_console().join("|"), id);
        page.dispatch_canvas_key(false, space());
        page.dispatch_canvas_key(false, space());
        assert_eq!(page.js_console().join("|"), format!("{id}|{id}"));
        page.clear_js_console();
    }
}

#[test]
fn cancelled_keys_do_not_click_buttons() {
    for (event, key) in [
        ("keydown", enter()),
        ("keydown", space()),
        ("keyup", space()),
    ] {
        let mut page = buttons();
        page.execute_js(&[format!(
            "document.addEventListener('{event}', e => {{ if (e.key !== 'Tab') e.preventDefault() }})"
        )]);
        for id in ["a", "b"] {
            page.dispatch_canvas_key(true, tab(false));
            focused(&mut page, id);
            page.dispatch_canvas_key(true, key.clone());
            page.dispatch_canvas_key(false, key.clone());
            assert!(page.js_console().is_empty(), "{event} on {id}");
        }
    }
}

#[test]
fn changing_focus_or_disabling_a_button_interrupts_activation() {
    let mut page = buttons();
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "a");
    page.dispatch_canvas_key(true, space());
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "b");
    page.dispatch_canvas_key(false, space());
    assert!(page.js_console().is_empty());
    page.dispatch_canvas_key(true, space());
    page.execute_js(&["document.getElementById('b').setAttribute('disabled', '')".into()]);
    page.dispatch_canvas_key(false, space());
    page.dispatch_canvas_key(true, enter());
    assert!(page.js_console().is_empty());
}

#[test]
fn choice_requires_space_press_and_release_on_the_same_target() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js(
        "<body><input type=checkbox id='first'><input type=checkbox id='second'></body>",
    );
    page.execute_js(&["document.addEventListener('click', e => console.log(e.target.id))".into()]);
    page.dispatch_canvas_key(true, tab(false));
    page.dispatch_canvas_key(false, space());
    page.dispatch_canvas_key(true, space());
    page.dispatch_canvas_key(true, tab(false));
    page.dispatch_canvas_key(false, space());
    page.dispatch_canvas_key(true, space());
    page.cancel_space_press();
    page.dispatch_canvas_key(false, space());
    assert!(page.js_console().is_empty());
    page.dispatch_canvas_key(true, space());
    page.dispatch_canvas_key(false, space());
    page.dispatch_canvas_key(false, space());
    assert_eq!(page.js_console().join("|"), "second");
}

#[test]
fn cancelling_either_space_event_prevents_choice_activation() {
    for name in ["keydown", "keyup"] {
        let mut page = WebView::new_headless(400, 240);
        page.set_html_no_js("<body><input type=checkbox id='box'></body>");
        page.execute_js(&[format!("document.addEventListener('{name}', e => {{ if(e.key === ' ') e.preventDefault() }}); document.addEventListener('click', () => console.log('unexpected'))")]);
        page.dispatch_canvas_key(true, tab(false));
        focused(&mut page, "box");
        page.dispatch_canvas_key(true, space());
        page.dispatch_canvas_key(false, space());
        assert!(page.js_console().is_empty(), "{name}");
    }
}

#[test]
fn keyboard_click_default_actions_are_cancellable() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js(
        "<body><form><button id='go'>Go</button><input id='reset' type='reset'></form></body>",
    );
    page.execute_js(&[r#"
        let cancel = true;
        document.addEventListener('click', e => {
            console.log(e.target.id, e.detail);
            if (cancel) e.preventDefault();
        });
        document.addEventListener('submit', e => {
            console.log('submit', e.submitter.id);
            e.preventDefault();
        });
        document.addEventListener('reset', e => { console.log('reset'); e.preventDefault() });
    "#
    .into()]);
    page.dispatch_canvas_key(true, tab(false));
    page.dispatch_canvas_key(true, enter());
    page.execute_js(&["cancel = false".into()]);
    page.dispatch_canvas_key(true, enter());
    page.dispatch_canvas_key(true, tab(false));
    page.dispatch_canvas_key(true, space());
    page.dispatch_canvas_key(false, space());
    assert_eq!(
        page.js_console().join("|"),
        "go 0|go 0|submit go|reset 0|reset"
    );
    assert!(page.drain_form_submits().is_empty());
}

#[test]
fn redirected_space_updates_focus_without_clicking_the_destination() {
    let mut page = buttons();
    page.dispatch_canvas_key(true, tab(false));
    page.execute_js(&[
        "document.getElementById('a').onkeydown = () => document.getElementById('b').focus()"
            .into(),
    ]);
    page.dispatch_canvas_key(true, space());
    focused(&mut page, "b");
    page.dispatch_canvas_key(false, space());
    assert!(page.js_console().is_empty());
    page.dispatch_canvas_key(true, enter());
    assert_eq!(page.js_console().join("|"), "b");
}

#[test]
fn enter_follows_a_focused_link_unless_cancelled_and_space_does_not_click() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><a id='link' href='#local'>Link</a></body>");
    page.execute_js(&["let cancel = true; document.addEventListener('click', e => {console.log(e.target.id); if(cancel)e.preventDefault()})".into()]);
    page.dispatch_canvas_key(true, tab(false));
    page.dispatch_canvas_key(true, space());
    page.dispatch_canvas_key(false, space());
    assert!(page.js_console().is_empty());
    page.dispatch_canvas_key(true, enter());
    assert_eq!(page.js_console().join("|"), "link");
    assert!(page.take_pending_navigation_requests().is_empty());
    page.execute_js(&["cancel = false".into()]);
    page.dispatch_canvas_key(true, enter());
    page.dispatch_canvas_key(false, enter());
    let requests = page.take_pending_navigation_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, "#local");
}

#[test]
fn disabled_fieldset_blocks_buttons_but_links_still_work() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><fieldset disabled><button>Skip</button><a id='go' href='#local'>Link</a></fieldset></body>");
    page.execute_js(&["document.addEventListener('click', e => console.log(e.target.id))".into()]);
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "go");
    page.dispatch_canvas_key(true, enter());
    assert_eq!(page.js_console().join("|"), "go");
    assert_eq!(page.take_pending_navigation_requests().len(), 1);
}
