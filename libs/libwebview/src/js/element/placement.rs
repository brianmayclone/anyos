//! Which nodes may go where (DOM, "ensure pre-insert validity").

use super::{extract_node_id, live_parent, shadow_including_parent};
use crate::js::get_bridge;
use crate::js::window::exception;
use libjs::{JsValue, Vm};

/// Throws and returns true unless `child` is a child of `parent`.
pub(in crate::js) fn missing(vm: &mut Vm, parent: &JsValue, child: Option<&JsValue>) -> bool {
    let Some(child) = child.filter(|child| child.is_object()) else {
        vm.throw_native(vm.make_type_error("The child is not a Node."));
        return true;
    };
    let actual = live_parent(vm, child);
    let id = extract_node_id(parent);
    if actual.strict_eq(parent) || id != -9999 && extract_node_id(&actual) == id {
        return false;
    }
    exception::throw(vm, "NotFoundError", "The node is not a child of this node.");
    true
}

/// Throws and returns true if one of `nodes` cannot become a child of
/// `parent`: a document, or something that contains `parent`.
pub(super) fn refused(vm: &mut Vm, parent: &JsValue, nodes: &[JsValue]) -> bool {
    if matches!(parent.get_property("nodeType"), JsValue::Number(kind) if kind == 3. || kind == 8.) {
        exception::throw(vm, "HierarchyRequestError", "Text and comments have no children.");
        return true;
    }
    for node in nodes {
        let message = if !node.is_object() {
            let error = vm.make_type_error("The new child is not a Node.");
            vm.throw_native(error);
            return true;
        } else if node.get_property("nodeType").to_number() == 9. {
            "A document cannot be inserted into another node."
        } else if holds_nodes(vm, node) && contains(vm, node, parent) || node.strict_eq(parent) {
            "The new child contains the parent."
        } else {
            continue;
        };
        exception::throw(vm, "HierarchyRequestError", message);
        return true;
    }
    false
}

/// Most new nodes are empty, and those contain nothing.
fn holds_nodes(vm: &mut Vm, node: &JsValue) -> bool {
    if let JsValue::Array(children) = node.get_property("childNodes") {
        return children.borrow().length > 0 || node.get_property("shadowRoot").is_object();
    }
    // No script has asked for its children yet.
    let id = extract_node_id(node);
    get_bridge(vm).is_none_or(|bridge| match bridge.resolve_node_id(id) {
        Some(id) => bridge.dom().nodes.get(id).is_some_and(|node| !node.children.is_empty()),
        None => bridge.get_virtual(id).is_none_or(|node| !node.child_ids.is_empty()),
    })
}

fn contains(vm: &mut Vm, node: &JsValue, inner: &JsValue) -> bool {
    let mut at = inner.clone();
    for _ in 0..4096 {
        if !at.is_object() {
            return false;
        }
        if at.strict_eq(node) {
            return true;
        }
        at = shadow_including_parent(vm, &at);
    }
    false
}

#[cfg(all(test, feature = "host"))]
mod tests {
    fn log(script: &str) -> alloc::string::String {
        let mut page = crate::WebView::new(400, 300);
        page.set_html(&alloc::format!("<body><p id=p>x<b id=b>y</b></p><iframe id=i srcdoc='a'></iframe><script>{script}</script>"));
        page.js_console().join("\n")
    }

