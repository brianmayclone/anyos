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

fn edge_key(end: bool) -> EventData {
    let mut key = if end { activation_key("End", 35) } else { activation_key("Home", 36) };
    if let EventData::Keyboard { char_code, .. } = &mut key {
        *char_code = 0;
    }
    key
}

fn long_page(content: &str) -> WebView {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js(&format!("<!doctype html><body>{content}<div style='height:1000px'></div></body>"));
    page.relayout();
    assert!(page.total_height() > 240);
    page
}

#[test]
fn end_and_home_request_the_document_edges_once_on_keydown() {
    let mut page = long_page("");
    let bottom = page.total_height() - page.viewport_height() as i32;
    for (end, expected) in [(true, bottom), (false, 0)] {
        assert!(!page.dispatch_canvas_key(true, edge_key(end)));
        assert_eq!(page.take_page_scroll_request(), Some(expected));
        assert_eq!(page.take_page_scroll_request(), None);
        page.render_viewport_at(expected);
    }
}

#[test]
fn modified_composing_and_released_edge_keys_leave_the_page_in_place() {
    let mut page = long_page("");
    page.render_viewport_at(100);
    for end in [true, false] {
        page.dispatch_canvas_key(false, edge_key(end));
        assert_eq!(page.take_page_scroll_request(), None);
        for flag in 0..5 {
            let mut key = edge_key(end);
            if let EventData::Keyboard { ctrl_key, shift_key, alt_key, meta_key, is_composing, .. } = &mut key {
                *[ctrl_key, shift_key, alt_key, meta_key, is_composing][flag] = true;
            }
            page.dispatch_canvas_key(true, key);
            assert_eq!(page.take_page_scroll_request(), None, "end={end}, flag={flag}");
        }
    }
}

#[test]
fn cancelling_or_redirecting_end_prevents_the_default_scroll() {
    let mut page = long_page("<button id='next'>Next</button>");
    page.execute_js(&["let first=true; document.addEventListener('keydown', e => {
        console.log(e.key);
        if (first) { first=false; e.preventDefault() }
        else document.getElementById('next').focus()
    })".into()]);
    page.dispatch_canvas_key(true, edge_key(true));
    assert_eq!(page.take_page_scroll_request(), None);
    page.dispatch_canvas_key(true, edge_key(true));
    focused(&mut page, "next");
    assert_eq!(page.take_page_scroll_request(), None);
    assert_eq!(page.js_console().join("|"), "End|End");
}

#[test]
fn short_pages_and_focused_text_fields_do_not_request_page_scrolls() {
    let mut short = WebView::new_headless(400, 240);
    short.set_html_no_js("<!doctype html><body>Short</body>");
    short.relayout();
    assert!(short.total_height() <= 240);
    let mut form = long_page("<input id='edit' value='Text'>");
    form.dispatch_canvas_key(true, tab(false));
    focused(&mut form, "edit");
    for end in [true, false] {
        for page in [&mut short, &mut form] {
            page.dispatch_canvas_key(true, edge_key(end));
            assert_eq!(page.take_page_scroll_request(), None);
        }
    }
}

#[test]
fn punctuation_with_the_same_character_codes_does_not_scroll() {
    let mut page = long_page("");
    for (name, value) in [("#", 35), ("$", 36)] {
        page.dispatch_canvas_key(true, activation_key(name, value));
        assert_eq!(page.take_page_scroll_request(), None);
    }
}

#[test]
fn end_in_a_noneditable_child_scrolls_the_document() {
    let mut page = long_page("<div contenteditable><button id='b' contenteditable='false'>B</button></div>");
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "b");
    page.dispatch_canvas_key(true, edge_key(true));
    assert_eq!(page.take_page_scroll_request(), Some(page.total_height() - 240));
}

#[test]
fn end_in_editable_content_does_not_scroll_the_document() {
    let mut page = long_page("<div id='edit' contenteditable='true' tabindex='0'>Text</div>");
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "edit");
    page.dispatch_canvas_key(true, edge_key(true));
    assert_eq!(page.take_page_scroll_request(), None);
}

