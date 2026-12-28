//! Programs that the owner of a page runs in it.
use super::*;

impl JsRuntime {
    /// The last value as JSON. Errors go to the owner, not to the page.
    pub(crate) fn run_for_owner(&mut self, source: &str, dom: &Dom) -> Result<String, String> {
        let mut result = Err(String::new());
        self.run_with_dom(dom, |engine| {
            engine.clear_last_exception();
            let value = engine.eval(source);
            let vm = engine.vm();
            let mut json = JsValue::Undefined;
            if vm.last_exception.is_none() && vm.pending_exception.is_none() {
                json = libjs::vm::native_json::json_stringify(vm, &[value]);
            }
            result = match vm.last_exception.take().or(vm.pending_exception.take()) {
                Some(error) => Err(js_exception_summary(&error)),
                None => Ok(match json {
                    JsValue::String(text) => String::from(text.as_str()),
                    _ => "null".into(),
                }),
            };
            vm.pending_exception = None;
            JsValue::Undefined
        });
        result
    }
}
