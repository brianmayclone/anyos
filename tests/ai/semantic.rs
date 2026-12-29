//! Exercised by tests/anyui_controls.rs. Use the actual anyUI controls and
//! request handler with a per-test app state and an in-memory reply pipe.
use crate::{
    button::Button,
    control::{self, ControlKind},
    json::Value,
    textfield::TextField,
    toggle::Toggle,
    Control, ControlBase, TextControlBase,
};
use std::cell::{RefCell, UnsafeCell};

#[path = "../../libs/libanyui/src/accessibility/semantic.rs"]
mod semantic;

struct Window {
    window_id: u32,
}
struct Modal {
    modal_win_id: u32,
    owner_win_id: u32,
    overlay_id: u32,
}
pub(super) struct AnyuiState {
    pub last_modifiers: u32,
    quit_requested: bool,
    windows: Vec<u32>,
    comp_windows: Vec<Window>,
    controls: Vec<Box<dyn Control>>,
    focused: Option<u32>,
    modal_stack: Vec<Modal>,
    popup: Option<()>,
}
fn text(id: u32, parent: u32, s: &str) -> TextControlBase {
    TextControlBase::new(ControlBase::new(id, parent, 0, 0, 160, 28)).with_text(s.as_bytes())
}
fn button(id: u32, parent: u32, name: &str) -> Box<dyn Control> {
    let mut b = Button::new(text(id, parent, name));
    b.set_event_callback(control::EVENT_CLICK, callback, 0);
    Box::new(b)
}
fn fixture() -> AnyuiState {
    AnyuiState {
        last_modifiers: 0,
        quit_requested: false,
        windows: vec![1, 2],
        comp_windows: vec![Window { window_id: 81 }, Window { window_id: 82 }],
        controls: vec![
            button(1, 0, "One"),
            button(2, 0, "Two"),
            button(3, 1, "OK"),
            button(4, 2, "OK"),
            button(5, 1, "OK"),
        ],
        focused: Some(3),
        modal_stack: vec![],
        popup: None,
    }
}
thread_local! {
    static APP: UnsafeCell<AnyuiState> = UnsafeCell::new(fixture());
    static REPLY: RefCell<String> = RefCell::new(String::new());
    static EVENTS: RefCell<Vec<(u32,u32)>> = RefCell::new(Vec::new());
}
// Mirror anyUI's single-threaded state accessor. Each test has its own app.
pub(super) fn state() -> &'static mut AnyuiState {
    APP.with(|app| unsafe { &mut *app.get() })
}
extern "C" fn callback(id: u32, event: u32, _: u64) {
    EVENTS.with_borrow_mut(|v| v.push((id, event)));
}
fn kind_name(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Button => "Button",
        ControlKind::Label => "Label",
        ControlKind::TextField => "TextField",
        ControlKind::Toggle => "Toggle",
        _ => unreachable!(),
    }
}
mod ipc {
    pub fn pipe_open(name: &str) -> u32 {
        u32::from(name == "ui-mcp-0000000000000001")
    }
    pub fn pipe_write(id: u32, bytes: &[u8]) {
        assert_eq!(id, 1);
        super::REPLY.with_borrow_mut(|v| v.push_str(std::str::from_utf8(bytes).unwrap()));
    }
}
fn request(body: &str) -> String {
    semantic::dispatch(&format!("ui-mcp-0000000000000001\t65543\t{body}"));
    REPLY.take()
}
fn data(body: &str) -> Value {
    Value::parse(&request(body)).unwrap()
}

