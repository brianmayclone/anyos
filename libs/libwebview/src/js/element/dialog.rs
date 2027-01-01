//! Native methods for live HTML dialog elements.
use super::*;

pub(super) fn install(obj: &mut JsObject) {
    obj.set("show".into(), native_fn("show", |vm, _| show(vm, false)));
    obj.set(
        "showModal".into(),
        native_fn("showModal", |vm, _| show(vm, true)),
    );
    obj.set("close".into(), native_fn("close", close));
    obj.set("returnValue".into(), JsValue::String(String::new().into()));
    install_open(obj);
}

/// The `open` property of dialogs and `<details>` reflects the attribute.
pub(super) fn install_open(obj: &mut JsObject) {
    obj.properties.insert(
        "open".into(),
        Property::accessor(
            Some(native_fn("get open", |vm, _| JsValue::Bool(open(vm)))),
            Some(native_fn("set open", |vm, args| {
                set_open(vm, args.first().is_some_and(JsValue::to_boolean));
                JsValue::Undefined
            })),
        ),
    );
}

fn open(vm: &mut Vm) -> bool {
    let id = this_node_id(vm);
    !super::super::live_attribute(vm, id, "open").is_null()
}

fn set_open(vm: &mut Vm, value: bool) {
    let name = JsValue::String("open".into());
    if value {
        el_set_attribute(vm, &[name, JsValue::String(String::new().into())]);
    } else {
        el_remove_attribute(vm, &[name]);
    }
}

fn show(vm: &mut Vm, modal: bool) -> JsValue {
    if open(vm) {
        return JsValue::Undefined;
    }
    let id = this_node_id(vm);
    let previous = vm.get_global("document").get_property("__activeElement");
    vm.current_this
        .set_hidden_property("__dialogPreviousFocus".into(), previous);
    set_open(vm, true);
    if modal {
        if let Some(bridge) = get_bridge(vm) {
            bridge
                .mutations
                .push(DomMutation::PromoteDialog { node_id: id });
        }
    }
    el_focus(vm, &[])
}

fn close(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !open(vm) {
        return JsValue::Undefined;
    }
    let target = vm.current_this.clone();
    let id = this_node_id(vm);
    if let Some(value) = args.first().filter(|v| !v.is_undefined()) {
        target.set_property("returnValue".into(), JsValue::String(value.to_js_string().into()));
    }
    set_open(vm, false);
    let previous = target.get_property("__dialogPreviousFocus");
    target.set_hidden_property("__dialogPreviousFocus".into(), JsValue::Null);
    if previous.is_object() {
        vm.current_this = previous;
        el_focus(vm, &[]);
        vm.current_this = target;
    } else {
        el_blur(vm, &[]);
    }
    dispatch_synthetic_event(vm, super::super::event_listener_node_key(id), "close", None);
    JsValue::Undefined
}

pub(in crate::js) fn cancel_dialog(vm: &mut Vm, id: usize) {
    let saved = vm.current_this.clone();
    vm.current_this = make_element(vm, id as i64);
    if open(vm) && dispatch_synthetic_event(vm, id, "cancel", None) {
        close(vm, &[]);
    }
    vm.current_this = saved;
}

/// Dialog submission is local even outside a dialog. Never enqueue it as
/// navigation. Both real submit events and script activation end up here.
pub(in crate::js) fn finish_dialog_form(vm: &mut Vm, form: i64, submitter: Option<i64>) {
    let mut parent = read_parent_id(vm, form);
    // A pending virtual tree has not yet passed the arena insertion checks.
    let limit = get_bridge(vm).map_or(0, |b| b.dom().nodes.len() + b.virtual_nodes.len());
    for _ in 0..limit {
        if parent == -9999 {
            return;
        }
        if read_tag_name(vm, parent) == "DIALOG" {
            let saved = vm.current_this.clone();
            vm.current_this = make_element(vm, parent);
            if let Some(id) = submitter {
                let value = super::super::live_attribute(vm, id, "value");
                let value = if value.is_null() {
                    JsValue::String(String::new().into())
                } else {
                    value
                };
                close(vm, &[value]);
            } else {
                close(vm, &[]);
            }
            vm.current_this = saved;
            return;
        }
        parent = read_parent_id(vm, parent);
    }
}

