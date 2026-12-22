//! Document-side Fetch delivery. JS wrappers stay on the owning event loop.
//! The worker retains the complete body and sends coalesced prefixes so a
//! reader can advance before EOF. Whole-body consumers still wait for EOF.
use super::{http::Reply, native_fn, native_promise, readable, JsValue, Rc, RefCell, Vm, STREAM};
use alloc::vec::Vec;

#[derive(Default, Clone)]
pub(in crate::js) struct Delivery(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    offset: usize,
    responses: Vec<Branch>,
}

struct Branch {
    response: JsValue,
    whole: Option<JsValue>,
}

impl Branch {
    fn new(vm: &mut Vm, response: &JsValue) -> Self {
        response.set_hidden_property(STREAM.into(), readable::open_response(vm));
        Self {
            response: response.clone(),
            whole: None,
        }
    }

    fn send(&self, vm: &mut Vm, bytes: &[u8]) {
        if self.whole.is_some() || bytes.is_empty() {
            return;
        }
        let stream = self.response.get_property(STREAM);
        if readable::response_closed(&stream) {
            return;
        }
        let buffer = super::snapshot_buffer(vm, bytes);
        readable::append_response(vm, &stream, &buffer);
    }
}

impl Delivery {
    pub(in crate::js) fn cancelled(&self) -> bool {
        let mut state = self.0.borrow_mut();
        if state.offset == 0 {
            return false; // no prefix published yet
        }
        state.responses.retain(|branch| {
            branch.whole.is_some()
                || !readable::response_closed(&branch.response.get_property(STREAM))
        });
        state.responses.is_empty()
    }

    pub(in crate::js) fn contains(&self, response: &JsValue) -> bool {
        self.0
            .borrow()
            .responses
            .iter()
            .any(|b| b.response.strict_eq(response))
    }

    pub(super) fn add_clone(&self, vm: &mut Vm, source: &JsValue, clone: &JsValue) -> bool {
        // Each live branch owns a private mutable byte queue. Bound the
        // amplification while the transport still has an unknown length.
        self.cancelled();
        if self.0.borrow().responses.len() >= 4 {
            return false;
        }
        let branch = Branch::new(vm, clone);
        // Only unlocked, undisturbed streams can be cloned. All previously
        // delivered bytes are therefore still queued on this branch.
        readable::copy_response(
            vm,
            &source.get_property(STREAM),
            &clone.get_property(STREAM),
        );
        self.0.borrow_mut().responses.push(branch);
        true
    }

    pub(in crate::js) fn chunk(&self, vm: &mut Vm, promise: JsValue, mut head: Reply) -> JsValue {
        let bytes = core::mem::take(&mut head.response.body);
        let mut state = self.0.borrow_mut();
        if state.offset == 0 {
            let Ok(response) = super::response(vm, Some(head)) else {
                return promise;
            };
            state.responses.push(Branch::new(vm, &response));
            native_promise::settle_host_promise(vm, &promise, Ok(response));
        }
        state.offset += bytes.len();
        for branch in &state.responses {
            branch.send(vm, &bytes);
        }
        promise
    }

    pub(in crate::js) fn error(&self, vm: &mut Vm, reason: JsValue) {
        for branch in self.0.take().responses {
            let stream = branch.response.get_property(STREAM);
            readable::close_response(vm, &stream, Some(reason.clone()));
            if let Some(waiter) = branch.whole {
                native_promise::settle_host_promise(vm, &waiter, Err(reason.clone()));
            }
        }
    }

    pub(in crate::js) fn finish(
        &self,
        vm: &mut Vm,
        promise: JsValue,
        reply: Option<Reply>,
    ) -> JsValue {
        let offset = self.0.borrow().offset;
        if offset == 0 {
            return super::complete(vm, promise, reply);
        }
        let Some(reply) = reply.filter(|r| r.response.body.len() >= offset) else {
            self.error(vm, vm.make_type_error("Incomplete response body"));
            return promise;
        };
        let bytes = &reply.response.body;
        for branch in self.0.take().responses {
            let stream = branch.response.get_property(STREAM);
            branch.send(vm, &bytes[offset..]);
            readable::close_response(vm, &stream, None);
            if let Some(waiter) = branch.whole {
                // Use the ordinary body conversion without consuming twice.
                let body = JsValue::new_object();
                body.set_hidden_property("__body".into(), super::snapshot_buffer(vm, bytes));
                body.set_property("headers".into(), branch.response.get_property("headers"));
                native_promise::settle_host_promise(vm, &waiter, Ok(body));
            } else if !readable::disturbed(&stream) {
                branch
                    .response
                    .set_hidden_property("__body".into(), super::snapshot_buffer(vm, bytes));
            }
        }
        promise
    }
}

