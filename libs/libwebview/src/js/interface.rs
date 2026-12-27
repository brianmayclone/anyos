//! Interfaces of the page whose methods lie on their prototype, visible to
//! `for…in`. Libraries such as zone.js find them there and wrap them.

use libjs::{vm::{native_ctor_fn, native_fn}, JsValue, Vm};

type Native = fn(&mut Vm, &[JsValue]) -> JsValue;

pub(super) fn interface(name: &str, construct: Native, methods: &[(&str, Native)]) -> JsValue {
    let class = native_ctor_fn(name, construct);
    if let JsValue::Function(function) = &class {
        if let Some(prototype) = &function.borrow().prototype {
            for (name, method) in methods {
                prototype.borrow_mut().set((*name).into(), native_fn(name, *method));
            }
        }
    }
    class
}

#[cfg(test)]
mod tests {
    /// What zone.js, and with it every Angular page, does to these classes.
    #[test]
    fn a_wrapper_finds_the_methods_of_observers() {
        let mut page = crate::WebView::new_headless(800, 600);
        page.set_html_no_js("<p>x</p>");
        page.eval_js_for_devtools(r#"
            const log = [];
            for (const name of ['MutationObserver', 'IntersectionObserver', 'ResizeObserver']) {
                const Original = window[name], sample = new Original(() => {});
                function Wrapped(callback) { this.inner = new Original(callback); }
                for (const key in sample) if (typeof sample[key] == 'function')
                    Wrapped.prototype[key] = function () { return this.inner[key](...arguments); };
                log.push(Object.keys(Wrapped.prototype).sort().join());
                log.push(Object.getOwnPropertyNames(sample).filter(key => typeof sample[key] == 'function').length);
                window[name] = Wrapped;
            }
            new MutationObserver(records => log.push(records.length)).observe(document.body, { childList: true });
            document.body.append('y');
        "#);
        page.eval_js_for_devtools("log.join(' ')");
        assert_eq!(page.js_console().last().unwrap(),
            "< disconnect,observe,takeRecords 0 disconnect,observe,takeRecords,unobserve 0 disconnect,observe,unobserve 0 1");
    }
}
