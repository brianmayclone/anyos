//! Frames exchange messages as serialized data. No child object or function of
//! another origin is installed in its parent's VM (or vice versa).
use super::*;
use crate::js::{self, JsRuntime};
use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;
use libjs::vm::native_json::{json_parse, json_stringify};

const LIMIT: usize = 32;
const MAX_BYTES: usize = 512 * 1024;
pub(in crate::js) type Outbox = Rc<RefCell<Vec<Post>>>;

pub(in crate::js) fn install_parent(vm: &mut Vm, win: &JsValue) {
    let proxy = JsValue::new_object();
    proxy.set_property("postMessage".into(), native_fn("postMessage", post_parent));
    for name in ["parent", "top"] {
        win.set_property(name.into(), proxy.clone());
        vm.set_global(name, proxy.clone());
    }
}

/// The page a message is for, which has to be of this origin, or a port.
pub(super) enum To {
    Window(String),
    Port(u32),
}

pub(in crate::js) struct Post {
    pub(super) to: To,
    pub(super) data: String,
    /// Ports that travel along.
    pub(super) ports: Vec<u32>,
}

/// A value as it travels.
pub(in crate::js) fn text(vm: &mut Vm, value: Option<&JsValue>) -> Option<String> {
    match json_stringify(vm, value.map(core::slice::from_ref)?) {
        JsValue::String(data) if data.len() <= MAX_BYTES => Some(data.into()),
        _ => None,
    }
}

/// `postMessage(message, targetOrigin, transfer)` or `postMessage(message, options)`.
fn post_window(vm: &mut Vm, args: &[JsValue], frame: Option<usize>) {
    let (target, transfer) = match args.get(1) {
        Some(options @ JsValue::Object(_)) => (options.get_property("targetOrigin"), options.get_property("transfer")),
        Some(target) => (target.clone(), args.get(2).cloned().unwrap_or(JsValue::Undefined)),
        None => return,
    };
    let JsValue::String(target) = target else { return };
    if target.len() > 2048 {
        return;
    }
    if let Some(data) = text(vm, args.first()) {
        let ports = ports::hand_over(vm, &transfer, frame);
        send(vm, frame, Post { to: To::Window(target.into()), data, ports });
    }
}

fn post_parent(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    post_window(vm, args, None);
    JsValue::Undefined
}

fn post_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let receiver = vm.current_this.clone();
    let frame = get_bridge(vm).and_then(|b| b.live_frames.iter().find_map(|(&id, frame)| {
        (frame.target.get_property("contentWindow").strict_eq(&receiver)).then_some(id)
    }));
    if frame.is_some() {
        post_window(vm, args, frame);
    }
    JsValue::Undefined
}

/// Let scripts of the page send messages to the page in the frame.
pub(super) fn reach(frame: &JsValue) {
    frame.get_property("contentWindow").set_property("postMessage".into(), native_fn("postMessage", post_child));
}

/// Send to an embedded page, or without one to the page around this one.
pub(super) fn send(vm: &mut Vm, frame: Option<usize>, post: Post) {
    let Some(b) = get_bridge(vm) else { return };
    let Some(id) = frame else {
        if let Some(queue) = b.parent_messages.as_ref() {
            let mut messages = queue.borrow_mut();
            if messages.len() < LIMIT
                && messages.iter().map(|post| post.data.len()).sum::<usize>() + post.data.len() <= MAX_BYTES
            {
                messages.push(post);
            }
        }
        return;
    };
    let open = b.live_frames.get(&id).is_some_and(|frame| {
        frame.page.js_runtime.parent_messages.is_some()
            && frame.is_current()
            && frame.attached(b.dom(), id)
            && !matches!(&post.to, To::Window(target) if target != "*" && !same_origin(target, &frame.page.current_url))
    });
    let Some(frame) = b.live_frames.get_mut(&id).filter(|_| open) else { return };
    let runtime = &mut frame.page.js_runtime;
    let source = runtime.engine.vm().get_global("parent");
    enqueue(runtime, source, frame.owner_origin.clone(), post, None);
}