#[test]
fn end_and_home_scroll_the_focused_buttons_container_first() {
    let mut page = long_page("<div id='pane' style='height:80px;overflow:auto'>
        <div style='height:400px'><button id='inside'>Inside</button></div></div>");
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "inside");
    for end in [true, false] {
        page.dispatch_canvas_key(true, edge_key(end));
        assert_eq!(page.take_page_scroll_request(), None);
        page.execute_js(&["console.log(document.getElementById('pane').scrollTop)".into()]);
    }
    assert_eq!(page.js_console().join("|"), "320|0");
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

// Headless pages exercise the DOM events up to beforeinput. The native
// field's edit and subsequent input event are checked in the guest.
fn redirect_to_field(attributes: &str, on_down: &str, on_press: &str) -> WebView {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js(&format!(
        "<body><button id='start'>Start</button><input id='field' type='text' {attributes}>\
         <button id='other'>Other</button></body>"
    ));
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "start");
    page.execute_js(&[format!(
        r#"
        document.getElementById('start').addEventListener('keydown', e => {{
            document.getElementById('field').focus();
            {on_down}
        }});
        document.addEventListener('keypress', e => {{
            console.log('press', e.target.id, e.charCode);
            {on_press}
        }});
        document.addEventListener('beforeinput', e =>
            console.log('before', e.target.id, e.inputType, '[' + e.data + ']'));
        document.addEventListener('keyup', e => console.log('up', e.target.id));
        document.addEventListener('click', () => console.log('unexpected click'));
    "#
    )]);
    page
}

#[test]
fn printable_key_follows_keydown_focus_to_the_text_field() {
    let mut x = activation_key("x", 120);
    if let EventData::Keyboard {
        code,
        key_code,
        which,
        ..
    } = &mut x
    {
        *code = "KeyX".into();
        *key_code = 88;
        *which = 88;
    }
    for (event, text, value) in [(space(), " ", 32), (x, "x", 120)] {
        let mut page = redirect_to_field("", "", "");
        page.dispatch_canvas_key(true, event.clone());
        focused(&mut page, "field");
        page.dispatch_canvas_key(false, event);
        assert_eq!(
            page.js_console().join("|"),
            format!("press field {value}|before field insertText [{text}]|up field")
        );
    }
}

#[test]
fn cancelled_or_readonly_redirect_does_not_start_an_edit() {
    for (attributes, down, press, expected) in [
        ("", "e.preventDefault()", "", "up field"),
        ("", "", "e.preventDefault()", "press field 32|up field"),
        ("readonly", "", "", "press field 32|up field"),
    ] {
        let mut page = redirect_to_field(attributes, down, press);
        page.dispatch_canvas_key(true, space());
        focused(&mut page, "field");
        page.dispatch_canvas_key(false, space());
        assert_eq!(page.js_console().join("|"), expected);
    }
}

#[test]
fn leaving_the_field_during_keypress_prevents_edit_and_button_click() {
    let mut page = redirect_to_field("", "", "document.getElementById('other').focus()");
    page.dispatch_canvas_key(true, space());
    focused(&mut page, "other");
    page.dispatch_canvas_key(false, space());
    assert_eq!(page.js_console().join("|"), "press field 32|up other");
}

#[test]
fn returning_during_keypress_does_not_rearm_the_original_button() {
    for (event, code) in [(space(), 32), (enter(), 13)] {
        let mut page = redirect_to_field("", "", "document.getElementById('start').focus()");
        page.dispatch_canvas_key(true, event.clone());
        focused(&mut page, "start");
        page.dispatch_canvas_key(false, event);
        assert_eq!(
            page.js_console().join("|"),
            format!("press field {code}|up start")
        );
    }
}