/// Tell the form about its submission. Return true when nothing is left to
/// do: the event was canceled, or the form belongs to a dialog.
pub(super) fn script_submit(
    vm: &mut Vm,
    form: i64,
    submitter: Option<i64>,
    dispatch: bool,
) -> bool {
    let method = submitter
        .map(|id| super::super::live_attribute(vm, id, "formmethod"))
        .filter(|value| !value.is_null())
        .unwrap_or_else(|| super::super::live_attribute(vm, form, "method"));
    let local = matches!(method, JsValue::String(s) if s.eq_ignore_ascii_case("dialog"));
    if dispatch {
        let saved = vm.current_this.clone();
        let target = make_element(vm, form);
        if target.get_property("__submittingDialog").to_boolean()
            || !form_owner::validate(vm, &target, submitter)
        {
            return true;
        }
        target.set_hidden_property("__submittingDialog".into(), JsValue::Bool(true));
        vm.current_this = target.clone();
        let data = super::super::EventData::Submit { submitter };
        let evt = super::super::build_event_object(vm, "submit", &data, target.clone(), true, true);
        let allowed = dispatch_synthetic_event(
            vm,
            super::super::event_listener_node_key(form),
            "submit",
            Some(evt),
        );
        target.set_hidden_property("__submittingDialog".into(), JsValue::Bool(false));
        vm.current_this = saved;
        if !allowed {
            return true;
        }
    }
    if local {
        finish_dialog_form(vm, form, submitter);
    }
    local
}

#[cfg(test)]
mod tests {
    use crate::{js::EventData, WebView};
    use alloc::string::String;

    fn escape(view: &mut WebView) {
        view.dispatch_canvas_key(
            true,
            EventData::Keyboard {
                key: "Escape".into(),
                code: "Escape".into(),
                key_code: 27,
                which: 27,
                char_code: 0,
                ctrl_key: false,
                alt_key: false,
                shift_key: false,
                meta_key: false,
                repeat: false,
                is_composing: false,
            },
        );
    }

