use alloc::string::String;

/// Runs a script on a page and gives `window.trace` after its microtasks.
fn trace(html: &str, script: &str) -> String {
    let dom = crate::html::parse(html);
    let mut runtime = crate::js::JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(script)]);
    runtime.run_microtask_checkpoint(&dom);
    runtime.engine.vm().get_global("window").get_property("trace").to_js_string()
}

/// Notes each record as `type name old +added -removed <previous >next`.
const NOTE: &str = r#"
    window.trace = '';
    const name = n => n ? n.id || n.data || n.nodeName : '';
    const watch = (target, options) => {
        const o = new MutationObserver(list => window.trace += list.map(r => [r.type, name(r.target), r.attributeName, r.oldValue,
            '+' + [...r.addedNodes].map(name), '-' + [...r.removedNodes].map(name), '<' + name(r.previousSibling), '>' + name(r.nextSibling)]
            .filter(x => x && !/^[-+<>]$/.test(x)).join(' ')).join(';') + '|');
        o.observe(target, options);
        return o;
    };
    const $ = id => document.getElementById(id);
    const make = id => { const n = document.createElement('i'); n.id = id; return n };
"#;

fn notes(html: &str, script: &str) -> String {
    trace(html, &(String::from(NOTE) + script))
}

#[test]
fn every_way_to_change_an_attribute_is_reported() {
    for (change, expected) in [
        ("p.setAttribute('Title', 'x')", "attributes p title|"),
        ("p.removeAttribute('lang')", "attributes p lang de|"),
        ("p.removeAttribute('missing')", ""),
        ("p.className = 'b'", "attributes p class a|"),
        ("p.classList.toggle('b')", "attributes p class a|"),
        ("p.classList.toggle('a', true)", ""),
        ("p.style.color = 'red'", "attributes p style|"),
        ("p.style.setProperty('color', 'red'); p.style.color = 'red'", "attributes p style|"),
        ("p.style.color = 'red'; p.style.color = 'blue'", "attributes p style;attributes p style color: red|"),
        ("p.dataset.userName = '1'", "attributes p data-user-name|"),
        ("p.hidden = true", "attributes p hidden|"),
        ("p.toggleAttribute('open')", "attributes p open|"),
        ("p.lang = 'en'", "attributes p lang de|"),
    ] {
        let script = alloc::format!("const p = $('p'); watch(p, {{attributeOldValue: true}}); {change}");
        let html = "<body><p id=p class=a lang=de>x</p></body>";
        let seen = notes(html, &script).replace("color: red;", "color: red");
        assert_eq!(seen, expected, "{change}");
        // Knockout starts its tasks this way.
        let loose = script.replace("$('p')", "document.createElement('p')").replace("; p.", "; p.").replacen("; ", "; p.id = 'p'; p.className = 'a'; p.lang = 'de'; ", 1);
        assert_eq!(notes(html, &loose).replace("color: red;", "color: red"), expected, "loose: {change}");
    }
}

#[test]
fn child_lists_report_nodes_and_neighbours() {
    for (change, expected) in [
        ("d.appendChild(make('n'))", "childList d +n <b|"),
        ("d.insertBefore(make('n'), $('b'))", "childList d +n <a >b|"),
        ("$('a').remove()", "childList d -a >b|"),
        ("d.removeChild($('b'))", "childList d -b <a|"),
        ("d.replaceChild(make('n'), $('a'))", "childList d +n -a >b|"),
        ("$('b').replaceWith(make('n'), 'x')", "childList d +n,x -b <a|"),
        ("d.append(make('m'), make('n'))", "childList d +m,n <b|"),
        ("d.prepend(make('m'), make('n'))", "childList d +m,n >a|"),
        ("d.prepend($('b'), $('a')); window.trace = [...d.children].map(n => n.id).join()", "b,achildList d -b <a;childList d -a;childList d +b,a|"),
        ("$('a').after(make('m'), make('n'))", "childList d +m,n <a >b|"),
        ("d.replaceChildren(make('n'))", "childList d +n -a,b|"),
        ("d.textContent = 'x'", "childList d +x -a,b|"),
        ("d.innerHTML = '<i id=m></i><i id=n></i>'", "childList d +m,n -a,b|"),
        ("d.insertAdjacentHTML('beforeend', '<i id=n></i>')", "childList d +n <b|"),
        ("const f = document.createDocumentFragment(); f.append(make('m'), make('n')); d.appendChild(f)", "childList d +m,n <b|"),
        // A move takes the node out first.
        ("d.appendChild($('a'))", "childList d -a >b;childList d +a <b|"),
        ("d.appendChild(make('m')); d.appendChild(make('n'))", "childList d +m <b;childList d +n <m|"),
        // Below the children only `subtree` sees changes.
        ("$('a').append('x')", ""),
    ] {
        let script = alloc::format!("const d = $('d'); watch(d, {{childList: true}}); {change}");
        assert_eq!(notes("<body><div id=d><i id=a></i><i id=b></i></div></body>", &script), expected, "{change}");
    }
}