#[test]
fn scripted_selection_uses_utf16_and_is_consumed_once() {
    let mut page = redirect_to_field("", "", "");
    let node = page.find_node_by_id("field").unwrap();
    page.execute_js(&[
        "const f = document.getElementById('field'); f.value='A🙂öZ'; f.focus()".into(),
    ]);
    assert_eq!(page.js_runtime.take_input_selection(node), Some((8, 8)));
    for (script, start, end) in [
        ("f.setSelectionRange(3,3)", 5, 5),
        ("f.setSelectionRange(3,4)", 5, 7),
        ("f.setSelectionRange(1,3)", 1, 5),
        ("f.setSelectionRange(1,3,'backward')", 5, 1),
        ("f.setSelectionRange(4,1)", 1, 1),
        ("f.setSelectionRange(2,99)", 1, 8),
        ("f.setSelectionRange(1,3); f.value='A🙂öZ'", 1, 5),
        ("f.setSelectionRange(1,3); f.value='AöZ'", 4, 4),
        ("f.setSelectionRange(1,2)", 1, 3),
    ] {
        page.execute_js(&[script.into()]);
        assert_eq!(
            page.js_runtime.take_input_selection(node),
            Some((start, end)),
            "{script}"
        );
        assert_eq!(page.js_runtime.take_input_selection(node), None);
    }
}

#[test]
fn timer_selection_survives_worker_return_without_other_dom_changes() {
    let mut page = WebView::new_headless(400, 240);
    page.set_html_no_js("<body><input id='field' value='A🙂öZ'></body>");
    let node = page.find_node_by_id("field").unwrap();
    page.execute_js(&[
        "const f = document.getElementById('field'); \
         f.addEventListener('focus', () => setTimeout(() => f.setSelectionRange(3,4), 350))"
            .into(),
    ]);
    page.dispatch_canvas_key(true, tab(false));
    focused(&mut page, "field");
    assert_eq!(page.js_runtime.take_input_selection(node), None);
    let mut worker = page.take_js_execution_state().unwrap();
    assert_eq!(worker.run_timers_with_budget(350, 1), 1);
    page.finish_js_execution_state(worker);
    focused(&mut page, "field");
    // A snapshot from the old editor must not overwrite the pending request.
    page.js_runtime.record_input_selection(node, 0, 0);
    assert_eq!(page.js_runtime.take_input_selection(node), Some((5, 7)));
    page.execute_js(&["console.log(f.selectionStart, f.selectionEnd)".into()]);
    assert_eq!(page.js_console().join("|"), "3 4");
    assert_eq!(page.js_runtime.take_input_selection(node), None);
}

#[test]
fn selection_endpoints_keep_utf16_offsets_after_editor_handoff() {
    let mut page = redirect_to_field("value='A🙂öZ'", "", "");
    let node = page.find_node_by_id("field").unwrap();
    page.execute_js(&[
        "const f = document.getElementById('field'); f.setSelectionRange(1,3,'backward')".into(),
    ]);
    assert_eq!(page.js_runtime.take_input_selection(node), Some((5, 1)));
    let report = "console.log(f.selectionStart, f.selectionEnd)";
    page.execute_js(&[report.into()]);
    page.js_runtime.record_input_selection(node, 7, 5);
    page.execute_js(&[report.into()]);
    assert_eq!(page.js_runtime.take_input_selection(node), None);
    page.execute_js(&["f.selectionStart=1; f.selectionEnd=3".into()]);
    assert_eq!(page.js_runtime.take_input_selection(node), Some((1, 5)));
    page.execute_js(&[report.into()]);
    page.js_runtime
        .reset_value(page.dom_val.as_mut().unwrap(), node);
    page.execute_js(&[report.into()]);
    assert_eq!(page.js_console().join("|"), "1 3|3 4|1 3|0 0");
    assert_eq!(page.js_runtime.take_input_selection(node), None);
}

#[test]
fn reset_forgets_a_pending_input_selection() {
    let mut page = redirect_to_field("", "", "");
    let node = page.find_node_by_id("field").unwrap();
    page.execute_js(&[
        "const f = document.getElementById('field'); f.value='AöZ'; f.setSelectionRange(1,2)"
            .into(),
    ]);
    page.js_runtime
        .reset_value(page.dom_val.as_mut().unwrap(), node);
    assert_eq!(page.js_runtime.take_input_selection(node), None);
}

