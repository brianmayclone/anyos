//! Which form a control belongs to (HTML, 4.10.17.3), and what scripts ask
//! forms to do.

use super::super::document::find_id;
use super::super::DomMutation;
use super::*;

/// The form of a control, found anew each time: scripts insert, move and
/// connect controls long after they created them.
pub(super) fn form_owner(vm: &mut Vm, node_id: i64) -> Option<i64> {
    if let JsValue::String(id) = super::super::live_attribute(vm, node_id, "form") {
        // An explicit association counts inside a document only. There it
        // supersedes the ancestors, even if it leads nowhere.
        if connected(vm, node_id) {
            if id.is_empty() {
                return None;
            }
            let found = find_id(vm, &id);
            let form = extract_node_id(&found);
            return (form != -9999 && read_tag_name(vm, form) == "FORM").then_some(form);
        }
    }
    // Changes of this turn show in the live links before the document has them.
    let mut node = make_element(vm, node_id);
    for _ in 0..4096 {
        if node.get_property("__shadowHost").is_object() {
            break;
        }
        node = live_parent(vm, &node);
        let id = extract_node_id(&node);
        if id == -9999 {
            break;
        }
        if read_tag_name(vm, id) == "FORM" {
            return Some(id);
        }
    }
    None
}

/// The property `form` of a control.
pub(super) fn install(obj: &mut JsObject) {
    obj.properties.insert("form".into(), Property::accessor(Some(native_fn("get form", |vm, _| {
        let node = this_node_id(vm);
        match (node != -9999).then(|| form_owner(vm, node)).flatten() {
            Some(form) => make_element(vm, form),
            None => JsValue::Null,
        }
    })), None));
}

fn connected(vm: &mut Vm, node_id: i64) -> bool {
    let node = make_element(vm, node_id);
    vm.get_property_invoking_getter(&node, "isConnected").to_boolean()
}

/// requestSubmit must never use another form's overrides or action.
pub(super) fn valid_submitter(vm: &mut Vm, form: i64, id: i64) -> bool {
    let kind = match super::super::live_attribute(vm, id, "type") {
        JsValue::String(value) => value.to_ascii_lowercase(),
        _ => String::new(),
    };
    let submit = match read_tag_name(vm, id).as_str() {
        "BUTTON" => !matches!(kind.as_str(), "reset" | "button"),
        "INPUT" => matches!(kind.as_str(), "submit" | "image"),
        _ => false,
    };
    if !submit {
        vm.throw_native(vm.make_type_error("Expected a submit button."));
        return false;
    }
    if form_owner(vm, id) != Some(form) {
        crate::js::window::exception::throw(vm, "NotFoundError", "The button belongs to another form.");
        return false;
    }
    true
}

/// HTML's "firing submission events" covers validation (including invalid
/// listeners) and submit. Direct submit() does not fire either event.
pub(in crate::js) struct Submission(JsValue);

impl Submission {
    pub(in crate::js) fn begin(form: &JsValue) -> Option<Self> {
        if form.get_property("\0submitting").to_boolean() {
            return None;
        }
        form.set_hidden_property("\0submitting".into(), JsValue::Bool(true));
        Some(Self(form.clone()))
    }
}

impl Drop for Submission {
    fn drop(&mut self) {
        self.0.set_hidden_property("\0submitting".into(), JsValue::Bool(false));
    }
}

/// Interactive submissions use the same live controls and custom messages
/// as reportValidity, even when a page replaces the public method.
pub(in crate::js) fn validate(vm: &mut Vm, form: &JsValue, submitter: Option<i64>) -> bool {
    let skip = |vm: &mut Vm, node, key| {
        matches!(super::super::live_attribute(vm, node, key), JsValue::String(_))
    };
    if skip(vm, extract_node_id(form), "novalidate")
        || submitter.is_some_and(|id| skip(vm, id, "formnovalidate"))
    {
        return true;
    }
    let report = vm.get_property_invoking_getter(form, "\0validate");
    vm.call_value(&report, &[], form.clone()).to_boolean()
}