fn enqueue(rt: &mut JsRuntime, source: JsValue, sender: String, post: Post, node: Option<usize>) {
    if rt.timers.len() >= js::MAX_PENDING_TIMERS {
        return;
    }
    let id = rt.next_timer_id;
    rt.next_timer_id += 1;
    let ports = post.ports.into_iter().map(|number| JsValue::Number(number.into())).collect();
    let args = alloc::vec![
        JsValue::String(sender.into()),
        JsValue::String(post.data.into()),
        node.map_or(JsValue::Undefined, |n| JsValue::Number(n as f64)),
        JsValue::new_array(ports),
        match post.to {
            To::Port(number) => JsValue::Number(number.into()),
            To::Window(_) => JsValue::Undefined,
        },
    ];
    push_pending_timer(
        &mut rt.timers,
        PendingTimer {
            id,
            callback: native_fn("frameMessage", deliver),
            this_arg: source,
            args,
            delay_ms: 0,
            repeat: false,
            elapsed_ms: 0,
            kind: crate::js::TimerKind::Ordinary,
        },
    );
}

fn deliver(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = vm.current_this.clone();
    let node = match args[2] {
        JsValue::Number(id) => Some(id as usize),
        _ => None,
    };
    if let Some(id) = node {
        if !get_bridge(vm).is_some_and(|b| {
            b.live_frames.get(&id).is_some_and(|f| {
                f.attached(b.dom(), id)
                    && f.target.get_property("contentWindow").strict_eq(&source)
            })
        }) {
            return JsValue::Undefined;
        }
    }
    if let JsValue::Number(number) = args[4] {
        ports::deliver(vm, node, number as u32, args[1].clone());
        return JsValue::Undefined;
    }
    let data = json_parse(vm, &args[1..2]);
    let ports = ports::take_over(vm, &args[3], node);
    let window = vm.get_global("window");
    let evt = js::window::messages::event(vm, window.clone(), data);
    js::window::messages::set_field(&evt, "origin", args[0].clone());
    js::window::messages::set_field(&evt, "source", source);
    js::window::messages::set_field(&evt, "ports", JsValue::new_array(ports));
    js::window::messages::deliver(vm, &evt);
    JsValue::Undefined
}

impl JsRuntime {
    pub(in crate::js) fn drain_frame_messages(&mut self, dom: &Dom) {
        let mut batch = Vec::new();
        for (&id, frame) in &self.live_frames {
            if !frame.attached(dom, id) {
                continue;
            }
            let Some(queue) = &frame.page.js_runtime.parent_messages else {
                continue;
            };
            for post in queue.borrow_mut().drain(..) {
                if !matches!(&post.to, To::Window(target) if target != "*" && !same_origin(target, &frame.owner_origin)) {
                    batch.push((
                        id,
                        frame.target.get_property("contentWindow"),
                        js::extract_origin(&frame.page.current_url),
                        post,
                    ));
                }
            }
        }
        for (id, source, sender, post) in batch {
            enqueue(self, source, sender, post, Some(id));
        }
    }
}

impl LiveFrame {
    pub(super) fn has_outgoing_messages(&self) -> bool {
        self.page.js_runtime.parent_messages.as_ref().is_some_and(|q| !q.borrow().is_empty())
    }
}

impl WebView {
    fn frame_at(&mut self, id: usize, x: i32, y: i32) -> Option<(&mut LiveFrame, i32, i32)> {
        if self.js_runtime.live_frames.is_empty() {
            return None;
        }
        let (left, top, w, h) = self.node_bounds(id)?;
        let frame = self.js_runtime.live_frames.get_mut(&id)?;
        if frame.projection.is_some()
            || !self
                .dom_val
                .as_ref()
                .is_some_and(|dom| frame.attached(dom, id))
        {
            return None;
        }
        let (x, y) = (x.saturating_sub(left), y.saturating_sub(top));
        if x < 0 || y < 0 || x >= w || y >= h {
            return None;
        }
        Some((frame, x, y))
    }

