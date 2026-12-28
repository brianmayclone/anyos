//! A rule with declarations: `style` and `selectorText` can be changed
//! (CSSOM, section 6.4.3).
use super::{element, native_fn, rule_edited, JsValue, Property, Vm};
use alloc::string::String;
use libjs::value::JsObject;

/// The rule as it stands in the sheet.
pub(super) const TEXT: &str = "\0ruleSource";
const STYLE: &str = "\0ruleStyle";
const SELECTOR: &str = "\0selector";
const NEW_SELECTOR: &str = "\0newSelector";

pub(super) fn install(rule: &mut JsObject, text: &str) {
    rule.set_hidden(TEXT.into(), JsValue::String(text.into()));
    rule.properties.insert("cssText".into(), Property::accessor(
        Some(native_fn("get cssText", |vm, _| JsValue::String(self::text(&vm.current_this).into()))), None,
    ));
    // Made at the first use: sheets have thousands of rules.
    rule.properties.insert("style".into(), Property::accessor(
        Some(native_fn("get style", |vm, _| style(vm))),
        Some(native_fn("set style", |vm, args| {
            let style = style(vm);
            let text = args.first().map(JsValue::to_js_string).unwrap_or_default();
            element::set_rule_text(vm, style, text);
            JsValue::Undefined
        })),
    ));
}

pub(super) fn install_selector(rule: &mut JsObject, selector: &str) {
    rule.set_hidden(SELECTOR.into(), JsValue::String(selector.into()));
    rule.properties.insert("selectorText".into(), Property::accessor(
        Some(native_fn("get selectorText", |vm, _| match vm.current_this.get_property(NEW_SELECTOR) {
            text @ JsValue::String(_) => text,
            _ => vm.current_this.get_property(SELECTOR),
        })),
        Some(native_fn("set selectorText", |vm, args| {
            let text = args.first().map(JsValue::to_js_string).unwrap_or_default();
            // Without effect if it is not a list of selectors.
            if is_selector_list(&text) {
                vm.current_this.set_hidden_property(NEW_SELECTOR.into(), JsValue::String(text.trim().into()));
                rule_edited();
            }
            JsValue::Undefined
        })),
    ));
}

fn is_selector_list(text: &str) -> bool {
    !text.contains(['{', '}', '@']) && crate::css::parse_stylesheet(&alloc::format!("{text}{{top:0}}")).rules.len() == 1
}

fn style(vm: &mut Vm) -> JsValue {
    let rule = vm.current_this.clone();
    let known = rule.get_property(STYLE);
    if known.is_object() {
        return known;
    }
    let source = rule.get_property(TEXT).to_js_string();
    let style = element::style_of_rule(vm, parts(&source).1);
    rule.set_hidden_property(STYLE.into(), style.clone());
    style
}

pub(super) fn is_edited(rule: &JsValue) -> bool {
    matches!(rule.get_property(NEW_SELECTOR), JsValue::String(_))
        || element::edited_rule_text(&rule.get_property(STYLE)).is_some()
}

pub(super) fn text(rule: &JsValue) -> String {
    let source = rule.get_property(TEXT).to_js_string();
    let (new, selector) = (element::edited_rule_text(&rule.get_property(STYLE)), rule.get_property(NEW_SELECTOR));
    if new.is_none() && !matches!(selector, JsValue::String(_)) {
        return source;
    }
    let (prelude, own, nested) = parts(&source);
    let prelude = if let JsValue::String(selector) = &selector { selector } else { prelude };
    let own = new.as_deref().unwrap_or(own).trim().trim_end_matches(';');
    let end = if own.is_empty() { "" } else { "; " };
    alloc::format!("{prelude} {{ {own}{end}{nested}}}")
}

/// Selector, own declarations and what follows from the first nested rule on.
fn parts(text: &str) -> (&str, &str, &str) {
    let (prelude, body) = text.split_once('{').unwrap_or((text, ""));
    let body = body.trim_end();
    let body = body.strip_suffix('}').unwrap_or(body);
    let (mut own, mut depth, mut quote, mut at) = (0, 0i32, 0u8, 0);
    let bytes = body.as_bytes();
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            mark if quote != 0 => if mark == quote { quote = 0 },
            mark @ (b'"' | b'\'') => quote = mark,
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at = body[at + 2..].find("*/").map_or(bytes.len(), |length| at + length + 3);
            }
            b'(' => depth += 1,
            b')' => depth -= 1,
            b';' if depth <= 0 => own = at + 1,
            b'{' if depth <= 0 => return (prelude.trim(), &body[..own], &body[own..]),
            _ => {}
        }
        at += 1;
    }
    (prelude.trim(), body, "")
}

#[test]
fn scripts_change_declarations_and_selectors_of_rules() {
    let mut page = crate::WebView::new_headless(500, 300);
    page.set_html("<style id=s>#a{color:rgb(1,0,0);top:3px;& b{color:rgb(2,0,0)}}@media all{#c{color:rgb(3,0,0)}}\
        :root{--k:rgb(4,0,0)}#d{color:var(--k)}@keyframes q{from{top:1px}}#e::before,p:hover{top:0}</style>\
        <p id=a>a<b id=b>b</b><p id=c>c<p id=d>d");
    page.execute_js(&[String::from("
        const log=[],R=document.getElementById('s').sheet.cssRules,a=R[0].style;
        const color=id=>getComputedStyle(document.getElementById(id)).color.slice(4,5);
        const note=(...more)=>log.push(['a','b','c','d'].map(color).join('')+more.join());
        note(a.color,a.length,a===R[0].style);
        a.color='rgb(5,0,0)';note(a.getPropertyValue('color'));
        a.setProperty('color','rgb(6,0,0)','important');note(a.getPropertyPriority('color'));
        a.opacity='much';note(a.opacity);
        note(a.removeProperty('color'),a.length);
        a.cssText='color:rgb(7,0,0)';note(a.top);
        R[0].style='color: rgb(8,0,0); left: 1px';note(R[0].cssText);
        R[1].cssRules[0].style.color='rgb(9,0,0)';note();
        R[2].style.setProperty('--k','rgb(1,0,0)');note(R[2].style.getPropertyValue('--k'));
        R[0].selectorText='#a, #c';note(R[0].selectorText);
        R[0].selectorText='#a,,';note(R[0].selectorText);
        R[4].cssRules[0].style.top='9px';note(R[4].cssText.replace(/\\s+/g,' '));
        R[5].selectorText='i::after';note(R[5].cssText);
        note(document.getElementById('s').textContent.length);
        log.forEach(line=>console.log(line))")]);
    let lines = page.js_console();
    assert_eq!(lines, [
        "1234rgb(1,0,0),2,true", "5234rgb(5,0,0)", "6234important", "6234", "0234rgb(6,0,0),1", "7234",
        "8234#a { color: rgb(8,0,0); left: 1px; & b{color:rgb(2,0,0)}}", "8294", "8291rgb(1,0,0)", "8291#a, #c", "8291#a, #c",
        "8291@keyframes q { from { top: 9px; } }", "8291i::after { top:0; }", "8291173",
    ], "{lines:#?}");
}