/// The number of a node in the queue. Nodes made in this turn have a negative
/// one, `apply_mutations` turns it into that of the document.
pub(super) fn queued(node_id: i64) -> usize {
    node_id as usize
}

/// Submit a form, or the form of a button, at the end of the turn. A form
/// outside a document cannot be submitted.
pub(super) fn submit(vm: &mut Vm, node_id: i64) {
    if node_id == -9999 || !connected(vm, node_id) {
        return;
    }
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::FormSubmit {
            form_node_id: queued(node_id),
        });
    }
}

pub(super) fn reset(vm: &mut Vm, form: i64) {
    if form == -9999 {
        return;
    }
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::FormReset {
            form_node_id: queued(form),
        });
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use alloc::{string::String, vec::Vec};

    fn page(html: &str) -> crate::WebView {
        let mut page = crate::WebView::new(400, 300);
        page.set_url("https://a.test/");
        page.set_html(html);
        page
    }

    /// Sign-in pages of React Router: the buttons stand beside an empty form
    /// that is named by their attribute, and all of it is made by scripts.
    #[test]
    fn a_created_button_submits_the_form_it_names() {
        for order in ["k, f", "f, k"] {
            let mut page = page("<body></body>");
            page.execute_js(&[alloc::format!(r#"
                var f = document.createElement('form'), k = document.createElement('button');
                f.id = 'f'; k.setAttribute('form', 'f'); k.name = 'intent'; k.value = 'google';
                console.log(k.form);
                document.body.append({order});
                console.log(k.form === f, f.elements[0] === k);
                f.addEventListener('submit', function (e) {{
                    e.preventDefault();
                    console.log(e.submitter === k, JSON.stringify([...new FormData(e.target, e.submitter)]));
                }});
                k.click();"#)]);
            page.execute_js(&[String::from("k.click(); k.remove(); console.log(k.form); k.click()")]);
            let submitted = r#"true [["intent","google"]]"#;
            assert_eq!(page.js_console(), ["null", "true true", submitted, submitted, "null"], "{order}");
        }
    }

    #[test]
    fn the_owner_follows_the_tree() {
        let mut page = page("<form id=a><input id=i></form><form id=b></form><input id=o form=b><input id=n form=none>");
        page.execute_js(&[String::from(r#"
            var $ = function (id) { return document.getElementById(id); }, name = function (n) { return n.form && n.form.id; };
            var seen = [name($('i')), name($('o')), name($('n'))];
            $('b').append($('i')); seen.push(name($('i')));
            $('i').setAttribute('form', 'a'); seen.push(name($('i')));
            $('i').setAttribute('form', ''); seen.push(name($('i')));
            var loose = document.createElement('form'), field = document.createElement('input');
            loose.id = 'loose'; field.setAttribute('form', 'a'); loose.append(field); seen.push(name(field));
            console.log(seen.join());"#)]);
        assert_eq!(page.js_console(), ["a,b,,b,a,,loose"]);
    }

    /// Services lead back to an application with a form that a script makes
    /// and submits in one go.
    #[test]
    fn a_form_made_and_submitted_at_once_is_sent() {
        for action in ["f.submit()", "f.requestSubmit()", "b.click()"] {
            let mut page = page("<body></body>");
            page.execute_js(&[alloc::format!(r#"
                var f = document.createElement('form'), i = document.createElement('input'), b = document.createElement('button');
                f.method = 'POST'; f.action = 'https://b.test/callback'; i.type = 'hidden'; i.name = 'code'; i.value = '1';
                f.append(i, b); {action}; document.body.append(f); {action};"#)]);
            let asked: Vec<_> = page.drain_form_submits();
            assert_eq!(asked.len(), 1, "{action}: only inside the document");
            assert_eq!(page.collect_form_data_for_node(asked[0]), [("code".into(), "1".into())], "{action}");
        }
    }
}