    #[test]
    fn documents_and_containing_nodes_cannot_be_inserted() {
        let out = log("
            const p = document.getElementById('p'), b = document.getElementById('b'), a = document.createElement('a');
            const s = document.createElement('i'), f = document.createDocumentFragment();
            a.appendChild(s);
            const attempt = (name, act) => { try { act(); console.log(name, 'done'); } catch (e) { console.log(name, e.name); } };
            attempt('document', () => a.appendChild(document));
            attempt('append', () => a.append('t', document));
            attempt('before', () => a.insertBefore(document, null));
            attempt('replace', () => p.replaceChild(p, b));
            attempt('siblings', () => b.after(p));
            attempt('prepend', () => b.prepend(p));
            attempt('children', () => b.replaceChildren(p));
            attempt('self', () => b.appendChild(b));
            attempt('new', () => s.appendChild(a));
            attempt('body', () => b.appendChild(document.body));
            attempt('null', () => b.appendChild(null));
            console.log(p.textContent, a.childNodes.length, document.parentNode, document.body.isConnected);
            attempt('move', () => { b.appendChild(a); p.insertBefore(a, b); p.append(b); b.before(a, 'z'); });
            f.append(a); attempt('fragment', () => b.appendChild(f));
            console.log(p.innerHTML);");
        for name in ["document", "append", "before", "replace", "siblings", "prepend", "children", "self", "new", "body"] {
            assert!(out.contains(&alloc::format!("{name} HierarchyRequestError")), "{name}: {out}");
        }
        assert!(out.contains("null TypeError"), "{out}");
        assert!(out.contains("xy 1 null true"), "{out}");
        assert!(out.contains("move done") && out.contains("fragment done"), "{out}");
        assert!(out.contains("xz<b id=\"b\">y<a><i></i></a></b>"), "{out}");
    }

    #[test]
    fn wrong_calls_are_reported_and_change_nothing() {
        let out = log("
            const p = document.getElementById('p'), b = document.getElementById('b'), n = document.createElement('i');
            const wrong = [
                ['NotFoundError', () => document.body.insertBefore(n, b)], ['NotFoundError', () => document.body.removeChild(b)],
                ['NotFoundError', () => b.replaceChild(n, p)], ['NotFoundError', () => p.removeChild(n)],
                ['NotFoundError', () => document.createDocumentFragment().removeChild(b)],
                ['NotFoundError', () => document.createDocumentFragment().insertBefore(n, b)],
                ['TypeError', () => p.insertBefore(n)], ['TypeError', () => p.removeChild(null)],
                ['HierarchyRequestError', () => p.firstChild.appendChild(n)],
                ['InvalidCharacterError', () => document.createElement('<b>')], ['InvalidCharacterError', () => p.setAttribute('', 1)],
                ['SyntaxError', () => p.insertAdjacentHTML('middle', 'x')], ['TypeError', () => p.dispatchEvent({})],
                ['TypeError', () => new HTMLElement()], ['SyntaxError', () => customElements.define('abc', class extends HTMLElement {})],
                ['NotSupportedError', () => p.appendChild(document.createElement('img')).attachShadow({mode: 'open'})],
                ['DataCloneError', () => structuredClone(() => 1)], ['AbortError', () => AbortSignal.abort().throwIfAborted()],
            ];
            const bad = [];
            wrong.forEach(([name, act], at) => { try { act(); bad.push(at + ' silent'); } catch (e) {
                if (e.name !== name || (name !== 'TypeError' && !(e instanceof DOMException))) bad.push(at + ' ' + e.name); } });
            p.lastChild.remove();
            console.log('bad:' + bad.join(), p.innerHTML, b.parentNode === p, n.parentNode);
            const s = document.createElement('div').attachShadow({mode: 'open'}); s.innerHTML = '<u></u><s></s>';
            s.insertBefore(n, s.lastChild); s.removeChild(s.firstChild); s.replaceChild(p, n);
            const t = document.createElement('template'); t.innerHTML = '<a></a><b></b>';
            t.content.insertBefore(document.createElement('q'), t.content.lastChild); t.content.removeChild(t.content.firstChild);
            document.removeChild(document.documentElement);
            console.log(s.innerHTML, t.innerHTML);");
        assert!(out.contains("bad: x<b id=\"b\">y</b> true null"), "{out}");
        assert!(out.contains("<p id=\"p\">x<b id=\"b\">y</b></p><s></s> <q></q><b></b>"), "{out}");
    }

    /// jQuery takes the content of a node with such a document for its own.
    #[test]
    fn only_frames_have_a_document_of_their_own() {
        let out = log("
            const p = document.getElementById('p'), i = document.getElementById('i');
            console.log(p.contentDocument, 'contentDocument' in p, p.contentWindow, p.firstChild.contentDocument,
                document.createElement('span').contentWindow, i.contentDocument.nodeType, typeof i.contentWindow);");
        assert!(out.contains("undefined false undefined undefined undefined 9 object"), "{out}");
    }
}
