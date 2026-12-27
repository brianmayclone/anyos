use alloc::string::{String, ToString};

fn run(script: &str) -> String {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/dir/page.html");
    page.set_html_no_js("<body><p id=p>text</p></body>");
    page.execute_js(&[script.to_string()]);
    page.js_console().join("\n")
}

#[test]
fn modules_load_on_first_use_and_page_versions_win() {
    let out = run(r#"
        console.log('A', 'DOMRect' in window, typeof FileReader, new DOMRect(1, 2, 3, 4).right);
        window.DOMMatrix = function Own() {};
        DOMPoint = 'mine';
        console.log('B', DOMMatrix.name, DOMPoint, new DOMQuad().p1.w);
        const event = new ProgressEvent('x', { loaded: 3 });
        console.log('C', event.loaded, event.total, event instanceof Event, event.type);
    "#);
    assert!(out.contains("A true function 4"), "{out}");
    assert!(out.contains("B Own mine 1"), "{out}");
    assert!(out.contains("C 3 0 true x"), "{out}");
}

#[test]
fn deleted_globals_are_gone_and_declared_ones_stay() {
    let out = run(r#"
        var declared = 1; made = 2; window.put = 3; free = 4;
        console.log([delete window.declared, declared, delete window.made, typeof made, 'made' in window,
            Reflect.deleteProperty(window, 'put'), typeof put, delete free, typeof free, window.free].join());
        made = 5; declared = 6;
        console.log([made, window.made, window.declared, typeof document].join());
    "#);
    assert_eq!(out.trim(), "false,1,true,undefined,false,true,undefined,true,undefined,\n5,5,6,object");
}

/// Machine code remembers where the window has a variable.
#[test]
fn global_variables_stay_current() {
    let out = run(r#"
        var count = 0, early = 1; function next() { return ++count; }
        function read() { return typeof late === "undefined" ? early : late + early; }
        function call() { return next() + (typeof gone === "undefined" ? 0 : gone); }
        gone = 100;
        var out = [];
        for (var i = 0; i < 600; i++) {
            if (i == 300) late = 10;
            if (i == 350) delete window.gone;
            if (i == 400) Object.defineProperty(window, "late", { get() { return 1000; }, configurable: true });
            if (i == 500) next = function () { return 7; };
            var r = read(), c = call();
            if (i % 100 == 99) out.push(r, c);
        }
        try { (function () { return missing; })(); } catch (e) { out.push(e.name); }
        console.log(out.join());
    "#);
    assert_eq!(out.trim(), "1,200,1,300,1,400,11,400,1001,500,1001,7,ReferenceError");
}

#[test]
fn reflected_attributes_and_form_controls_follow_the_document() {
    let out = run(r#"
        const form = document.createElement('form');
        form.innerHTML = '<input name=a required><select><option value=x>1<option value=y>2</select>';
        document.body.append(form);
        const [input, select] = form.elements;
        console.log('A', form.elements.a === input, input.validity.valueMissing, form.checkValidity());
        input.value = 'z'; select.selectedIndex = 1;
        console.log('B', form.checkValidity(), select.value, select.options[1].selected);
        input.maxLength = 4; input.autofocus = true;
        console.log('C', input.getAttribute('maxlength'), input.hasAttribute('autofocus'));
    "#);
    assert!(out.contains("A true true false"), "{out}");
    assert!(out.contains("B true y true"), "{out}");
    assert!(out.contains("C 4 true"), "{out}");
}

#[test]
fn documents_and_windows_know_named_elements() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<form name=order id=o1></form><img name=logo id=bild><p id=note>x</p><form name=twice></form><form name=twice></form>");
    page.execute_js(&[r#"
        const forms = document.forms;
        console.log('A', document.order === forms[0], forms.order === forms[0], forms['o1'] === forms[0], window.order === forms[0], order === forms[0]);
        console.log('B', document.logo === document.bild, document.note, window.note.tagName, document.twice.length, String(document.twice));
        console.log('C', 'order' in document, 'order' in window, document.missing, window.missing, forms.missing, forms.length);
        const extra = document.createElement('form'); extra.name = 'late'; console.log('D', document.late, window.late);
        document.body.append(extra); console.log('E', document.late === extra, window.late === extra, document.forms.late === extra);
        extra.remove(); console.log('F', document.late, window.late);
        document.order = 1; console.log('G', document.order, window.order === forms[0], typeof document.createElement, document.title);
    "#.into()]);
    assert_eq!(page.js_console(), [
        "A true true true true true", "B true undefined P 2 [object HTMLCollection]", "C true true undefined undefined undefined 3",
        "D undefined undefined", "E true true true", "F undefined undefined", "G 1 true function ",
    ]);
}

#[test]
fn a_form_knows_its_fields_by_name() {
    let out = run(r#"
        const div = document.createElement('div');
        div.innerHTML = '<form id=f><input name=user value=anna><input type=radio name=r value=one><input type=radio name=r value=two checked><img name=logo><input type=checkbox id=ok></form><input form=f name=late>';
        document.body.append(div);
        const f = document.forms[document.forms.length - 1], q = (o, k) => o[k];
        console.log('A', f.user.value, f['ok'] === document.getElementById('ok'), f[0] === f.user, f.logo.localName, f.late.name, typeof f.missing);
        console.log('B', f.r.value, f.elements.r.value, f.elements.namedItem('r').length, String(f.r), f.r instanceof NodeList, f.r instanceof RadioNodeList);
        f.r.value = 'one';
        console.log('C', f.r.value, f.r[0].checked, f.r[1].checked);
        let seen = ''; for (let i = 0; i < 400; i++) seen = q(f, 'user').name + f.user.type + typeof f.nothing;
        console.log('D', seen, 'user' in f, 'nothing' in f, typeof f.submit, f.length);
        f.user = 5; f.own = 1; f.querySelector('input').name = 'other';
        console.log('E', f.user, f.own, f.other.value, Object.getPrototypeOf(f) === HTMLFormElement.prototype, String(f), String(HTMLFormElement.prototype));
        const form = document.createElement('form'); form.innerHTML = '<input name=x value=1>';
        const kinds = document.createElement('p'); kinds.innerHTML = '<input><input type=EMAIL><input type=odd><select></select><select multiple></select><textarea></textarea><input type=radio name=q checked><input type=radio name=q><input type=radio name=z checked>';
        kinds.children[7].checked = true;
        console.log('G', [].map.call(kinds.children, n => n.type).join(), kinds.children[6].checked, kinds.children[7].checked, kinds.children[8].checked);
        console.log('F', form.x.value, document.getElementById('f').x === undefined);
    "#);
    for line in ["A anna true true img late undefined", "B two two 2 [object RadioNodeList] true true", "C one true false",
        "D usertextundefined true false function 5", "E 5 1 anna true [object HTMLFormElement] [object HTMLFormElement]", "F 1 true",
        "G text,email,text,select-one,select-multiple,textarea,radio,radio,radio false true true"] {
        assert!(out.contains(line), "{line}: {out}");
    }
}

#[test]
fn dataset_and_attributes_change_together() {
    let out = run(r#"
        const p = document.getElementById('p'), data = p.dataset;
        data.fooBar = '1';
        console.log('A', p.getAttribute('data-foo-bar'));
        p.setAttribute('data-foo-bar', '2'); p.setAttribute('data-next', '3');
        console.log('B', data.fooBar, data.next);
        p.removeAttribute('data-next');
        console.log('C', 'next' in data);
    "#);
    assert!(out.contains("A 1") && out.contains("B 2 3") && out.contains("C false"), "{out}");
}

#[test]
fn images_report_their_state() {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html_no_js("<body><img src=a.png><img src=b.png><img></body>");
    page.execute_js(&["window.show = () => console.log([...document.images].map(i => [i.complete, i.naturalWidth, i.naturalHeight]).join('|'));show()".to_string()]);
    page.add_image("a.png", alloc::vec![0xff00_0000; 6], 3, 2);
    page.image_finished("a.png");
    page.image_finished("b.png");
    page.execute_js(&["show()".to_string()]);
    let out = page.js_console().join("\n");
    assert!(out.contains("false,0,0|false,0,0|true,0,0"), "{out}");
    assert!(out.contains("true,3,2|true,0,0|true,0,0"), "{out}");
}

#[test]
fn addresses_turn_into_strings() {
    let out = run(r#"
        const a = document.createElement('a'); a.href = 'https://site.test/x?y=1';
        console.log('A', new URL(window.location).origin, String(location) === location.href, Object.keys(location).includes('toString'));
        console.log('B', new URL(a).search, '' + a, String(document.getElementById('p')));
        a.setAttribute('href', '../z#k'); const empty = document.createElement('a');
        console.log('C', a.href, a.getAttribute('href'), a.pathname, '[' + empty.href + ']');
        a.href = new URL('/obj', location); a.rel = 'x'; a.removeAttribute('rel');
        console.log('D', a.getAttribute('href'), '[' + a.rel + ']');
    "#);
    assert!(out.contains("C https://site.test/z#k ../z#k /z []"), "{out}");
    assert!(out.contains("D https://site.test/obj []"), "{out}");
    assert!(out.contains("A https://site.test true false"), "{out}");
    assert!(out.contains("B ?y=1 https://site.test/x?y=1 [object HTML"), "{out}");
}

#[test]
fn attribute_maps_are_live_and_storage_has_an_interface() {
    let out = run(r#"
        const p = document.getElementById('p'); p.className = 'a'; p.title = 't';
        const map = p.attributes, first = map[0]; let rounds = 0;
        console.log('A', map === p.attributes, first === p.getAttributeNode('id'), map.length);
        while (map.length && rounds++ < 9) p.removeAttributeNode(map[0]);
        console.log('B', rounds, map.length, first.ownerElement, p.outerHTML);
        const set = Storage.prototype.setItem;
        Storage.prototype.setItem = function (k, v) { return set.call(this, k, v + '!') };
        sessionStorage.setItem('k', 'v');
        console.log('C', sessionStorage.getItem('k'), sessionStorage instanceof Storage, Object.keys(sessionStorage).join(), sessionStorage.length);
    "#);
    assert!(out.contains("A true true 3") && out.contains("B 3 0 null <p>text</p>"), "{out}");
    assert!(out.contains("C v! true k 1"), "{out}");
}

#[test]
fn interface_members_live_on_prototypes() {
    let out = run(r#"
        const on = (type, names) => names.split(' ').filter(name => !(name in type.prototype)).join();
        console.log('A[' + [on(Document, 'adoptedStyleSheets styleSheets cookie hidden body title fonts activeElement'),
            on(ShadowRoot, 'adoptedStyleSheets host mode'), on(CSSStyleSheet, 'replace replaceSync cssRules'), on(Event, 'composedPath')] + ']');
        const cookie = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie');
        cookie.set.call(document, 'a=1');
        Object.defineProperty(document, 'cookie', { configurable: true, get() { return 'own'; } });
        console.log('B', typeof cookie.get.call(document), document.cookie, document instanceof Document, document.body.id === '');
    "#);
    assert!(out.contains("A[,,,]"), "{out}");
    assert!(out.contains("B string own true true") || out.contains("B undefined own true true"), "{out}");
}

#[test]
fn events_styles_and_forms_answer_through_their_interfaces() {
    let out = run(r#"
        document.body.innerHTML = '<form id="f" action="x/y" method="POST"><button id="k" formmethod="dialog"></button></form><form id="g"></form><p id="p"><b id="b"></b></p>';
        const get = (type, name) => Object.getOwnPropertyDescriptor(type.prototype, name);
        let seen = 0, patched = 0;
        p.addEventListener('go', () => seen++);
        b.addEventListener('go', e => e.stopPropagation());
        const old = document.createEvent('Event'); old.initEvent('go', true, true); b.dispatchEvent(old);
        const stop = Event.prototype.stopPropagation;
        Event.prototype.stopPropagation = function () { patched++; return stop.call(this); };
        b.dispatchEvent(new Event('go', { bubbles: true }));
        console.log('A', seen, patched, Event.AT_TARGET, get(MessageEvent, 'data').get.call(new MessageEvent('m', { data: 5 })));
        get(CSSStyleDeclaration, 'cssText').set.call(p.style, 'width: 5px');
        console.log('B', p.style.cssText, '[' + getComputedStyle(p).cssText + ']', typeof DOMParser.prototype.parseFromString, new DOMParser() instanceof DOMParser);
        console.log('C', f.action.endsWith('/x/y'), g.action === document.URL, f.method, g.method, g.enctype, k.formMethod, k.formEnctype === '', k.formAction === document.URL);
    "#);
    assert!(out.contains("A 0 1 2 5"), "{out}");
    assert!(out.contains("B width: 5px; [] function true"), "{out}");
    assert!(out.contains("C true true post get application/x-www-form-urlencoded dialog true true"), "{out}");
}

#[test]
fn slots_report_changed_assignments_once_per_turn() {
    let out = run(r#"
        const host = document.createElement('div'), item = document.createElement('i');
        host.append(item, 'text');
        document.body.append(host);
        const log = [], root = host.attachShadow({mode: 'closed'});
        root.innerHTML = '<p><slot name=x></slot><slot></slot></p>';
        const named = root.querySelector('slot');
        root.addEventListener('slotchange', e => log.push((e.target.name || '-') + e.target.assignedNodes().length + e.bubbles));
        const steps = [() => item.slot = 'x', () => host.append(document.createElement('b'), document.createElement('b')),
            () => item.remove(), () => named.name = 'y', () => host.title = 'same', () => console.log('A', log.join(' '))];
        (function next() { const step = steps.shift(); if (step) { step(); log.push('|'); Promise.resolve().then(() => 0).then(() => 0).then(next); } })();
    "#);
    assert!(out.contains("A | x1true -1true | -3true | x0true | |"), "{out}");
}

#[test]
fn token_lists_slots_and_blank_frames() {
    let out = run(r#"
        const n = f => { try { return String(f()) } catch (e) { return e.name } };
        const frame = document.createElement('iframe'), p = document.getElementById('p');
        frame.sandbox.add('allow-forms', 'allow-forms'); frame.sandbox = 'x y'; frame.sandbox.remove('x');
        console.log('A', frame.getAttribute('sandbox'), frame.sandbox instanceof DOMTokenList);
        p.className = 'a b a';
        console.log('B', p.classList.replace('a', 'z'), p.className, [...p.classList.entries()].join('/'),
            n(() => p.classList.add('')), n(() => p.classList.add('a b')), n(() => p.classList.supports('a')));
        const host = document.createElement('div'); document.body.append(host);
        host.innerHTML = '<b slot=x>1</b>text<i>2</i>';
        const root = host.attachShadow({ mode: 'open' });
        root.innerHTML = '<slot name=x></slot><slot></slot><slot name=y><u>f</u></slot>';
        const [x, rest, y] = root.querySelectorAll('slot');
        console.log('C', x.assignedNodes()[0] === host.firstChild, rest.assignedNodes().length, rest.assignedElements().length,
            y.assignedNodes().length, y.assignedNodes({ flatten: true })[0].localName, host.firstChild.assignedSlot === x);
        document.body.append(frame);
        const w = frame.contentWindow; w.Option = 5;
        console.log('D', w.Array.from('ab').length, typeof w.CSSStyleDeclaration.prototype.getPropertyValue, w.Option, typeof Option);
    "#);
    assert!(out.contains("A y true"), "{out}");
    assert!(out.contains("B true z b 0,z/1,b SyntaxError InvalidCharacterError TypeError"), "{out}");
    assert!(out.contains("C true 2 1 0 u true"), "{out}");
    assert!(out.contains("D 2 function 5 function"), "{out}");
}

#[test]
fn svg_links_are_animated_strings() {
    let out = run(r##"
        const p = document.getElementById('p');
        p.innerHTML = '<svg><use xlink:href="#a"></use></svg>';
        const use = p.querySelector('use');
        console.log('A', use.href instanceof SVGAnimatedString, use.href === use.href, use.href.baseVal, use.href.animVal);
        use.href.baseVal = '#b';
        console.log('B', use.getAttribute('xlink:href'), use.getAttribute('href'));
        console.log('C', document.createElement('a').href instanceof SVGAnimatedString);
    "##);
    assert!(out.contains("A true true #a #a") && out.contains("B #b null") && out.contains("C false"), "{out}");
}

#[test]
fn the_class_of_svg_elements_is_an_animated_string() {
    let out = run(r##"
        const p = document.getElementById('p'), at = (e) => e.className.baseVal;
        p.innerHTML = '<svg class="a b"><path class=q></path></svg>';
        const s = p.querySelector('svg');
        s.className = 'ignored';
        const before = [at(s), s.className === s.className, at(p.querySelector('path'))].join();
        s.className.baseVal = 'x y';
        s.classList.add('z');
        const made = document.createElementNS('http://www.w3.org/2000/svg', 'g');
        made.setAttribute('class', 'k');
        console.log('A', before, s.getAttribute('class'), at(s), p.querySelector('.z') === s, at(made.cloneNode()), made.matches('.k'));
        p.className = 'html';
        console.log('B', p.className, document.createElement('b').className === '');
    "##);
    assert!(out.contains("A a b,true,q x y z x y z true k true") && out.contains("B html true"), "{out}");
}

#[test]
fn svg_elements_know_their_geometry() {
    let out = run(r##"
        const p = document.getElementById('p');
        p.innerHTML = '<svg id=s width=300 height=200 viewBox="0 0 600 400"><g id=g transform="translate(10,20) scale(2)">'
            + '<rect id=r x=10 y=20 width=80 height=30 /><circle cx=5 cy=60 r=5 /><defs><rect width=999 height=999 /></defs></g>'
            + '<path id=c d="M10 10 C 20 -30 40 -30 50 10 S 80 50 90 10 a 25 25 0 0 1 50 0 z"/><path id=l d="M0 0h30v40"/>'
            + '<text id=t x=20 y=80 font-size=20>Wort</text></svg>';
        const $ = id => document.getElementById(id), n = v => Math.round(v * 10) / 10;
        const box = e => { const b = e.getBBox(); return [b.x, b.y, b.width, b.height].map(n).join(); };
        console.log('A', box($('r')), box($('g')), box($('c')), $('s').contains($('r').ownerSVGElement));
        const m = $('r').getCTM(), i = $('s').createSVGPoint();
        i.x = 25; i.y = 40;
        const q = i.matrixTransform(m.inverse());
        console.log('B', [m.a, m.d, m.e, m.f].join(), [q.x, q.y].join());
        const at = $('l').getPointAtLength(50);
        console.log('C', n($('l').getTotalLength()), [at.x, at.y].join(), n($('c').getTotalLength()));
        const t = $('t').getBBox();
        console.log('D', t.x === 20, t.y < 80 && t.y + t.height > 80, Math.abs(t.width - $('t').getComputedTextLength()) < 1, $('t').getNumberOfChars());
        const list = $('g').transform.baseVal;
        console.log('E', $('r').width.baseVal.value, $('s').viewBox.baseVal.width, list.numberOfItems, list.consolidate().matrix.a, $('g').getAttribute('transform'));
        console.log('F', $('c') instanceof SVGGeometryElement, $('t') instanceof SVGTextContentElement, $('g') instanceof SVGGeometryElement);
    "##);
    assert!(out.contains("A 10,20,80,30 0,20,90,45 10,-20,130,60 true"), "{out}");
    assert!(out.contains("B 1,1,5,10 20,30"), "{out}");
    assert!(out.contains("C 70 30,20 361.2"), "{out}");
    assert!(out.contains("D true true true 4"), "{out}");
    assert!(out.contains("E 80 600 2 2 matrix(2 0 0 2 10 20)"), "{out}");
    assert!(out.contains("F true true false"), "{out}");
}

#[test]
fn written_markup_lands_behind_its_script_and_scripts_wait() {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html(r#"<body><p id=a>a</p><script>
        document.write('<div id=w>'); document.write('one</div>');
        console.log('A', document.getElementById('w').textContent, document.getElementById('w').previousElementSibling.tagName);
        document.write('<script>window.late = 5; document.write("<b id=in>x</b>")<\/script><i id=after>y</i>');
        console.log('B', typeof late, document.getElementById('after'));
    </script><p id=z>z</p><script>console.log('C', late, [...document.body.children].map(e => e.id || e.tagName).join());</script>"#);
    let out = page.js_console().join("\n");
    assert!(out.contains("A one SCRIPT"), "{out}");
    assert!(out.contains("B undefined null"), "{out}");
    assert!(out.contains("C 5 a,SCRIPT,w,SCRIPT,in,after,z,SCRIPT"), "{out}");
}

#[test]
fn text_nodes_split_and_ranges_move_content() {
    let out = run(r#"
        const p = document.getElementById('p'), rest = p.firstChild.splitText(2);
        console.log('A', p.childNodes.length, rest.data, rest.wholeText); p.normalize();
        console.log('B', p.childNodes.length, p.firstChild.substringData(1, 2));
        p.innerHTML = 'one <b>two</b> three';
        const range = document.createRange();
        range.setStart(p.querySelector('b').firstChild, 1); range.setEnd(p.lastChild, 3);
        const box = document.createElement('div'); box.append(range.extractContents());
        console.log('C', box.innerHTML + '|' + p.innerHTML, range.collapsed);
        let order = ''; new Uint8Array([1, 2, 3]).forEach(x => { order += x; }); console.log('D', order);
        console.log('E', JSON.stringify(Object.groupBy([1, 2, 3], x => x % 2 ? 'odd' : 'even')));
    "#);
    assert!(out.contains("A 2 xt text"), "{out}");
    assert!(out.contains("B 1 ex"), "{out}");
    assert!(out.contains("C <b>wo</b> th|one <b>t</b>ree true"), "{out}");
    assert!(out.contains("D 123"), "{out}");
    assert!(out.contains(r#"E {"odd":[1,3],"even":[2]}"#), "{out}");
}

#[test]
fn parsed_templates_keep_their_content_apart() {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html(r#"<body><template id=t>a<b class=q>b</b><template><i>n</i></template></template><script>
        const t = document.getElementById('t'), content = t.content;
        console.log('A', t.childNodes.length, content.childNodes.length, content.querySelector('.q').textContent, document.querySelectorAll('.q').length);
        console.log('B', content.querySelector('template').content.firstChild.textContent, t.innerHTML);
        document.body.append(content.cloneNode(true)); content.firstChild.remove();
        console.log('C', t.content === content, t.cloneNode(true).innerHTML, document.querySelectorAll('.q').length);
        const value = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
        const input = document.createElement('input'); value.set.call(input, 'k');
        console.log('D', input.value, value.get.call(input));
    </script>"#);
    let out = page.js_console().join("\n");
    assert!(out.contains("A 0 3 b 0"), "{out}");
    assert!(out.contains(r#"B n a<b class="q">b</b><template><i>n</i></template>"#), "{out}");
    assert!(out.contains(r#"C true <b class="q">b</b><template><i>n</i></template> 1"#), "{out}");
    assert!(out.contains("D k k"), "{out}");
}

#[test]
fn streams_pipe_transform_and_feed_responses() {
    let out = run(r#"
        const by = s => new TextEncoder().encode(s), log = (n, p) => p.then(v => console.log(n, v), e => console.log(n, e.name));
        const src = (...a) => new ReadableStream({ start(c) { a.forEach(x => c.enqueue(x)); c.close(); } });
        const all = async s => { const o = []; for await (const x of s) o.push(x); return o.join('|'); };
        const t = new TransformStream(), w = t.writable.getWriter();
        console.log('A', Object.getPrototypeOf(t.readable) === ReadableStream.prototype, t.writable instanceof WritableStream, w.desiredSize);
        const late = new Response(t.readable, { status: 202 });
        console.log('B', late.body === t.readable, late.status, late.bodyUsed);
        log('C', late.json().then(v => v.a));
        w.write(by('{"a"')); w.write(by(':5}')); w.close();
        log('D', all(src(1, 2).pipeThrough(new TransformStream({ transform(x, c) { c.enqueue(x * 2); }, flush(c) { c.enqueue('end'); } }))));
        const r = new Response(src(by('ab'), by('c'))), q = r.clone();
        log('E', Promise.all([r.text(), q.text()]).then(String));
        log('F', src(1).pipeTo(new WritableStream({ write() { throw new RangeError(); } })));
        log('G', new Response('{').json());
        log('H', new Response(src('text')).text());
        log('I', all(src(by('\u20ac').slice(0, 2), by('\u20ac').slice(2)).pipeThrough(new TextDecoderStream())));
        log('J', Response.json({ a: [1] }).text());
        const up = () => new Request('/up', { method: 'POST', body: src(by('up'), by('load')), duplex: 'half' });
        const one = up(), two = one.clone();
        log('L', Promise.all([one.text(), two.text(), new Request(up()).text()]).then(String));
        try { new Request('/up', { method: 'POST', body: src() }); } catch (e) { console.log('M', e.name, up().headers.has('content-type')); }
        let n = 0; const lazy = new ReadableStream({ pull(c) { c.enqueue(++n); } }, { highWaterMark: 2 });
        log('K', (async () => { for (let i = 0; i < 9; i++) await null; return n; })());
    "#);
    for line in ["A true true 1", "B true 202 false", "C 5", "D 2|4|end", "E abc,abc", "F RangeError", "G SyntaxError",
        "H TypeError", "I \u{20ac}", "J {\"a\":[1]}", "K 2",
        "L upload,upload,upload", "M TypeError false"] {
        assert!(out.lines().any(|l| l.ends_with(line)), "{line}: {out}");
    }
}

#[test]
fn drawings_keep_the_spelling_of_their_names() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<div id=d><svg id=s><linearGradient id=g></linearGradient></svg></div>");
    page.execute_js(&[r#"
        const name = id => document.getElementById(id).tagName + document.getElementById(id).nodeName;
        console.log(name('d'), name('s'), name('g'), document.createElementNS('http://www.w3.org/2000/svg', 'clipPath').tagName);
        console.log(document.querySelector('svg') instanceof SVGSVGElement, document.createElement('p').tagName);
    "#.into()]);
    assert_eq!(page.js_console(), ["DIVDIV svgsvg linearGradientlinearGradient clipPath", "true P"]);
}

#[test]
fn channels_of_one_name_hear_each_other_but_not_themselves() {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html_no_js("<body></body>");
    page.execute_js(&[r#"
        const [a, b, c, other] = ['x', 'x', 'x', 'y'].map(name => new BroadcastChannel(name));
        for (const [name, channel] of Object.entries({ a, b, c, other }))
            channel.onmessage = event => console.log(name, event.data.list.join(), event.origin);
        const message = { list: [1, 2] };
        a.postMessage(message);
        message.list.push(3);
        c.close();
        try { c.postMessage(1); } catch (error) { console.log(error.name, a.name, String(a)); }
    "#.to_string()]);
    for step in 1..5 {
        page.tick(step * 20);
    }
    assert_eq!(page.js_console().join("\n"),
        "InvalidStateError x [object BroadcastChannel]\nb 1,2 https://site.test");
}

#[test]
fn windows_have_their_older_names_and_documents_can_be_copied() {
    let out = run(r#"
        console.log('A', webkitURL === URL, webkitRequestAnimationFrame === requestAnimationFrame, crossOriginIsolated, typeof focus());
        const copy = document.cloneNode(true);
        copy.querySelector('#p').textContent = 'changed';
        console.log('B', copy !== document, copy.querySelector('#p').textContent, p.textContent, document.cloneNode().childNodes.length);
        p.setHTMLUnsafe('<span><template shadowrootmode=open><i>in</i></template></span>');
        console.log('C', p.firstChild.shadowRoot.innerHTML, p.querySelector('template'));
        console.log('D', Notification.permission, new Notification('x').title);
        Notification.requestPermission().then(answer => console.log('E', answer));
    "#);
    assert!(out.contains("A true true false undefined"), "{out}");
    assert!(out.contains("B true changed text 0"), "{out}");
    assert!(out.contains("C <i>in</i> null"), "{out}");
    assert!(out.contains("D denied x"), "{out}");
    assert!(out.contains("E denied"), "{out}");
}

#[test]
fn shadow_trees_inherit_from_their_host_and_slots_decide_the_box() {
    let out = run(r#"
        document.body.innerHTML = '<x-k id=k style="display:flex"><u id=u>u</u></x-k>';
        k.attachShadow({ mode: 'open' }).innerHTML =
            '<style>.b { display: var(--none, inherit) } .c { display: block }</style><div class=b><div class=c><slot></slot></div></div>';
        console.log('A', getComputedStyle(k.shadowRoot.querySelector('.b')).display, getComputedStyle(u).display);
    "#);
    assert!(out.contains("A flex inline"), "{out}");
}

#[test]
fn spaces_after_the_margin_at_the_start_of_a_line_collapse() {
    let out = run(r#"
        document.body.style.margin = 0;
        document.body.innerHTML = '<div style="display:flex"><div id=box><span style="margin-left:50px"> <b id=b style="display:inline-block;width:30px;height:30px"></b> </span></div></div>';
        console.log('A', box.getBoundingClientRect().width, b.getBoundingClientRect().left);
    "#);
    assert!(out.contains("A 80 50"), "{out}");
}

#[test]
fn padded_inline_elements_cover_their_padding_on_every_line() {
    let out = run(r#"
        document.body.innerHTML = '<style>body{margin:0;font:16px/20px serif}a{padding-left:24px}</style>'
            + '<div><a><b>ab</b></a></div><div style="width:60px"><a>abcd efgh</a></div>';
        console.log('A', [...document.querySelectorAll('a')].map(a => [a.getBoundingClientRect(), ...a.getClientRects()]
            .map(r => [r.left, r.width, r.height].join(' '))).join());
    "#);
    assert!(out.contains("A 0 40 16,0 40 16,0 56 36,0 56 16,0 32 16"), "{out}");
}

#[test]
fn every_list_can_be_walked_and_is_no_array() {
    let dom_script = r#"
        document.body.innerHTML = '<style>a{margin:0}b{color:red}</style><form id=f><input name=a><select><option>1<option>2</select></form>'
            + '<table><tr><td>1</table><datalist><option></datalist>';
        const find = tag => document.querySelector(tag), rules = document.styleSheets[0].cssRules;
        find('form').style.cssText = 'color: red; top: 1px';
        const lists = { sheets: document.styleSheets, rules, rule: rules[0].style, inline: find('form').style, elements: find('form').elements,
            form: find('form'), select: find('select'), rows: find('table').rows, options: find('datalist').options, media: document.styleSheets[0].media };
        const out = [];
        for (const name in lists) {
            let count = 0;
            for (const entry of lists[name]) count++;
            out.push(name + count + Array.isArray(lists[name]));
        }
        out.push([].concat(document.querySelectorAll('td')).length, find('form').style[1], find('form').style.item(0));
        out.push(Object.prototype.toString.call(find('form').elements), find('table').rows instanceof HTMLCollection);
        console.log(out.join());
    "#;
    assert_eq!(run(dom_script), "sheets1false,rules2false,rule1false,inline2false,elements2false,form2false,select2false,\
        rows1false,options1false,media0false,1,top,color,[object HTMLFormControlsCollection],true");
}

#[test]
fn automatic_margins_of_floats_are_zero() {
    assert_eq!(run(r#"
        document.body.innerHTML = '<div style="width:300px"><p style="float:left;width:100px;margin:0">a</p>'
            + '<p style="float:left;width:50px;margin:auto">b</p></div>';
        const [a, b] = document.querySelectorAll('p');
        console.log(b.getBoundingClientRect().left - a.getBoundingClientRect().right, b.offsetTop - a.offsetTop);
    "#), "0 0");
}

#[test]
fn abort_controllers_have_their_members_on_the_prototype() {
    assert_eq!(run("const a = new AbortController(), P = AbortController.prototype; let n = 0; a.signal.onabort = () => n++;
        const one = a.signal === a.signal; a.abort('why'); a.abort();
        let bad = ''; try { P.abort.call({}); } catch (e) { bad = e.name; }
        class Own extends AbortController {} const o = new Own(); o.abort();
        console.log('signal' in P, 'abort' in P, Object.keys(a).length, one, a.signal.aborted, a.signal.reason, n, bad, o.signal.aborted)"),
        "true true 0 true true why 1 TypeError true");
}

#[test]
fn a_shadow_tree_is_no_child_for_selectors() {
    // Enough nodes for the numbered positions, too.
    for filler in [0, 40] {
        let script = alloc::format!("for (let i = 0; i < {filler}; i++) document.body.append(document.createElement('i'));") + r##"
            const style = document.createElement('style');
            style.textContent = `x-a > :last-child { margin-right: 16px } x-a > :nth-last-child(2) { margin-left: 5px }
                x-a > b:only-child { margin-top: 3px } x-a > s:last-of-type { margin-bottom: 2px }
                x-a:empty { margin-top: 7px } x-a:has(> :only-child) { margin-top: 8px } x-a > u + s { padding-top: 4px }`;
            document.head.append(style);
            const host = document.createElement('x-a');
            document.body.append(host);
            const look = (...nodes) => nodes.map(n => { const c = getComputedStyle(n);
                return [c.marginTop, c.marginRight, c.marginBottom, c.marginLeft, c.paddingTop].map(parseFloat).join('') }).join(' ');
            const out = [];
            const children = ['b', 's', 'u'].map(name => document.createElement(name));
            host.append(children[0]);
            host.attachShadow({ mode: 'open' }).innerHTML = '<slot></slot>';
            out.push(look(host, children[0]));
            host.append(children[1]);
            out.push(look(host, children[0], children[1]));
            children[1].before(children[2]);
            out.push(look(...children));
            children.forEach(child => child.remove());
            out.push(look(host));
            console.log(out.join(' | '));"##;
        assert_eq!(run(&script), "80000 316000 | 00000 00050 016200 | 00000 016204 00050 | 70000");
    }
}

#[test]
fn drawings_have_no_setters_for_their_attributes() {
    let out = run(r#"
        const p = document.getElementById('p');
        p.innerHTML = '<svg><circle /></svg>';
        const settable = (type, name) => !!Object.getOwnPropertyDescriptor(type.prototype, name).set;
        console.log('A', settable(SVGSVGElement, 'width'), settable(SVGSVGElement, 'viewBox'), settable(SVGCircleElement, 'r'),
            settable(SVGGraphicsElement, 'transform'), settable(HTMLImageElement, 'width'));
        p.querySelector('circle').setAttribute('r', 4);
        console.log('B', p.querySelector('circle').r.baseVal.value, settable(SVGCircleElement, 'r'));
    "#);
    assert!(out.contains("A false false false false true") && out.contains("B 4 false"), "{out}");
}

#[test]
fn documents_of_scripts_have_a_root() {
    let out = run(r#"
        const feed = new DOMParser().parseFromString('<feed><entry><title>A</title></entry><entry/><x><entry/></x></feed>', 'application/xml');
        const page = new DOMParser().parseFromString('<p>x</p>', 'text/html');
        console.log('A', feed.querySelectorAll(':root > entry').length, feed.querySelector(':root').tagName, page.querySelector(':root').tagName);
        console.log('B', document.querySelectorAll(':root').length, document.createElement('p').matches(':root'), document.documentElement.matches(':root'));
    "#);
    assert!(out.contains("A 2 feed HTML") && out.contains("B 1 false true"), "{out}");
}

#[test]
fn attribute_names_ignore_case_on_html_elements_only() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html("<body><svg id=s viewBox='0 0 1 1'></svg></body>");
    page.eval_js_for_devtools(r#"
        const box = document.createElement('div'), svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        box.innerHTML = '<img svgSrc="a">';
        const img = box.firstChild;
        img.setAttribute('fooBar', 1);
        svg.setAttribute('viewBox', '0 0 2 2');
        const seen = [img.getAttribute('svgSrc'), img.hasAttribute('SVGSRC'), img.getAttributeNames().join(' '), svg.getAttribute('viewBox')];
        img.removeAttribute('SvgSrc');
        seen.push(img.outerHTML, svg.outerHTML, document.getElementById('s').getAttribute('viewBox'));
        seen.join('|')
    "#);
    assert_eq!(page.js_console().last().unwrap(),
        "< a|true|svgsrc foobar|0 0 2 2|<img foobar=\"1\">|<svg viewBox=\"0 0 2 2\"></svg>|0 0 1 1");
}

#[test]
fn streams_pack_and_unpack() {
    let out = run(r#"
        const log = (n, p) => p.then(v => console.log(n, v), e => console.log(n, e.name));
        const through = (data, s) => new Response(new Blob([data]).stream().pipeThrough(s)).arrayBuffer();
        const text = b => new TextDecoder().decode(b), long = 'Surf '.repeat(9000);
        for (const f of ['gzip', 'deflate', 'deflate-raw'])
            log(f, through(long, new CompressionStream(f)).then(async p =>
                [p.byteLength < 9000, text(await through(p, new DecompressionStream(f))) === long].join()));
        log('broken', through('no archive', new DecompressionStream('gzip')));
        log('bytes', new Response('Hi').bytes().then(b => b instanceof Uint8Array && b.join()));
        log('empty', through('', new CompressionStream('gzip')).then(p => p.byteLength > 17));
        try { new DecompressionStream('br'); } catch (e) { console.log('format', e.name); }
        console.log('tag', String(new CompressionStream('gzip')));
    "#);
    for line in ["gzip true,true", "deflate true,true", "deflate-raw true,true", "broken TypeError", "empty true", "bytes 72,105",
        "format TypeError", "tag [object CompressionStream]"] {
        assert!(out.lines().any(|l| l.ends_with(line)), "{line}: {out}");
    }
}
