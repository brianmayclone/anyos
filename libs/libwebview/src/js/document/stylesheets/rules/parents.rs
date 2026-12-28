//! `parentRule` and `parentStyleSheet` (CSSOM, section 6.4.1). A rule learns
//! where it stands when a script takes it from its list: sheets have
//! thousands of rules and nearly none of them is asked for.
use super::{native_fn, JsValue, Property, PRELUDE, STEPS_OF};
use libjs::value::JsObject;

/// On a list the sheet or the group it belongs to, on a rule the same.
const OWNER: &str = "\0owner";

pub(super) fn install(rule: &mut JsObject) {
    rule.properties.insert("parentRule".into(), Property::accessor(
        Some(native_fn("get parentRule", |vm, _| match vm.current_this.get_property(OWNER) {
            owner if is_group(&owner) => owner,
            _ => JsValue::Null,
        })), None,
    ));
    rule.properties.insert("parentStyleSheet".into(), Property::accessor(
        Some(native_fn("get parentStyleSheet", |vm, _| {
            let mut owner = vm.current_this.get_property(OWNER);
            while is_group(&owner) {
                owner = owner.get_property(OWNER);
            }
            if owner.is_object() { owner } else { JsValue::Null }
        })), None,
    ));
}

fn is_group(owner: &JsValue) -> bool {
    [PRELUDE, STEPS_OF].iter().any(|key| matches!(owner.get_property(key), JsValue::String(_)))
}

pub(super) fn own(list: &JsValue, owner: &JsValue) {
    list.set_hidden_property(OWNER.into(), owner.clone());
}

pub(super) fn hand_out(list: &JsValue, rule: &JsValue) {
    if !rule.is_object() || rule.get_property(OWNER).is_object() {
        return;
    }
    own(rule, &list.get_property(OWNER));
    if is_group(rule) {
        own(&rule.get_property("cssRules"), rule);
    }
}

/// A rule that was deleted stands nowhere any more.
pub(super) fn remove(rule: &JsValue) {
    if rule.is_object() {
        own(rule, &JsValue::Null);
    }
}

#[test]
fn rules_know_their_sheet_and_the_rule_around_them() {
    let mut page = crate::WebView::new_headless(500, 300);
    page.set_html("<style id=s>a{top:0}@media all{@supports (top:0){b{top:0}}}@keyframes k{from{top:0}}</style>");
    page.execute_js(&[alloc::string::String::from("
        const s=document.getElementById('s').sheet,[a,m,k]=s.cssRules,u=m.cssRules[0],b=u.cssRules.item(0),f=k.cssRules[0];
        const log=[a.parentRule===null,a.parentStyleSheet===s,m.parentRule===null,u.parentRule===m,b.parentRule===u,
            b.parentStyleSheet===s,f.parentRule===k,f.parentStyleSheet===s];
        s.insertRule('i{top:0}',0);log.push(s.cssRules[0].parentStyleSheet===s);
        s.deleteRule(1);log.push(a.parentStyleSheet===null,m.parentStyleSheet===s);
        m.deleteRule(0);log.push(u.parentRule===null,u.parentStyleSheet===null,b.parentRule===u,b.parentStyleSheet===null);
        console.log(log.join())")]);
    assert_eq!(page.js_console(), ["true"; 15].join(",").split('\n').collect::<alloc::vec::Vec<_>>());
}
