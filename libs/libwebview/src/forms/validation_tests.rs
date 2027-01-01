//! Interactive form submission validates before dispatching submit.
use crate::WebView;
use alloc::string::String;

fn page() -> WebView {
    let mut view = WebView::new(500, 300);
    view.set_url("https://example.test/");
    view.set_html("<form id=f><input required id=i name=q><button id=b>Go</button></form>");
    view
}

const SETUP: &str = r#"
    var f = document.getElementById('f'), i = document.getElementById('i'), b = document.getElementById('b');
    i.addEventListener('invalid', function(e) { console.log('invalid', e.cancelable, e.bubbles); });
    f.addEventListener('submit', function(e) { console.log('submit', e.submitter === b); });
"#;

#[test]
fn required_even_without_scripts() {
    let mut view = page();
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
    assert_eq!(view.dom_focus(), view.find_node_by_id("i"));
}

#[test]
fn native_submit_validates_before_submit_event() {
    let mut view = page();
    view.execute_js(&[SETUP.into()]);
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
    view.execute_js(&["i.value='ready'".into()]);
    assert!(view.dispatch_submit_for_node(button));
    assert_eq!(view.js_console(), ["invalid true false", "submit true"]);
}

#[test]
fn script_activation_validates_and_recovers() {
    for call in ["b.click()", "f.requestSubmit(b)", "f.requestSubmit()"] {
        let mut view = page();
        view.execute_js(&[alloc::format!("{SETUP} {call};")]);
        assert_eq!(view.js_console(), ["invalid true false"], "{call}");
        assert!(view.drain_form_submits().is_empty());
        view.execute_js(&[alloc::format!("i.value='ok'; {call};")]);
        assert_eq!(view.drain_form_submits().len(), 1);
    }
}

#[test]
fn submission_exceptions() {
    for call in [
        "f.submit()",
        "f.noValidate=true; f.requestSubmit()",
        "b.formNoValidate=true; b.click()",
    ] {
        let mut view = page();
        view.execute_js(&[alloc::format!("{SETUP} {call};")]);
        assert_eq!(view.drain_form_submits().len(), 1, "{call}");
        assert!(view.js_console().iter().all(|s| !s.starts_with("invalid")));
    }
}

#[test]
fn canceling_invalid_suppresses_focus_but_still_blocks_submit() {
    let mut view = page();
    view.execute_js(&[String::from(
        "var i=document.getElementById('i'); i.addEventListener('invalid', e=>e.preventDefault());",
    )]);
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
    assert_ne!(view.dom_focus(), view.find_node_by_id("i"));
}

#[test]
fn disabled_fieldset_exempts_its_first_legend() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form id=f><fieldset disabled><legend><input id=i required></legend><input required></fieldset><button id=b>Go</button></form>");
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
    view.execute_js(&["document.getElementById('i').value='ok'".into()]);
    assert!(view.dispatch_submit_for_node(button));
}

#[test]
fn external_radio_only_satisfies_its_form() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form id=f><input type=radio name=x required><button id=b>Go</button></form><input form=f id=i type=radio name=x><form><input type=radio name=x checked></form>");
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
    view.execute_js(&["document.getElementById('i').checked=true".into()]);
    assert!(view.dispatch_submit_for_node(button));
}

#[test]
fn invalid_callbacks_cannot_recursively_submit_the_same_form() {
    let mut view = page();
    view.execute_js(&[alloc::format!(
        "{SETUP} i.addEventListener('invalid', () => f.requestSubmit()); f.requestSubmit();"
    )]);
    assert_eq!(view.js_console(), ["invalid true false"]);
    assert!(view.drain_form_submits().is_empty());
}

#[test]
fn external_control_precedes_internal_in_document_order() {
    let mut view = WebView::new(500, 300);
    view.set_html(
        "<input id=i required form=f><form id=f><input required><button id=b>Go</button></form>",
    );
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
    assert_eq!(view.dom_focus(), view.find_node_by_id("i"));
}

#[test]
fn multiple_allows_an_explicit_empty_selection() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form><select multiple required><option value='' selected>None</option></select><button id=b>Go</button></form>");
    let button = view.find_node_by_id("b").unwrap();
    assert!(view.dispatch_submit_for_node(button));
}

#[test]
fn foreign_submitter_cannot_bypass_validation() {
    let mut view = WebView::new(500, 300);
    view.set_html(
        "<form id=f><input required></form><form><button id=b formnovalidate>Go</button></form>",
    );
    view.execute_js(&["try { document.getElementById('f').requestSubmit(document.getElementById('b')); } catch(e) { console.log(e.name); }".into()]);
    assert_eq!(view.js_console(), ["NotFoundError"]);
    assert!(view.drain_form_submits().is_empty());
}

#[test]
fn number_steps_start_at_the_default_value_without_min() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form id=f><input id=i type=number name=x value=0.5><object></object><button id=b>Go</button></form>");
    let button = view.find_node_by_id("b").unwrap();
    assert!(view.dispatch_submit_for_node(button));
    view.execute_js(&["console.log(document.getElementById('f').elements.length); document.getElementById('i').value='1'".into()]);
    assert_eq!(view.js_console(), ["3"]);
    assert!(!view.dispatch_submit_for_node(button));
}

