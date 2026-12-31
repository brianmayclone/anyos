use alloc::string::ToString;

use crate::WebView;

fn page(url: &str, script: &str) -> WebView {
    let mut page = WebView::new(400, 300);
    page.set_url(url);
    page.set_html_no_js("<body></body>");
    page.execute_js(&[script.to_string()]);
    page
}

fn turn(pages: &mut [&mut WebView]) {
    for _ in 0..40 {
        for page in pages.iter_mut() {
            page.tick(100);
        }
    }
}

#[test]
fn a_lock_lasts_until_its_promise_settles_and_requests_keep_their_order() {
    let mut page = page("https://order.test/", r#"
        const log = (...a) => console.log(...a);
        let free; const gate = new Promise(done => free = done);
        navigator.locks.request('a', async lock => { log('1', lock.name, lock.mode, String(lock)); await gate; return 7; }).then(v => log('result', v));
        navigator.locks.request('a', { mode: 'shared' }, lock => log('2', lock.mode));
        navigator.locks.request('a', { mode: 'shared' }, lock => log('3', lock.mode));
        navigator.locks.request('b', () => { throw new RangeError('x'); }).catch(e => log('thrown', e.name));
        navigator.locks.request('a', { ifAvailable: true }, lock => log('none', lock));
        navigator.locks.query().then(s => { log(s.held.length, s.pending.map(p => p.name + p.mode).join()); });
        setTimeout(() => free(), 300);
        log('first');
    "#);
    turn(&mut [&mut page]);
    let out = page.js_console().join("\n");
    assert!(out.starts_with("first\n"), "{out}");
    for line in ["1 a exclusive [object Lock]", "none null", "thrown RangeError", "2 ashared,ashared"] {
        assert!(out.contains(line), "{line}: {out}");
    }
    let at = |line: &str| out.find(line).unwrap_or_else(|| panic!("{line}: {out}"));
    assert!(at("none null") < at("result 7") && at("result 7") < at("2 shared") && at("2 shared") < at("3 shared"), "{out}");
}

#[test]
fn pages_of_an_origin_share_locks_and_closing_one_frees_them() {
    let hold = "navigator.locks.request('x', () => { console.log('mine'); return new Promise(() => {}); });";
    let mut first = page("https://shared.test/one", hold);
    turn(&mut [&mut first]);
    let mut second = page("https://shared.test/two", hold);
    let mut other = page("https://elsewhere.test/", hold);
    turn(&mut [&mut first, &mut second, &mut other]);
    assert_eq!(first.js_console().join("\n"), "mine");
    assert_eq!(second.js_console().join("\n"), "");
    assert_eq!(other.js_console().join("\n"), "mine");
    drop(first);
    turn(&mut [&mut second]);
    assert_eq!(second.js_console().join("\n"), "mine");
    // Leaving the page counts as well.
    let mut third = page("https://shared.test/three", hold);
    second.navigate_clear();
    turn(&mut [&mut third]);
    assert_eq!(third.js_console().join("\n"), "mine");
}

#[test]
fn another_page_can_steal_a_lock() {
    let mut first = page("https://steal.test/", r#"
        navigator.locks.request('x', () => new Promise(() => {})).catch(e => console.log(e.name));
    "#);
    turn(&mut [&mut first]);
    let mut second = page("https://steal.test/", r#"
        navigator.locks.request('x', { steal: true }, lock => console.log('taken', lock.mode));
    "#);
    turn(&mut [&mut first, &mut second]);
    assert_eq!(first.js_console().join("\n"), "AbortError");
    assert_eq!(second.js_console().join("\n"), "taken exclusive");
}

#[test]
fn waiting_can_be_aborted_and_wrong_requests_fail() {
    let mut page = page("https://abort.test/", r#"
        const locks = navigator.locks, name = e => e.name, stop = new AbortController();
        locks.request('x', () => new Promise(done => setTimeout(done, 500)));
        const out = [locks.request('x', { signal: stop.signal }, () => console.log('never')).catch(e => e)];
        locks.request('x', () => console.log('next'));
        stop.abort('enough');
        out.push(locks.request('-x', () => {}).catch(name), locks.request('x').catch(name),
            locks.request('x', { mode: 'other' }, () => {}).catch(name),
            locks.request('x', { steal: true, ifAvailable: true }, () => {}).catch(name),
            locks.request('x', { steal: true, mode: 'shared' }, () => {}).catch(name),
            locks.request('x', { signal: AbortSignal.abort(3) }, () => {}).catch(String));
        Promise.all(out).then(all => console.log(all.join()));
        try { new LockManager(); } catch (e) { console.log(e.name); }
    "#);
    turn(&mut [&mut page]);
    assert_eq!(page.js_console().join("\n"),
        "TypeError\nenough,NotSupportedError,TypeError,TypeError,NotSupportedError,NotSupportedError,3\nnext");
}

#[test]
fn locks_need_a_secure_context() {
    let page = page("http://plain.test/", "console.log(typeof navigator.locks, typeof LockManager);");
    assert_eq!(page.js_console().join("\n"), "undefined undefined");
}
