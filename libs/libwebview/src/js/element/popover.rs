//! The state of popovers, and the input that opens and closes them without a
//! script of the page. Everything else is in `webapi/popover.js`.
use super::*;
use crate::dom::{Dom, POPOVER};

/// `__popover(element, open)`
pub(in crate::js) fn mark(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(node) = args.first() else { return JsValue::Undefined };
    let node_id = extract_node_id(node);
    let open = args.get(1).is_some_and(JsValue::to_boolean);
    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(if open {
            DomMutation::SetAttribute { node_id, name: POPOVER.into(), value: String::new() }
        } else {
            DomMutation::RemoveAttribute { node_id, name: POPOVER.into() }
        });
    }
    JsValue::Undefined
}

/// Whether an event on this path can open or close a popover.
pub(in crate::js) fn concerned(dom: &Dom, path: &[usize], event: &str, escape: bool) -> bool {
    match event {
        "click" => dom.has_popover() || path.iter().any(|&id| dom.attr(id, "popovertarget").is_some()),
        "keydown" => escape && dom.has_popover(),
        _ => false,
    }
}

/// Tell the popovers about input. True if they have used it.
pub(in crate::js) fn input(vm: &mut Vm, what: &str, target: &JsValue) -> bool {
    let window = vm.get_global("window");
    let input = vm.get_property_invoking_getter(&window, "__popoverInput");
    let used = vm.call_value(&input, &[JsValue::String(what.into()), target.clone()], window);
    used.to_boolean()
}

#[cfg(test)]
mod tests {
    use crate::WebView;

    fn log(page: &mut WebView, script: &str) -> alloc::string::String {
        page.js_runtime().console.clear();
        page.execute_js(&[script.into()]);
        page.js_runtime().console.join("|")
    }

    #[test]
    fn popovers_open_by_buttons_and_close_by_clicks_beside_them() {
        let mut page = WebView::new_headless(500, 300);
        page.set_html("<body style='margin:0'><button id=b popovertarget=p style='position:absolute;left:0;top:0;width:50px;height:20px'>x</button>\
            <div style='position:absolute;overflow:hidden;width:9px;height:9px;top:40px'><div id=p popover style='width:100px;height:50px;border:0;padding:0'>\
            <i id=i>in</i></div></div><div id=m popover=manual>m</div>");
        let state = "console.log([p,m].map(e => e.matches(':popover-open') + ' ' + getComputedStyle(e).display).join())";
        assert_eq!(log(&mut page, state), "false none,false none");
        let at = |page: &WebView, id: &str| {
            let dom = page.dom().unwrap();
            let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
            page.node_bounds(node).unwrap()
        };
        page.dispatch_click_at_viewport(5, 5, 0);
        assert_eq!(log(&mut page, state), "true block,false none");
        // Centered above the page, outside the box that would clip it.
        assert_eq!(at(&page, "p"), (200, 125, 100, 50));
        page.dispatch_click_at_viewport(205, 130, 0);
        assert_eq!(log(&mut page, state), "true block,false none");
        page.dispatch_click_at_viewport(5, 5, 0);
        assert_eq!(log(&mut page, state), "false none,false none");
        log(&mut page, "m.showPopover(); p.showPopover()");
        page.dispatch_click_at_viewport(450, 250, 0);
        assert_eq!(log(&mut page, state), "false none,true block");
        assert_eq!(log(&mut page, "p.addEventListener('beforetoggle', e => { console.log(e.type, e.newState); e.preventDefault() });\
            console.log(p.togglePopover(), m.togglePopover(), m.popover, p.popover, b.popover, b.popoverTargetElement === p, b.popoverTargetAction);\
            try { b.showPopover() } catch (e) { console.log(e.name) } console.log(p.outerHTML.length < 200, p.getAttributeNames().join())"),
            "beforetoggle open|false false manual auto null true toggle|NotSupportedError|true id,popover,style");
    }
}