#[test]
fn options_choose_what_is_reported() {
    let html = "<body><div id=d><p id=p></p></div><p id=q></p></body>";
    for (script, expected) in [
        ("watch(document, {subtree: true, attributes: true}); $('p').title = 'x'", "attributes p title|"),
        ("watch($('d'), {subtree: true, attributes: true}); $('q').title = 'x'", ""),
        ("watch($('d'), {attributes: true}); $('p').title = 'x'", ""),
        ("watch($('p'), {attributeFilter: ['class']}); $('p').title = 'x'; $('p').className = 'y'", "attributes p class|"),
        ("watch($('p'), {childList: true}); $('p').title = 'x'", ""),
        // The old value is there on request only.
        ("$('p').title = 'x'; watch($('p'), {attributes: true}); $('p').title = 'y'", "attributes p title|"),
        ("const o = watch($('p'), {attributes: true}); $('p').title = 'x'; o.disconnect()", ""),
        ("const o = watch($('p'), {attributes: true}); $('p').style.color = 'red'; $('p').title = 'x'; window.trace = o.takeRecords().map(r => r.attributeName).join()",
         "style,title"),
        // Removed parts are followed until the notification.
        ("watch($('d'), {subtree: true, attributes: true}); const p = $('p'); p.remove(); p.title = 'x'; queueMicrotask(() => p.lang = 'y')",
         "attributes p title|"),
        ("try { new MutationObserver(() => 1).observe($('p'), {}) } catch (e) { window.trace = e.name }", "TypeError"),
        ("try { new MutationObserver(() => 1).observe({}, {childList: true}) } catch (e) { window.trace = e.name }", "TypeError"),
        ("try { new MutationObserver(() => 1).observe($('p'), {attributes: false, attributeOldValue: true}) } catch (e) { window.trace = e.name }", "TypeError"),
    ] {
        assert_eq!(notes(html, script), expected, "{script}");
    }
}

#[test]
fn character_data_changes_deliver_batched_records_at_checkpoints() {
    let dom = crate::html::parse("<main></main>");
    let mut runtime = crate::js::JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[alloc::string::String::from(r#"
        const text = document.createTextNode('a');
        const other = document.createTextNode('untouched');
        let calls = 0;
        window.trace = '';
        const obs = new MutationObserver(function(records, owner) {
            window.trace += records.length + records[0].oldValue + (owner === obs && this === obs && records[0].target === text && records[0].type === 'characterData');
            if (++calls === 1) text.data = "d";
        });
        obs.observe(text, {characterData:true, characterDataOldValue:true});
        other.data = 'ignored';
        text.textContent = 'b';
        text.nodeValue = 'c';
        window.trace += 'sync';
        queueMicrotask(() => {window.trace += 'next';});
    "#)]);
    runtime.run_microtask_checkpoint(&dom);
    assert_eq!(
        runtime
            .engine
            .vm()
            .get_global("window")
            .get_property("trace")
            .to_js_string(),
        "sync2atruenext1ctrue"
    );
}

#[test]
fn character_data_observer_take_records_and_disconnect() {
    let dom = crate::html::parse("<main>first</main>");
    let mut runtime = crate::js::JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[alloc::string::String::from(
            r#"
        const root = document.querySelector("main");
        const text = root.firstChild;
        const obs = new MutationObserver(() => {window.trace = 'unexpected';});
        obs.observe(root, {characterData:true, subtree:true});
        obs.observe(root, {characterData:true, subtree:true});
        text.textContent = "second";
        const r = obs.takeRecords();
        window.trace = r.length + ':' + r[0].oldValue + ':' + obs.takeRecords().length;
        text.data = "third";
        obs.disconnect();
        text.data = "fourth";
        window.trace += ':' + obs.takeRecords().length;
    "#,
        )],
    );
    runtime.run_microtask_checkpoint(&dom);
    assert_eq!(
        runtime
            .engine
            .vm()
            .get_global("window")
            .get_property("trace")
            .to_js_string(),
        "1:null:0:0"
    );
}