    pub(crate) fn dispatch_frame_scroll(&mut self, id: usize, x: i32, y: i32, pixels: i32) -> bool {
        let Some((frame, x, y)) = self.frame_at(id, x, y) else { return false };
        // Scroll the innermost overflow area first, then the frame's own
        // document. The parent viewport remains independent of both.
        if !frame.page.scroll_overflow_at(x, y.saturating_add(frame.scroll_y), pixels) {
            let limit = (frame.page.total_height() - frame.page.viewport_height as i32).max(0);
            let next = frame.scroll_y.saturating_add(pixels).clamp(0, limit);
            if next == frame.scroll_y {
                return false;
            }
            frame.scroll_y = next;
        }
        frame.dirty = true;
        self.update_child_pixels();
        true
    }

    pub(crate) fn dispatch_frame_click(&mut self, id: usize, x: i32, y: i32) -> bool {
        let Some((frame, x, y)) = self.frame_at(id, x, y) else { return false };
        frame.page.dispatch_click_at_viewport(x, y, frame.scroll_y);
        frame.dirty = true;
        // Its objects are shared, so its layout is brought up to date with them.
        frame.layout_pending |= !frame.isolated;
        self.update_child_pixels();
        true
    }

    /// Run `source` in every embedded page, for comparisons on the host.
    #[cfg(feature = "host")]
    pub fn eval_in_frames(&mut self, source: &str) -> Vec<String> {
        self.js_runtime.live_frames.values_mut().filter(|frame| frame.isolated).map(|frame| {
            frame.page.eval_js_for_devtools(source);
            alloc::format!("{} {}", frame.source, frame.page.js_console().last().cloned().unwrap_or_default())
        }).collect()
    }

    pub fn enable_frame_messaging(&mut self) {
        if self.headless {
            self.js_runtime.parent_messages = Some(Default::default());
        }
    }

    pub(super) fn install_isolated_frame(
        &mut self,
        id: usize,
        src: &str,
        target: JsValue,
        mut child: Box<WebView>,
    ) {
        child.js_runtime.own_document_realm();
        reach(&target);
        let frame = LiveFrame {
            page: child,
            isolated: true,
            scroll_y: 0,
            owner_origin: js::extract_origin(&self.current_url),
            document: target.get_property("contentDocument"),
            target,
            nodes: BTreeMap::new(),
            element_prototype: JsValue::Undefined,
            dirty: false,
            delayed_since: None,
            source: src.into(),
            prepared: None,
            layout_pending: false,
            paint_pending: false,
            projection: None,
            dense: Default::default(),
            exported: 0,
            searched: (0, 0),
        };
        self.js_runtime.live_frames.insert(id, frame);
    }
}

