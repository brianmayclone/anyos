//! What a script reads back within the same turn as its own changes, before
//! they reach the layout document. Expected values were read in Chrome.
use alloc::string::String;

fn run(body: &str, script: &str) -> String {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_dom_only(body);
    page.execute_js(&[alloc::format!(
        "const at=id=>document.getElementById(id);{script}"
    )]);
    page.js_console().join("\n")
}

#[test]
fn svg_markup_becomes_elements_with_their_xml_names() {
    assert_eq!(
        run(
            "<body><div id=a></div><svg id=s viewBox='0 0 9 9'><title>tip</title><defs><linearGradient id=g /></defs>\
             <g><path d='M0 0'/><rect width=3 /></g><foreignObject><div>html</div></foreignObject></svg><p id=after>x</p></body>",
            r#"const s=at('s');
            console.log([...s.querySelectorAll('g,path,rect,linearGradient')].map(n=>n.localName).join());
            console.log(s.outerHTML);
            console.log(s.querySelector('path') instanceof SVGPathElement, s.querySelector('g') instanceof HTMLElement,
                Object.prototype.toString.call(s), at('after').parentNode===document.body);
            at('a').innerHTML='<svg viewBox="0 0 1 1"><circle r="1"/><circle r="2"/></svg><p>z</p>';
            console.log(at('a').childNodes.length, at('a').firstChild.childNodes.length);"#
        ),
        "linearGradient,g,path,rect\n\
         <svg id=\"s\" viewBox=\"0 0 9 9\"><title>tip</title><defs><linearGradient id=\"g\"></linearGradient></defs>\
         <g><path d=\"M0 0\"></path><rect width=\"3\"></rect></g><foreignObject><div>html</div></foreignObject></svg>\n\
         true false [object SVGSVGElement] true\n2 2"
    );
}

#[test]
fn html_that_follows_an_unclosed_svg_leaves_it() {
    let dom = crate::html::parse("<body><svg><path d='M0 0'><p id=p>x</p>");
    let p = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some("p")).unwrap();
    assert!(dom.tag(dom.get(p).parent.unwrap()) == Some(crate::dom::Tag::Body));
}

#[test]
fn markup_reads_include_changes_of_the_same_turn() {
    assert_eq!(
        run(
            "<body><ul id=u></ul><script id=end>1</script></body>",
            r#"const u=at('u');
            u.innerHTML='<li a="&lt;&quot;">1<br></li>';
            u.insertAdjacentHTML('beforeend','<li>3</li>');
            u.insertAdjacentHTML('afterbegin','<li>0</li>');
            u.insertAdjacentHTML('afterend','<p>&amp;</p>');
            console.log(u.outerHTML, u.children.length, u.nextSibling.outerHTML);
            const b=document.createElement('b');
            u.after(b);
            console.log(u.nextSibling===b, b.nextSibling.localName);
            u.nextSibling.replaceWith(document.createElement('i'));
            console.log(u.nextSibling.localName, b.isConnected, u.isConnected);"#
        ),
        "<ul id=\"u\"><li>0</li><li a=\"&lt;&quot;\">1<br></li><li>3</li></ul> 3 <p>&amp;</p>\n\
         true p\ni false true"
    );
}

#[test]
fn assigned_markup_does_not_outlive_later_changes() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<body><div id=a></div></body>");
    page.execute_js(&["const a=document.getElementById('a');a.innerHTML='<b>1</b>';".into()]);
    page.execute_js(&["a.append('2')".into()]);
    page.execute_js(&["console.log(a.innerHTML)".into()]);
    assert_eq!(page.js_console().join(""), "<b>1</b>2");
}

#[test]
fn scripts_in_templates_stay_inert() {
    let dom = crate::html::parse(
        "<body><template><script src=a.js></script><div><script>1</script></div></template><script>2</script></body>",
    );
    assert_eq!(crate::js::JsRuntime::collect_script_entries(&dom).len(), 1);
}