    #[test]
    fn native_modal_blocks_background_links_and_returns_choice() {
        let mut page = WebView::new(500, 300);
        page.set_html_no_js(r#"<html><body>
          <div style="overflow:hidden;height:5px"><dialog id="d" style="width:200px;height:120px">
          <a style="display:block;width:100px;height:60px" href="/choice">Choose</a>
          </dialog></div>
          <a href="/page" style="display:block;position:fixed;inset:0;width:500px;height:300px;z-index:9999">Page</a>
        </body></html>"#);
        page.relayout();
        assert_eq!(page.hit_test_link_viewport(30, 30, 0), Some("/page"));
        page.execute_js(&[String::from(r#"
            var d=document.getElementById("d");
            d.addEventListener("close",function(){ console.log("choice:"+d.returnValue+":"+d.open); });
            d.showModal();
            console.log("shown:"+d.open);
        "#)]);
        page.relayout();
        assert!(
            page.js_console().iter().any(|s| s.contains("shown:true")),
            "{:?}",
            page.js_console()
        );
        assert_eq!(page.hit_test_link_viewport(30, 30, 0), None);
        assert_eq!(page.hit_test_link_viewport(175, 115, 0), Some("/choice"));
        page.execute_js(&["d.close('decline');d.close();".into()]);
        page.relayout();
        assert_eq!(page.hit_test_link_viewport(30, 30, 0), Some("/page"));
        assert_eq!(
            page.js_console()
                .iter()
                .filter(|s| s.contains("choice:decline:false"))
                .count(),
            1,
            "{:?}",
            page.js_console()
        );
    }

    #[test]
    fn native_modal_created_and_promoted_in_one_script() {
        let mut page = WebView::new(500, 300);
        page.set_html_no_js("<body><button id='launch'>Open</button></body>");
        page.execute_js(&[r#"
            var launch=document.getElementById("launch");
            launch.focus();
            var dialog=document.createElement("dialog");
            document.body.appendChild(dialog);
            dialog.showModal();
            console.log("visible:"+dialog.open);
        "#
        .into()]);
        let modal = page
            .dom()
            .unwrap()
            .active_modal()
            .expect("connected dialog");
        assert!(page.js_console().iter().any(|s| s.contains("visible:true")));
        assert!(!page.interactive_target(0));
        assert!(page.interactive_target(modal));
        page.execute_js(&[
            "dialog.close();console.log('restored:'+(document.activeElement===launch));".into(),
        ]);
        assert!(page.dom().unwrap().active_modal().is_none());
        assert!(
            page.js_console()
                .iter()
                .any(|s| s.contains("restored:true")),
            "{:?}",
            page.js_console()
        );
    }

    #[test]
    fn native_modal_form_submit_is_cancelable_and_stays_local() {
        let mut page = WebView::new(500, 300);
        page.set_html_no_js(
            r#"<body>
            <dialog id="d"><form id="f" method="DiALog">
            <button id="b" value="no">Decline</button>
            </form></dialog>
            <form method="dialog"><button id="orphan">No dialog</button></form>
        </body>"#,
        );
        page.execute_js(&[r#"
            var d=document.getElementById("d"), f=document.getElementById("f"),
                b=document.getElementById("b"), canceled=false;
            f.addEventListener("submit",function(e){
                console.log("button:"+(e.submitter===b));
                if(!canceled){ e.preventDefault(); canceled=true; }
            });
            d.addEventListener("close",function(){ console.log("choice:"+d.returnValue); });
            d.showModal();
        "#
        .into()]);
        let find = |name| {
            let dom = page.dom().unwrap();
            (0..dom.nodes.len())
                .find(|&id| dom.attr(id, "id") == Some(name))
                .unwrap()
        };
        let button = find("b");
        let orphan = find("orphan");
        assert!(!page.dispatch_submit_for_node(button));
        assert!(page.dom().unwrap().active_modal().is_some());
        assert!(!page.dispatch_submit_for_node(button));
        assert!(page.dom().unwrap().active_modal().is_none());
        assert_eq!(
            page.js_console()
                .iter()
                .filter(|s| s.contains("button:true"))
                .count(),
            2
        );
        assert!(
            page.js_console().iter().any(|s| s.contains("choice:no")),
            "{:?}",
            page.js_console()
        );
        assert!(!page.dispatch_submit_for_node(orphan));
        assert!(page.form_action_for_node(orphan).is_none());
        assert!(page.form_action_for_node(button).is_none());
    }

    #[test]
    fn native_modal_script_submission_uses_submitter_override() {
        let mut page = WebView::new(500, 300);
        page.set_html_no_js(
            r#"<body>
            <dialog id="d"><form id="f" method="get">
            <button id="b" formmethod="dialog" value="ok">Allow</button>
            </form></dialog>
        </body>"#,
        );
        page.execute_js(&[r#"
            var d=document.getElementById("d"), f=document.getElementById("f"),
                b=document.getElementById("b");
            f.addEventListener("submit",function(e){ console.log("submitted:"+(e.submitter===b)); });
            d.addEventListener("close",function(){ console.log("choice:"+d.returnValue); });
            d.showModal(); f.requestSubmit(b);
            d.showModal(); b.click();
            f.setAttribute("method","dialog"); d.showModal();f.submit();
        "#.into()]);
        assert!(page.dom().unwrap().active_modal().is_none());
        assert!(page.drain_form_submits().is_empty());
        assert_eq!(
            page.js_console()
                .iter()
                .filter(|s| s.contains("submitted:true"))
                .count(),
            2,
            "{:?}",
            page.js_console()
        );
        assert_eq!(
            page.js_console()
                .iter()
                .filter(|s| s.contains("choice:ok"))
                .count(),
            3,
            "{:?}",
            page.js_console()
        );
    }

    #[test]
    fn native_modal_escape_respects_cancel_and_stack() {
        let mut page = WebView::new(500, 300);
        page.set_html_no_js(r#"<body><dialog id="a">A</dialog><dialog id="b">B</dialog></body>"#);
        page.execute_js(&[r#"
            var a=document.getElementById("a"),b=document.getElementById("b");
            a.showModal(); b.showModal();
            var first=true;
            b.addEventListener("cancel", function(e){if(first){first=false;e.preventDefault();}});
        "#
        .into()]);
        assert_eq!(page.dom().unwrap().modal_dialogs.len(), 2);
        escape(&mut page);
        assert_eq!(page.dom().unwrap().modal_dialogs.len(), 2);
        escape(&mut page);
        assert_eq!(page.dom().unwrap().modal_dialogs.len(), 1);
        escape(&mut page);
        assert_eq!(page.dom().unwrap().modal_dialogs.len(), 0);
        page.execute_js(&[
            "a.show(); b.open=true;console.log('normal:'+a.open+':'+b.open);".into(),
        ]);
        assert!(page
            .js_console()
            .iter()
            .any(|s| s.contains("normal:true:true")));
        assert!(page.dom().unwrap().modal_dialogs.is_empty());
    }
}