#[test]
fn nested_requests_cannot_skip_the_active_submission() {
    for native in [true, false] {
        let mut view = page();
        view.execute_js(&[alloc::format!(r#"{SETUP}
            var other = document.createElement('button');
            other.setAttribute('formnovalidate', '');
            f.appendChild(other);
            var count = 0;
            function again() {{ if (++count < 3) f.requestSubmit(other); }}
            i.addEventListener('invalid', again);
            f.addEventListener('submit', again);
        "#)]);
        let button = view.find_node_by_id("b").unwrap();
        for valid in [false, true] {
            if valid {
                view.execute_js(&["i.value='ready'; count=0".into()]);
            }
            if native {
                assert_eq!(view.dispatch_submit_for_node(button), valid);
                assert!(view.drain_form_submits().is_empty());
            } else {
                view.execute_js(&["f.requestSubmit(b)".into()]);
                assert_eq!(view.drain_form_submits().len(), usize::from(valid));
            }
        }
        assert_eq!(view.js_console(), ["invalid true false", "submit true"]);
    }
}

#[test]
fn ignore_pattern_for_numbers_and_minlength_for_initial_textareas() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form><input type=number value=7 pattern='[0-9]{2}'><textarea minlength=10>x</textarea><button id=b>Go</button></form>");
    let button = view.find_node_by_id("b").unwrap();
    assert!(view.dispatch_submit_for_node(button));
    view.set_html("<form><input type=text value=7 pattern='[0-9]{2}'><button id=b>Go</button></form>");
    let button = view.find_node_by_id("b").unwrap();
    assert!(!view.dispatch_submit_for_node(button));
}

#[test]
fn length_limits_apply_to_user_edits_only() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form><input id=i minlength=3 maxlength=5><button id=b>Go</button></form>");
    let button = view.find_node_by_id("b").unwrap();
    let field = view.find_node_by_id("i").unwrap();
    for value in ["x", "abcdef"] {
        view.execute_js(&[alloc::format!("var i=document.getElementById('i'); i.value='{value}'; i.dispatchEvent(new Event('input'))")]);
        assert!(view.dispatch_submit_for_node(button));
        view.dispatch_dom_event_and_apply(field, "input", &crate::js::EventData::Input {
            data: None, input_type: "insertText".into(), is_composing: false,
        });
        assert!(!view.dispatch_submit_for_node(button));
    }
}

#[test]
fn empty_pattern_is_distinct_from_missing_pattern() {
    for (attr, value, allowed) in [
        ("", "x", true),
        ("pattern=''", "x", false),
        ("pattern=''", "", true),
        ("pattern='['", "x", true),
        ("pattern='a)|(?:b'", "x", true),
        ("pattern='a|b'", "ab", false),
    ] {
        let mut view = WebView::new(500, 300);
        view.set_html(&alloc::format!("<form><input id=i {attr} value='{value}'><button id=b>Go</button></form>"));
        let button = view.find_node_by_id("b").unwrap();
        let result = crate::dom::validate_form_control(view.dom().unwrap(), view.find_node_by_id("i").unwrap());
        assert_eq!(result.pattern_mismatch, !allowed);
        assert_eq!(view.dispatch_submit_for_node(button), allowed, "{attr} / {value}");
    }
}

#[test]
fn email_pattern_checks_each_address_independently() {
    for (pattern, value, mismatch, bad_type) in [
        ("[a-z]+@example[.]test", "a@example.test, b@example.test", false, false),
        (".*@example[.]test", "a@other.test,b@example.test", true, false),
        (".*@example[.]test", "a@example.test,b@other.test", true, false),
        (".*", "   ", false, false),
        (".*", "a@example.test,", false, true),
        (".*", "wrong,b@example.test", false, true),
    ] {
        let mut view = WebView::new(500, 300);
        view.set_html(&alloc::format!("<form><input id=i type=email multiple pattern='{pattern}' value='{value}'><button id=b>Go</button></form>"));
        let result = crate::dom::validate_form_control(view.dom().unwrap(), view.find_node_by_id("i").unwrap());
        assert_eq!((result.pattern_mismatch, result.type_mismatch), (mismatch, bad_type));
        view.execute_js(&["var v=document.getElementById('i').validity; console.log(v.patternMismatch, v.typeMismatch)".into()]);
        assert_eq!(view.js_console(), [alloc::format!("{mismatch} {bad_type}")], "{value}");
        let button = view.find_node_by_id("b").unwrap();
        assert_eq!(view.dispatch_submit_for_node(button), !(mismatch || bad_type));
    }
}

#[test]
fn invalid_selectors_see_the_same_turns_value_and_pattern() {
    let mut view = WebView::new(500, 300);
    view.set_html("<form id=f><input id=i pattern=''></form>");
    view.execute_js(&[r#"
        var i=document.getElementById('i'), f=document.getElementById('f');
        function report() {
            console.log(i.validity.patternMismatch, i.matches(':invalid'), f.matches(':invalid'),
                document.querySelector('input:invalid') === i, document.querySelector('form:invalid') === f);
        }
        i.value='x'; report();
        i.setAttribute('pattern', 'a)|(?:b'); report();
        i.setAttribute('pattern', ''); i.value=''; report();
    "#.into()]);
    assert_eq!(view.js_console(), [
        "true true true true true",
        "false false false false false",
        "false false false false false",
    ]);
}