#[test]
fn live_window_identity_and_ambiguous_names() {
    assert_eq!(data("windows")[1]["window"].as_u64(), Some(82));
    assert_eq!(
        request("invoke\t81\t0\tButton\tOK\tclick\t"),
        "ERR\tambiguous\n"
    );
    assert_eq!(
        request("invoke\t81\t4\tButton\tOK\tclick\t"),
        "ERR\ttarget\n"
    );
    state().controls[2].set_text(b"Cancel");
    assert_eq!(
        request("invoke\t81\t3\tButton\tOK\tclick\t"),
        "ERR\ttarget\n"
    );
    semantic::dispatch("ui-mcp-0000000000000002\t65543\tinvoke\t82\t4\tButton\tOK\tclick\t");
    semantic::dispatch("ui-mcp-0000000000000001\t131079\tinvoke\t82\t4\tButton\tOK\tclick\t");
    assert_eq!(REPLY.take(), "ERR\tsession\n");
    assert!(EVENTS.take().is_empty());
    assert_eq!(
        data("invoke\t82\t0\tButton\tOK\tclick\t")["id"].as_u64(),
        Some(4)
    );
    assert_eq!(EVENTS.take(), [(4, control::EVENT_CLICK)]);
}

#[test]
fn inherited_visibility_and_modality() {
    let command = "invoke\t81\t3\tButton\tOK\tclick\t";
    state().controls[0].base_mut().disabled = true;
    assert_eq!(request(command), "ERR\tblocked\n");
    state().controls[0].base_mut().disabled = false;
    state().modal_stack.push(Modal {
        modal_win_id: 2,
        owner_win_id: 1,
        overlay_id: 0,
    });
    assert_eq!(request(command), "ERR\tblocked\n");
    state().modal_stack.clear();
    state().controls[0].set_visible(false);
    assert_eq!(request(command), "ERR\ttarget\n");
    assert!(EVENTS.take().is_empty());
}

#[test]
fn protect_secrets_and_report_only_actual_changes() {
    let mut secret = TextField::new(text(6, 1, "hidden secret"));
    secret.password_mode = true;
    state().controls.push(Box::new(secret));
    let mut field = TextField::new(text(7, 1, ""));
    field.placeholder = b"Query".to_vec();
    field.max_length = 4;
    field.set_event_callback(control::EVENT_CHANGE, callback, 0);
    state().controls.push(Box::new(field));
    let mut switch = Toggle::new(text(8, 1, ""));
    switch.set_event_callback(control::EVENT_CHANGE, callback, 0);
    state().controls.push(Box::new(switch));
    let snapshot = request("inspect\t81\t5");
    assert!(!snapshot.contains("hidden secret"));
    assert_eq!(
        Value::parse(&snapshot).unwrap()["controls"][0]["protected"].as_bool(),
        Some(true)
    );
    assert_eq!(
        request("invoke\t81\t6\tTextField\t\tset_text\tnew"),
        "ERR\ttarget\n"
    );
    assert_eq!(
        request("invoke\t81\t7\tTextField\tQuery\tset_text\t12345"),
        "ERR\tlimit\n"
    );
    for _ in 0..2 {
        data("invoke\t81\t7\tTextField\tQuery\tset_text\tÖl");
        data("invoke\t81\t8\tToggle\t\tset_checked\ttrue");
    }
    assert_eq!(
        EVENTS.take(),
        [(7, control::EVENT_CHANGE), (8, control::EVENT_CHANGE)]
    );
    let updated = data("inspect\t81\t6");
    assert_eq!(updated["controls"][0]["value"].as_str(), Some("Öl"));
    assert_eq!(updated["controls"][1]["state"].as_u64(), Some(1));
}

#[test]
fn paged_tree_skips_cycles_and_orders_by_id() {
    for id in (6..80).rev() {
        state().controls.push(button(id, 1, "Item"));
    }
    state().controls.push(button(80, 80, "Cycle"));
    let first = data("inspect\t81\t0");
    let last = first["next_after"].as_u64().unwrap();
    let tail = data(&format!("inspect\t81\t{last}"));
    assert!(tail["next_after"].is_null());
    let nodes = tail["controls"].as_array().unwrap();
    assert_eq!(nodes[0]["id"].as_u64(), Some(last + 1));
    assert_eq!(nodes.last().unwrap()["id"].as_u64(), Some(79));
}