#[test]
fn scripts_inside_shadow_trees_run() {
    assert_eq!(
        run(
            "<body><x-a></x-a><div id=d></div></body>",
            r#"const add=(to,text)=>{const s=document.createElement('script');s.textContent=text;to.appendChild(s)};
            customElements.define('x-a',class extends HTMLElement{
                constructor(){super();this.attachShadow({mode:'open'})}
                connectedCallback(){add(this.shadowRoot,"console.log('a',document.currentScript)")}
            });
            const host=document.createElement('div');
            add(host.attachShadow({mode:'closed'}),"console.log('b')");
            console.log('later');
            at('d').append(host);
            const box=document.createElement('p');
            at('d').attachShadow({mode:'open'}).append(box);
            add(box,"console.log('c')");
            add(document.body,"console.log(document.currentScript.localName)");"#
        ),
        "a null\nlater\nb\nc\nscript"
    );
}

#[test]
fn parsed_elements_answer_like_page_elements_and_survive_adoption() {
    assert_eq!(
        run(
            "<body></body>",
            r#"const doc=new DOMParser().parseFromString(
                '<p class="k" id="z" style="font-weight:bold">x<b>y</b></p><hr>','text/html');
            const p=doc.body.firstChild;
            console.log(p.localName, p.matches('p.k'), p.nextSibling.localName, p.style.fontWeight,
                p.classList.contains('k'), doc.body.contains(p), p.isConnected,
                p.lastChild.closest('body')===doc.body, p instanceof HTMLElement, p.outerHTML);
            document.body.appendChild(p);
            p.className='neu';
            console.log(p.id, p.className, p.isConnected, at('z')===p, p.lastChild.localName, p.outerHTML);"#
        ),
        "p true hr bold true true true true true <p class=\"k\" id=\"z\" style=\"font-weight:bold\">x<b>y</b></p>\n\
         z neu true true b <p class=\"neu\" id=\"z\" style=\"font-weight:bold\">x<b>y</b></p>"
    );
}

#[test]
fn ranges_stringify_the_text_between_their_boundaries() {
    assert_eq!(
        run(
            "<body><p id=a>eins<b>zwei</b></p><p id=b>drei</p></body>",
            r#"const r=document.createRange();
            r.selectNodeContents(at('a')); console.log(String(r));
            r.setStart(at('a').firstChild,2); r.setEnd(at('b').firstChild,3); console.log(String(r));
            r.setEnd(at('a').firstChild,3); console.log(String(r));"#
        ),
        "einszwei\nnszweidre\nn"
    );
}

#[test]
fn the_root_element_measures_the_viewport_and_the_whole_page() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<!DOCTYPE html><body style='margin:0'><div style='height:900px'></div></body>");
    page.relayout();
    page.execute_js(&["const e=document.scrollingElement;\
        console.log(e===document.documentElement,e.clientHeight,e.scrollHeight,e.offsetHeight)".into()]);
    assert_eq!(page.js_console().join(""), "true 300 900 900");
}

#[test]
fn tables_get_the_parts_their_markup_leaves_out() {
    assert_eq!(
        run(
            "<body><table id=a><tr><td>1<td>2<tr><th>3</table><table id=b><thead><tr><th>1<tbody><tr><td>2</table></body>",
            r#"console.log(at('a').innerHTML);
            console.log(at('b').innerHTML);
            const make=(name,html)=>{const e=document.createElement(name);e.innerHTML=html;console.log(e.innerHTML)};
            make('table','<tr><td>1<td>2'); make('tr','<td>1</td><td>2'); make('tbody','<tr><td>1<tr><td>2');"#
        ),
        "<tbody><tr><td>1</td><td>2</td></tr><tr><th>3</th></tr></tbody>\n\
         <thead><tr><th>1</th></tr></thead><tbody><tr><td>2</td></tr></tbody>\n\
         <tbody><tr><td>1</td><td>2</td></tr></tbody>\n<td>1</td><td>2</td>\n<tr><td>1</td></tr><tr><td>2</td></tr>"
    );
}