#[test]
fn button_press_focuses_before_click_then_follows_a_script_redirect() {
    let mut page = WebView::new_headless(480, 240);
    page.set_html_no_js("<button id=first><span id=child>First</span></button><input id=a type=radio>");
    page.execute_js(&[r#"
        const first = document.getElementById('first');
        const a = document.getElementById('a');
        const trace = [];
        for (const type of ['mousedown', 'focus', 'blur', 'click']) {
            first.addEventListener(type, () => trace.push(type));
        }
        first.addEventListener('click', e => { e.preventDefault(); a.focus(); });
        a.addEventListener('focus', () => trace.push('radio'));
    "#.into()]);
    let hit = page.find_node_by_id("child");
    page.dispatch_mouse_input(hit, 1, 1, 0, Some(true));
    assert_eq!(page.dom_focus(), page.find_node_by_id("first"));
    page.dispatch_mouse_input(hit, 1, 1, 0, Some(false));
    assert!(!page.dispatch_click(hit, 1, 1, 0));
    let radio = page.find_node_by_id("a");
    assert_eq!(page.dom_focus(), radio);
    assert_eq!(page.selector_state.focused_node, radio);
    assert_eq!(page.selector_state.focus_visible_node, None);
    page.execute_js(&["console.log(trace.join(','))".into()]);
    assert_eq!(page.js_console().join(""), "mousedown,focus,click,blur,radio");
}

#[test]
fn cancelled_mouse_down_does_not_focus_a_push_button() {
    let mut page = WebView::new_headless(480, 240);
    page.set_html_no_js("<button id=first>First</button><input type=button id=second>");
    page.execute_js(&["document.getElementById('first').focus();
        document.getElementById('second').addEventListener('mousedown', e => e.preventDefault());".into()]);
    let hit = page.find_node_by_id("second");
    page.dispatch_mouse_input(hit, 1, 1, 0, Some(true));
    page.dispatch_mouse_input(hit, 1, 1, 0, Some(false));
    page.dispatch_click(hit, 1, 1, 0);
    assert_eq!(page.dom_focus(), page.find_node_by_id("first"));
}

#[test]
fn button_mouse_sequence_and_space_use_the_final_focus() {
    let mut page = WebView::new_headless(480, 240);
    page.set_html_no_js("<button id=a>A</button><button id=b>B</button><button id=c>C</button><button id=d>D</button>");
    page.execute_js(&[r#"
        const trace = [];
        for (const id of ['a','b','c','d']) {
            const item = document.getElementById(id);
            for (const name of ['mouseup','click']) {
                item.addEventListener(name, () => trace.push(id + document.activeElement.id));
            }
        }
        document.getElementById('b').addEventListener('mousedown', e => e.preventDefault());
        document.getElementById('c').addEventListener('click', e => e.preventDefault());
        document.getElementById('d').addEventListener('click', () => document.getElementById('b').focus());
    "#.into()]);
    for (id, expected) in [("a","a"), ("b","a"), ("c","c"), ("d","b")] {
        let hit = page.find_node_by_id(id);
        page.dispatch_mouse_input(hit, 1, 1, 0, Some(true));
        page.dispatch_mouse_input(hit, 1, 1, 0, Some(false));
        page.dispatch_click(hit, 1, 1, 0);
        assert_eq!(page.dom_focus(), page.find_node_by_id(expected));
        let focused = page.dom_focus();
        assert_eq!(page.selector_state.focused_node, focused);
    }
    page.dispatch_canvas_key(true, space());
    page.execute_js(&["console.log(trace.join(','))".into()]);
    page.dispatch_canvas_key(false, space());
    page.execute_js(&["console.log(trace.join(','))".into()]);
    assert_eq!(page.js_console().join("|"), "aa,aa,ba,ba,cc,cc,dd,dd|aa,aa,ba,ba,cc,cc,dd,dd,bb");
}

/// A page without scripts has no window yet when a field gets the focus.
#[test]
fn tab_leaves_the_clicked_field_of_a_page_without_scripts() {
    let mut page = WebView::new_headless(480, 240);
    page.set_html_no_js("<form><input id=name name=n><input id=mail name=m><input id=last name=l></form>");
    let name = page.find_node_by_id("name").unwrap();
    page.dispatch_dom_event_and_apply(name, "focus", &EventData::MoveFocus { to: true });
    assert_eq!(page.dom_focus(), Some(name));
    for id in ["mail", "last"] {
        assert!(!page.dispatch_canvas_key(true, tab(false)));
        focused(&mut page, id);
    }
}