#[test]
fn a_frame_of_the_same_site_exchanges_messages_and_takes_clicks() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools("f.onload = null; addEventListener('message', e => { heard = [e.data, e.origin, e.source === f.contentWindow].join(); \
        if (e.data === 'ready') f.contentWindow.postMessage('welcome', '*'); })");
    let mut child = WebView::new_headless(300, 150);
    child.set_url("https://site.test/a/input.html");
    child.set_html_dom_only("<body style='margin:0'><button style='display:block;width:200px;height:80px'>OK</button></body>");
    child.enable_frame_messaging();
    child.enable_html_clicks("");
    child.execute_js(&[String::from("addEventListener('message', e => { document.title = e.data; }); parent.postMessage('ready', '*');
        document.querySelector('button').onclick = () => { document.body.style.background = '#ff0000'; parent.postMessage(document.title, 'https://site.test'); }")]);
    assert!(owner.complete_frame_navigation(id, "input.html", "https://site.test/a/input.html", Box::new(child)));
    let mut heard = |owner: &mut WebView| {
        for _ in 0..6 {
            owner.run_timers_with_budget(16, 32);
        }
        owner.eval_js_for_devtools("heard");
        owner.js_console().last().cloned().unwrap()
    };
    assert_eq!(heard(&mut owner), "< ready,https://site.test,true");
    owner.relayout();
    let (x, y, ..) = owner.node_bounds(id).unwrap();
    assert!(owner.dispatch_frame_click(id, x + 20, y + 20));
    assert_eq!(heard(&mut owner), "< welcome,https://site.test,true");
    let picture = owner.images.peek(&crate::iframe_snapshot_key(id)).unwrap();
    assert_eq!(picture.pixels[120 * 300 + 250], 0xFFFF0000);
}

#[test]
fn isolated_frame_round_trip() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools(
        r#"
        f.onload = null;
        window.addEventListener('message', e => {
            if (e.origin !== 'https://other.test' || e.source !== f.contentWindow) return;
            if (e.data.request) {
                e.source.postMessage({reply: 'wrong'}, 'https://third.test');
                e.source.postMessage({reply: 'accepted'}, 'https://other.test');
            } else globalThis.answer = e.data;
        });"#,
    );
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_dom_only("<body><button id='choice'>Settings</button></body>");
    child.enable_frame_messaging();
    child.execute_js(&[String::from(
        r#"
        window.addEventListener('message', e => {
            if (e.origin === 'https://site.test' && e.source === window.parent) {
                parent.postMessage(e.data.reply, '*');
            }
        });
        parent.postMessage({request:true}, '*');
    "#,
    )]);
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    for _ in 0..6 {
        owner.run_timers_with_budget(16, 8);
    }
    assert_eq!(
        owner
            .js_runtime
            .engine
            .vm()
            .get_global("answer")
            .to_js_string(),
        "accepted"
    );
}

#[test]
fn a_frame_no_script_has_touched_comes_alive() {
    let mut owner = WebView::new_headless(600, 400);
    owner.set_url("https://site.test/");
    owner.set_html_dom_only("<body><iframe src=input.html></iframe></body>");
    owner.execute_js(&[String::from("addEventListener('message',e=>{globalThis.answer=e.data})")]);
    let id = selector::find_first(owner.dom().unwrap(), "iframe").unwrap();
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_dom_only("<body></body>");
    child.enable_frame_messaging();
    child.execute_js(&[String::from("setTimeout(()=>Promise.resolve().then(()=>parent.postMessage('ready','*')))")]);
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    for _ in 0..4 {
        assert!(owner.has_pending_js_work() || owner.next_js_task_delay_ms().is_none());
        owner.run_timers_with_budget(16, 8);
    }
    assert_eq!(owner.js_runtime.engine.vm().get_global("answer").to_js_string(), "ready");
}

#[test]
fn click_in_visible_child_reaches_parent_as_a_message() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools(
        "f.onload=null; window.addEventListener('message',e=>{globalThis.choice=e.data;});",
    );
    owner.relayout();
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_dom_only("<body><button id='manage' style='display:block;width:120px;height:48px'>Settings</button></body>");
    child.enable_frame_messaging();
    child.execute_js(&[String::from("document.getElementById('manage').addEventListener('click',()=>parent.postMessage('settings','https://site.test'));")]);
    child.relayout();
    let b = selector::find_first(child.dom().unwrap(), "#manage").unwrap();
    let (bx, by, _, _) = child.node_bounds(b).unwrap();
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    let (x, y, _, _) = owner.node_bounds(id).unwrap();
    assert!(!owner.dispatch_click_at_viewport(x + bx + 5, y + by + 5, 0));
    for _ in 0..3 {
        owner.run_timers_with_budget(16, 8);
    }
    assert_eq!(
        owner
            .js_runtime
            .engine
            .vm()
            .get_global("choice")
            .to_js_string(),
        "settings"
    );
}

#[test]
fn frame_wheel_uses_local_coordinates_and_stops_at_boundary() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools("f.onload=null");
    owner.relayout();
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_no_js("<body style='margin:0'><div style='overflow:auto;width:80px;height:60px'><div style='height:180px'></div></div></body>");
    child.enable_frame_messaging();
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    let (x, y, _, _) = owner.node_bounds(id).unwrap();
    assert!(!owner.scroll_overflow_at(x + 95, y + 20, 120));
    assert!(owner.scroll_overflow_at(x + 20, y + 20, 120));
    assert!(!owner.scroll_overflow_at(x + 20, y + 20, 120));
    assert!(owner.scroll_overflow_at(x + 20, y + 20, -120));
}

#[test]
fn frame_resize_reports_new_dimensions_after_layout() {
    let mut child = WebView::new_headless(300, 150);
    child.set_html_dom_only("<body></body>");
    child.execute_js(&[String::from(
        "globalThis.calls=0; window.addEventListener('resize',()=>{if(innerWidth===900 && window.innerHeight===547) calls++})",
    )]);
    child.resize(900, 547);
    child.resize(900, 547);
    child.run_timers_with_budget(16, 8);
    assert_eq!(child.js_runtime.engine.vm().get_global("calls").to_number(), 1.0);
}