#[test]
fn relative_lengths_use_the_final_font_size_of_the_element() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js(
        "<!DOCTYPE html><style>.a{margin-left:1em}.a{font-size:2em}.b{padding-left:2em}\
         .c{width:50px !important}.d{width:var(--w)}</style><body style='margin:0;font-size:16px'>\
         <p class=a>x</p><p class=b style='font-size:10px'>x</p><p class=c style='width:9px'>x</p>\
         <p class=d style='--w:70px'>x</p></body>",
    );
    page.relayout();
    let dom = page.dom().unwrap();
    let style = |class: &str| {
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "class") == Some(class)).unwrap();
        page.resolved_style_ref(id).unwrap()
    };
    assert_eq!(style("a").margin_left, 32);
    assert_eq!(style("b").padding_left, 20);
    assert_eq!(style("c").width, Some(50));
    assert_eq!(style("d").width, Some(70));
}

#[test]
fn custom_elements_learn_about_every_connection_change() {
    assert_eq!(
        run(
            "<body><main id=m></main></body>",
            r#"let log=[];
            class Item extends HTMLElement {
                constructor(){super();this.attachShadow({mode:'open'}).innerHTML='<button>x</button>';}
                connectedCallback(){log.push('+'+this.isConnected)}
                disconnectedCallback(){log.push('-'+this.isConnected)}
            }
            customElements.define('x-item',Item);
            const step=run=>{log=[];run();console.log(log.join())};
            const main=at('m'),box=document.createElement('div');let item=new Item();
            step(()=>main.append(item)); step(()=>main.append(item)); step(()=>box.append(item));
            step(()=>main.append(box)); step(()=>main.removeChild(box)); step(()=>main.replaceChildren(box));
            step(()=>{main.innerHTML=''}); step(()=>{item=new Item();main.append(item);item.remove()});
            step(()=>{main.append(item);item.replaceWith('text')});"#
        ),
        "+true\n-true,+true\n-false\n+true\n-false\n+true\n-false\n+true,-false\n+true,-false"
    );
}

#[test]
fn shadow_trees_stay_out_of_markup_and_text() {
    assert_eq!(
        run(
            "<body><p id=h>light</p></body>",
            r#"const h=at('h');h.attachShadow({mode:'open'}).innerHTML='<b>dark</b>';
            console.log(h.outerHTML,h.textContent,h.shadowRoot.innerHTML);"#
        ),
        "<p id=\"h\">light</p> light <b>dark</b>"
    );
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<body><p id=h>light</p></body>");
    page.execute_js(&["h=document.getElementById('h');h.attachShadow({mode:'open'}).innerHTML='<b>dark</b>'".into()]);
    page.execute_js(&["console.log(h.outerHTML,h.textContent,h.shadowRoot.innerHTML)".into()]);
    assert_eq!(page.js_console().join(""), "<p id=\"h\">light</p> light <b>dark</b>");
}