pub(super) fn wait(vm: &mut Vm, convert: fn(&mut Vm, &[JsValue]) -> JsValue) -> Option<JsValue> {
    let source = vm.current_this.clone();
    let delivery = super::super::xhr_async::queue(vm)?.delivery(&source)?;
    let mut state = delivery.0.borrow_mut();
    let branch = state
        .responses
        .iter_mut()
        .find(|b| b.response.strict_eq(&source))?;
    let waiter = native_promise::make_pending_promise(vm);
    branch.whole = Some(waiter.clone());
    drop(state);
    let callback = native_fn("convertBody", convert);
    vm.current_this = waiter;
    let pending = native_promise::promise_then(vm, &[callback]);
    vm.current_this = source;
    Some(pending)
}

pub(super) fn invoke(
    vm: &mut Vm,
    args: &[JsValue],
    convert: fn(&mut Vm, &[JsValue]) -> JsValue,
) -> JsValue {
    let saved = core::mem::replace(&mut vm.current_this, args[0].clone());
    let result = convert(vm, &[]);
    vm.current_this = saved;
    result
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::{
        html,
        js::{JsRuntime, ScriptResponse, XhrJob},
    };

    fn runtime() -> JsRuntime {
        let mut rt = JsRuntime::new();
        rt.set_script_transport("https://example.test/", |_| panic!("unexpected fallback"));
        rt.set_stream_transport(|req, emit| {
            let head = || ScriptResponse {
                status: 200,
                headers: vec![("Content-Type".into(), "text/plain".into())],
                ..Default::default()
            };
            emit(head(), b"ab");
            emit(head(), b"abcd");
            if req.url.ends_with("broken") {
                return None;
            }
            Some(ScriptResponse {
                body: b"abcdef".to_vec(),
                ..head()
            })
        });
        rt.set_xhr_worker(XhrJob::run);
        rt
    }

    #[test]
    fn progressive_fetch_delivers_early_data_and_preserves_clones_and_whole_bodies() {
        let mut rt = runtime();
        let dom = html::parse("<body></body>");
        rt.execute_script_sources(
            &dom,
            "https://example.test/",
            &[r#"
            window.log="";
            fetch('/stream',{method:"POST"}).then(r=>{
              const a=r.clone(), b=a.clone(), c=r.clone();
              const reader=r.body.getReader();
              reader.read().then(x=>{window.log+="first"+x.value.length;x.value[0]=0;});
              reader.read().then(x=>window.log+="next"+x.value.length);
              reader.read().then(x=>window.log+=x.done);
              a.text().then(x=>window.text=x);
              b.arrayBuffer().then(x=>window.binary=new Uint8Array(x)[0]);
              c.blob().then(x=>window.blob=x.size);
            })
        "#
            .into()],
        );
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(
            rt.eval_with_dom("window.log+'/'+typeof window.text", &dom)
                .to_js_string(),
            "first2/undefined"
        );
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(
            rt.eval_with_dom(
                "[window.log,window.text,window.binary,window.blob].join('/')",
                &dom
            )
            .to_js_string(),
            "first2next4true/abcdef/97/6"
        );
    }

    #[test]
    fn progressive_partial_fetch_exposes_range_metadata_only_when_permitted() {
        let mut rt = runtime();
        rt.set_stream_transport(|req, emit| {
            assert_eq!(req.headers, vec![("range".into(), "bytes=2-5".into())]);
            let head = || ScriptResponse {
                status: 206,
                headers: vec![
                    ("Access-Control-Allow-Origin".into(), "https://example.test".into()),
                    ("Access-Control-Expose-Headers".into(), "Content-Range".into()),
                    ("Content-Range".into(), "bytes 2-5/6".into()),
                ],
                ..Default::default()
            };
            assert!(emit(head(), b"cd"));
            Some(ScriptResponse { body: b"cdef".to_vec(), ..head() })
        });
        let dom = html::parse("<body></body>");
        rt.execute_script_sources(&dom, "https://example.test/", &[r#"
            fetch('https://media.test/x',{headers:{Range:"bytes=2-5"}}).then(r=>{
              window.log=r.status+"/"+r.headers.get("content-range");
              r.clone().text().then(text=>window.log+="/"+text);
              r.body.getReader().read().then(x=>window.log+="/"+x.value.length);
            });
        "#.into()]);
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "206/bytes 2-5/6/2");
        rt.tick_with_budget(&dom, 16, 1);
        assert_eq!(rt.eval_with_dom("window.log", &dom).to_js_string(), "206/bytes 2-5/6/2/cdef");
    }

    #[test]
    fn progressive_fetch_never_exposes_denied_or_opaque_response_bytes() {
        let mut rt = runtime();
        let dom = html::parse("<body></body>");
        rt.execute_script_sources(
            &dom,
            "https://example.test/",
            &[r#"
            window.log="";
            fetch('https://other.test/x').then(r=>window.log+="leak",e=>window.log+="denied");
            fetch('https://other.test/y',{mode:'no-cors'}).then(r=>window.log+=r.body===null);
        "#
            .into()],
        );
        rt.tick_with_budget(&dom, 16, 2);
        assert_eq!(
            rt.eval_with_dom("window.log", &dom).to_js_string(),
            "deniedtrue"
        );
    }

    #[test]
    fn progressive_fetch_errors_reach_readers_and_pending_whole_body_consumers() {
        for abort in [false, true] {
            let mut rt = runtime();
            let dom = html::parse("<body></body>");
            rt.execute_script_sources(
                &dom,
                "https://example.test/",
                &[r#"
                window.ctrl=new AbortController();
                fetch('/broken',{signal:window.ctrl.signal}).then(r=>{
                  r.clone().text().then(()=>window.text='bad',e=>window.text=e.name);
                  const reader=r.body.getReader();
                  reader.read();
                  reader.read().then(()=>window.log='bad',e=>window.log=e.name);
                });
            "#
                .into()],
            );
            rt.tick_with_budget(&dom, 16, 1);
            if abort {
                rt.eval_with_dom("window.ctrl.abort()", &dom);
            }
            rt.tick_with_budget(&dom, 16, 2);
            assert_eq!(
                rt.eval_with_dom("window.log+'/'+window.text", &dom)
                    .to_js_string(),
                if abort {
                    "AbortError/AbortError"
                } else {
                    "TypeError/TypeError"
                }
            );
        }
    }

    #[test]
    fn progressive_fetch_yields_to_cached_get_and_drops_cancelled_clones() {
        let mut rt = JsRuntime::new();
        let base = "https://example.test/";
        rt.set_same_origin_get(base, |_| panic!("unexpected cache bypass"));
        rt.set_cacheable_same_origin_get(|_| Some((200, b"cached".to_vec())));
        rt.set_script_transport(base, |_| panic!("unexpected transport"));
        rt.set_stream_transport(|req, emit| {
            assert_eq!(req.method, "POST");
            let head = || ScriptResponse {
                status: 200,
                ..Default::default()
            };
            assert!(emit(head(), b"a"));
            Some(ScriptResponse {
                body: b"abc".to_vec(),
                ..head()
            })
        });
        rt.set_xhr_worker(XhrJob::run);
        let dom = html::parse("<body></body>");
        rt.execute_script_sources(
            &dom,
            base,
            &[r#"
            window.log="";
            fetch('/stream',{method:"POST"}).then(r=>{
                for(let i=0;i<8;i++)r.clone().body.cancel();
                r.clone().text().then(t=>window.log+=t);
                r.body.getReader().cancel();
                window.log+="start";
            });
            fetch('/cached').then(r=>r.text()).then(t=>window.log+=t);
        "#
            .into()],
        );
        for expected in ["start", "startcached", "startcachedabc"] {
            rt.tick_with_budget(&dom, 16, 1);
            assert_eq!(
                rt.eval_with_dom("window.log", &dom).to_js_string(),
                expected
            );
        }
    }
}