#[test]
fn scrolled_frame_choice_reaches_only_the_owners_cookie_queue() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools(
        "f.onload=null; window.addEventListener('message',e=>{
            if(e.origin==='https://other.test' && e.data==='optional-off')
                document.cookie='optional=off; Path=/';
        });",
    );
    owner.relayout();
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_dom_only(r#"<body style="margin:0">
        <div style="overflow:auto;width:150px;height:80px">
          <div style="height:140px"></div>
          <button id="choice" style="display:block;width:120px;height:40px">Decline</button>
        </div></body>"#);
    child.enable_frame_messaging();
    child.execute_js(&[String::from(
        "document.getElementById('choice').addEventListener('click',()=>parent.postMessage('optional-off','https://site.test'))",
    )]);
    child.relayout();
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    let (x, y, _, _) = owner.node_bounds(id).unwrap();
    assert!(owner.scroll_overflow_at(x + 25, y + 60, 120));
    owner.dispatch_click_at_viewport(x + 25, y + 60, 0);
    for _ in 0..4 {
        owner.run_timers_with_budget(16, 8);
    }
    assert!(owner.js_runtime.take_mutations().iter().any(|m| {
        matches!(m, js::DomMutation::SetCookie { value } if value == "optional=off; Path=/")
    }));
}

#[test]
fn frame_document_scroll_reaches_below_fold_button() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools(
        "f.onload=null; window.addEventListener('message',e=>{globalThis.choice=e.data;});",
    );
    owner.relayout();
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_dom_only(r#"<body style="margin:0">
        <div style="height:300px"></div>
        <button id="manage" style="display:block;width:120px;height:40px">Settings</button>
        </body>"#);
    child.enable_frame_messaging();
    child.execute_js(&[String::from(
        "document.getElementById('manage').addEventListener('click',()=>parent.postMessage('settings','https://site.test'))",
    )]);
    child.relayout();
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    let (x, y, _, h) = owner.node_bounds(id).unwrap();
    assert!(owner.scroll_overflow_at(x + 25, y + 60, 500));
    owner.dispatch_click_at_viewport(x + 25, y + h - 20, 0);
    for _ in 0..4 {
        owner.run_timers_with_budget(16, 8);
    }
    assert_eq!(owner.js_runtime.engine.vm().get_global("choice").to_js_string(), "settings");
}

#[test]
fn ports_travel_between_pages_of_different_origins() {
    let (mut owner, id) = super::tests::parent();
    owner.eval_js_for_devtools(r#"
        globalThis.log = [];
        f.onload = () => {
            const channel = new MessageChannel();
            channel.port1.onmessage = e => { log.push(e.data.got); if (e.data.got < 3) channel.port1.postMessage(e.data.got + 1); };
            f.contentWindow.postMessage('start', '*', [channel.port2]);
        };
        addEventListener('message', e => { log.push(e.data); e.ports[0].postMessage('back'); });"#);
    let mut child = WebView::new_headless(300, 150);
    let url = "https://other.test/input.html";
    child.set_url(url);
    child.set_html_dom_only("<body></body>");
    child.enable_frame_messaging();
    child.execute_js(&[String::from(r#"
        onmessage = e => {
            const port = e.ports[0];
            port.onmessage = e => port.postMessage({got: e.data});
            port.postMessage({got: 1});
            const channel = new MessageChannel();
            channel.port1.onmessage = e => port.postMessage({got: e.data});
            parent.postMessage('mine', {targetOrigin: 'https://site.test', transfer: [channel.port2]});
        };"#)]);
    assert!(owner.complete_frame_navigation(id, "input.html", url, Box::new(child)));
    for _ in 0..30 {
        owner.run_timers_with_budget(16, 8);
    }
    owner.eval_js_for_devtools("globalThis.answer = log.map(String).sort().join()");
    assert_eq!(owner.js_runtime.engine.vm().get_global("answer").to_js_string(), "1,2,3,back,mine");
}
