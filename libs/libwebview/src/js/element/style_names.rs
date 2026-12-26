//! Names of the style properties on `CSSStyleDeclaration.prototype`.
//!
//! Pages read `style.x`, or ask `"x" in style`, to find out what an engine
//! supports. Unset properties are empty strings (CSSOM, 6.7.2).
use super::*;

/// Properties `css::parse_property` knows, without their aliases.
const NAMES: &str = "display fill stroke color background-color background font-size font-weight font-style direction \
    writing-mode text-align text-decoration text-indent line-height vertical-align inline-size block-size width height \
    max-width min-width max-height min-height margin margin-top margin-right margin-bottom margin-left padding \
    padding-top padding-right padding-bottom padding-left border border-top border-right border-bottom border-left \
    border-color border-width border-style border-radius border-collapse border-spacing border-top-width \
    border-right-width border-bottom-width border-left-width border-top-color border-right-color border-bottom-color \
    border-left-color border-top-style border-right-style border-bottom-style border-left-style border-top-left-radius \
    border-top-right-radius border-bottom-right-radius border-bottom-left-radius list-style-type list-style \
    list-style-position white-space overflow overflow-x overflow-y position top right bottom left z-index \
    flex-direction flex-wrap flex-flow justify-content align-items align-self justify-self place-items place-self \
    place-content align-content flex-grow flex-shrink flex-basis flex gap grid-gap row-gap grid-row-gap column-gap \
    grid-column-gap order box-sizing float clear opacity visibility text-transform cursor table-layout font-family \
    letter-spacing word-spacing word-break overflow-wrap word-wrap text-overflow outline outline-color outline-style \
    outline-width outline-offset box-shadow text-shadow background-image background-origin background-position \
    background-position-x background-position-y background-repeat background-size transform transform-origin content \
    object-fit filter aspect-ratio inset clip-path clip text-decoration-color text-decoration-style \
    text-decoration-thickness text-underline-offset font-variant tab-size counter-reset counter-increment transition \
    transition-property transition-duration transition-timing-function transition-delay animation animation-name \
    animation-duration animation-timing-function animation-delay animation-iteration-count animation-direction \
    animation-fill-mode animation-play-state grid-template-columns grid-template-rows grid-template-areas \
    grid-template grid grid-auto-columns grid-auto-rows grid-auto-flow justify-items grid-column grid-column-start \
    grid-column-end grid-row grid-row-start grid-row-end grid-area mask mask-image mask-position mask-repeat mask-size \
    mask-clip mask-origin mask-composite pointer-events backdrop-filter padding-inline padding-inline-start padding-inline-end \
    padding-block padding-block-start padding-block-end margin-inline margin-inline-start margin-inline-end \
    margin-block margin-block-start margin-block-end inset-inline inset-inline-start inset-inline-end inset-block \
    inset-block-start inset-block-end border-inline border-inline-start border-inline-start-width \
    border-inline-start-style border-inline-start-color border-inline-end border-inline-end-width \
    border-inline-end-style border-inline-end-color border-inline-width border-inline-style border-inline-color \
    min-inline-size max-inline-size border-block border-block-start border-block-start-width border-block-start-style \
    border-block-start-color border-block-end border-block-end-width border-block-end-style border-block-end-color \
    border-block-width border-block-style border-block-color min-block-size max-block-size border-start-start-radius \
    border-start-end-radius border-end-start-radius border-end-end-radius font appearance accent-color background-clip \
    color-scheme container-type container-name text-decoration-line scroll-behavior overflow-anchor resize object-position translate \
    scale rotate -webkit-text-fill-color -webkit-line-clamp -webkit-box-orient";

pub(super) fn install(prototype: &JsValue) {
    let JsValue::Object(prototype) = prototype else { return };
    let mut prototype = prototype.borrow_mut();
    let mut alias = |name: String, target: &str| {
        let bind = |function: fn(&mut Vm, &[JsValue]) -> JsValue| {
            let function = native_fn(&name, function);
            if let JsValue::Function(function) = &function {
                function.borrow_mut().bound_args.push(JsValue::String(target.into()));
            }
            function
        };
        let accessor = Property::accessor(Some(bind(read)), Some(bind(write)));
        prototype.properties.insert(name.into(), accessor);
    };
    for name in NAMES.split_ascii_whitespace() {
        let camel = camel_case(name);
        if camel != name {
            alias(name.into(), &camel);
        }
        if let Some(rest) = name.strip_prefix("-webkit-") {
            alias(camel_case(&alloc::format!("webkit-{rest}")), &camel);
        } else if crate::css::is_webkit_alias(name) {
            for prefixed in ["-webkit-", "webkit-"] {
                alias(camel_case(&alloc::format!("{prefixed}{name}")), &camel);
            }
            alias(alloc::format!("-webkit-{name}"), &camel);
        }
    }
    for name in NAMES.split_ascii_whitespace() {
        prototype.properties.insert(camel_case(name).into(), Property::data(JsValue::String("".into())));
    }
}

fn read(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    vm.current_this.get_property(&args.first().map(JsValue::to_js_string).unwrap_or_default())
}

fn write(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let ([name, value, ..], JsValue::Object(style)) = (args, vm.current_this.clone()) {
        style.borrow_mut().set(name.to_js_string(), value.clone());
    }
    JsValue::Undefined
}

#[test]
fn scripts_see_which_style_properties_exist() {
    for name in NAMES.split_ascii_whitespace() {
        assert!(crate::css::parse_property(name).is_some(), "{name}");
    }
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<body></body>");
    page.execute_js(&[String::from(r#"
        const style = document.body.style;
        style.webkitTransform = "none"; style["background-color"] = "red";
        console.log("A", "color" in style, "WebkitTransform" in style, "foo" in style, style.zIndex === "",
            style.transform, style.backgroundColor, style.cssText);
        console.log("B", getComputedStyle(document.body).webkitBoxSizing, style.getPropertyValue("-webkit-transform"));
    "#)]);
    let out = page.js_console().join("\n");
    assert!(out.contains("A true true false true none red transform: none; background-color: red;"), "{out}");
    assert!(out.contains("B content-box none"), "{out}");
}