#[test]
fn frame_scripts_read_geometry_of_their_latest_changes() {
    let url = "https://frame.example/";
    let mut child = crate::WebView::new_headless(300, 200);
    child.set_url(url);
    child.set_html_no_js("<body style='margin:0'><main></main></body>");
    child.execute_js(&["0".into()]);
    child.relayout();
    let mut page = crate::WebView::new_headless(500, 400);
    page.set_url(url);
    page.set_html_no_js("<body></body>");
    page.relayout();
    page.execute_js(&["f=document.createElement('iframe');document.body.append(f);f.src='in.html'".into()]);
    let id = (0..page.dom().unwrap().nodes.len())
        .find(|&id| page.dom().unwrap().tag(id) == Some(crate::dom::Tag::Iframe))
        .unwrap();
    assert!(page.attach_child_frame(id, "in.html", url, alloc::boxed::Box::new(child)));
    page.execute_js(&[r#"console.log(f.contentWindow.eval(`(function(){
        const m=document.querySelector('main'),out=[];
        const box=document.createElement('div');box.style.height='30px';m.append(box);
        out.push(box.offsetWidth,box.offsetHeight,document.body.offsetHeight);
        box.style.cssText='height:50px;width:40px';const two=box.cloneNode();m.append(two);
        out.push(two.getBoundingClientRect().top,two.offsetWidth);
        box.remove();out.push(two.getBoundingClientRect().top);
        window.later=5;return out.join()})()`),f.contentWindow.later)"#.into()]);
    assert_eq!(page.js_console().join(""), "300,30,30,50,40,0 5");
}

#[test]
fn moves_among_text_and_elements_keep_both_child_lists() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main>a<b id=b class=x>1</b>c<i id=i>2</i>d</main>");
    page.execute_js(&[String::from(r#"
        const m = document.querySelector('main'), b = m.children[0], i = m.children[1];
        const show = () => console.log([...m.childNodes].map(n => n.id || n.data).join(''), [...m.children].map(n => n.id).join(''));
        const n = document.createElement('u'); n.id = 'u';
        m.insertBefore(n, m.childNodes[2]); show();
        m.insertBefore(n, m.lastChild); show();
        m.insertBefore(i, b); show();
        m.insertBefore(document.createTextNode('e'), i); show();
        m.replaceChild(n, b); show();
        m.removeChild(m.firstChild); i.remove(); m.append(b); show();
        b.setAttribute('title', 't'); b.className = 'y'; b.removeAttribute('id'); b.id = 'z';
        const c = b.cloneNode(true);
        console.log([...c.attributes].map(a => a.name + a.value).join(), c.textContent);
    "#)]);
    assert_eq!(page.js_console().join("|"),
        "abucid bui|abciud biu|aibcud ibu|aeibcud ibu|aeiucd iu|eucdb ub|classy,titlet,idz 1");
}

/// https://html.spec.whatwg.org/multipage/iframe-embed-object.html#process-the-iframe-attributes
#[test]
fn an_empty_frame_has_a_complete_document_at_once() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<p></p>");
    page.execute_js(&[String::from(r#"
        const log = [], frame = document.createElement("iframe");
        frame.onload = () => log.push("load");
        document.body.append(frame);
        const inner = frame.contentDocument;
        log.push(inner.readyState, inner.head === inner.getElementsByTagName("head")[0], inner.querySelectorAll("body").length);
        inner.head.appendChild(inner.createElement("style"));
        log.push(inner.querySelectorAll("head > style").length);
        const written = document.createElement("iframe");
        written.srcdoc = "<title>x</title><p>y</p>";
        document.body.append(written);
        log.push(written.contentDocument.querySelectorAll("head > title").length + written.contentDocument.querySelectorAll("body > p").length);
        const apart = document.createElement("iframe");
        apart.onload = () => log.push("apart");
        document.createElement("div").append(apart);
        setTimeout(() => console.log(log.join("|")), 20);
    "#)]);
    page.run_timers_with_budget(16, 8);
    page.run_timers_with_budget(16, 8);
    assert_eq!(page.js_console().join(" "), "load|complete|true|1|1|2");
}

/// Consent dialogs prepare their markup this way before they show it.
#[test]
fn nodes_leave_detached_trees_at_any_depth() {
    let result = run("", r#"
        const at2 = [0, 1, 2, 6].map(depth => {
            const root = document.createElement("div");
            root.innerHTML = "<div>".repeat(depth) + "<p class=x></p><i></i>" + "</div>".repeat(depth);
            root.querySelector(".x").remove();
            const moved = document.createElement("div");
            moved.append(root.querySelector("i"));
            return root.innerHTML.length / 11 + "" + root.querySelectorAll("p, i").length + moved.childNodes.length;
        });
        console.log(at2.join());"#);
    assert_eq!(result, "001,101,201,601");
}