#[path = "../../bin/ai/src/desktop/request.rs"]
mod request_validation;

#[test]
fn no_raw_line_injection_or_numeric_coercion() {
    use request_validation::{id, invoke_body};
    let mut v =
        Value::parse(r#"{"pid":35,"window":81,"role":"Button","name":"OK","action":"click"}"#)
            .unwrap();
    assert_eq!(
        invoke_body(&v).unwrap(),
        "invoke\t81\t0\tButton\tOK\tclick\t"
    );
    for invalid in ["null", "0", "-1", "3.7", "4294967296", "\"35\""] {
        v.set("pid", Value::parse(invalid).unwrap());
        assert!(id(&v, "pid", true).is_err());
    }
    v.set("pid", (35i64).into());
    for name in ["OK\nCLICK 3", "OK\t", "OK\r", "OK\0"] {
        v.set("name", name.into());
        assert!(invoke_body(&v).is_err());
    }
    v.set("name", "OK".into());
    v.set("value", true.into());
    assert!(invoke_body(&v).is_err());
    v.set("action", "set_checked".into());
    assert!(invoke_body(&v).unwrap().ends_with("\ttrue"));
    v.set("value", "false".into());
    assert!(invoke_body(&v).is_err());
    v.set("action", "set_text".into());
    v.set("value", "Grüße".into());
    assert!(invoke_body(&v).unwrap().ends_with("\tGrüße"));
    v.set("other", Value::Null);
    assert!(invoke_body(&v).is_err());
}

#[test]
fn cross_user_and_authorization_dialogs_are_excluded() {
    use request_validation::eligible;
    let mut row = [0; 80];
    row[5] = 2;
    row[56..58].copy_from_slice(&513u16.to_le_bytes());
    row[8..18].copy_from_slice(b"Calculator");
    assert!(eligible(&row, 513));
    assert!(!eligible(&row, 1));
    row[5] = 3;
    assert!(!eligible(&row, 513));
    row[5] = 0;
    for name in ["PermDialog", "Login.app", "lockscreen"] {
        row[8..32].fill(0);
        row[8..8 + name.len()].copy_from_slice(name.as_bytes());
        assert!(!eligible(&row, 513));
    }
}

use crate::chrome;
#[path = "../../libs/libanyui/src/controls/label.rs"]
mod label;

#[test]
fn labels_require_an_explicit_click_handler() {
    let c = label::Label::new(text(6, 1, "Samples"));
    state().controls.push(Box::new(c));
    let cmd = "invoke\t81\t6\tLabel\tSamples\tclick\t";
    assert_eq!(request(cmd), "ERR\tblocked\n");
    state().controls[5].set_event_callback(control::EVENT_CLICK, callback, 0);
    assert_eq!(data(cmd)["id"].as_u64(), Some(6));
    assert_eq!(EVENTS.take(), [(6, control::EVENT_CLICK)]);
}

#[test]
fn marks_are_named_for_programs_that_read_the_interface() {
    let mut label = crate::label::Label::new(
        TextControlBase::new(ControlBase::new(1, 0, 0, 0, 100, 20)).with_text(b"No network"),
    );
    assert_eq!(semantic::mark_word(&label), None);
    label.base_mut().style.set(control::STYLE_MARK, crate::mark::ERROR);
    assert_eq!(semantic::mark_word(&label), Some("error"));
    // Without a text there is no symbol either.
    label.text_base.text.clear();
    assert_eq!(semantic::mark_word(&label), None);
}

#[test]
fn only_an_unlabelled_icon_button_uses_the_tooltip_as_its_name() {
    use semantic::caption;
    assert_eq!(caption(ControlKind::IconButton, b"", b"Primary"), b"Primary");
    assert_eq!(caption(ControlKind::IconButton, b"All", b"Hint"), b"All");
    assert_eq!(caption(ControlKind::TextField, b"", b"Hint"), b"");
    assert_eq!(caption(ControlKind::Label, b"", b"Hint"), b"");
}
