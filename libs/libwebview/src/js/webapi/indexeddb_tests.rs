//! `indexedDB` and `caches` as pages use them.

use alloc::string::{String, ToString};

const SETUP: &str = r#"
    const wait = request => new Promise((good, bad) => { request.onsuccess = () => good(request.result); request.onerror = event => { event.preventDefault(); bad(request.error); }; });
    const end = tx => new Promise(done => { tx.oncomplete = () => done('complete'); tx.onabort = () => done('abort'); });
    const open = (name, version, upgrade) => { const request = indexedDB.open(name, version); request.onupgradeneeded = event => upgrade(request.result, event, request.transaction); return wait(request); };
    const name = run => { try { run(); return 'fine'; } catch (error) { return error.name; } };
    const show = value => JSON.stringify(value);
    const people = db => { const store = db.createObjectStore('people', { keyPath: 'id' }); store.createIndex('town', 'town'); store.createIndex('tags', 'tags', { multiEntry: true }); store.createIndex('mail', 'mail', { unique: true }); };
"#;

fn run(script: &str) -> String {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html_no_js("<body></body>");
    page.execute_js(&[alloc::format!(
        "{SETUP}(async () => {{ {script} }})().catch(error => console.log('failed', error.name, error.message));"
    )]);
    for _ in 0..60 {
        page.run_timers_with_budget(16, 50);
    }
    page.js_console().iter().map(|line| line.to_string()).collect::<alloc::vec::Vec<_>>().join("\n")
}

#[test]
fn records_are_found_by_key_and_by_index() {
    let out = run(r#"
        const db = await open('a', 2, (db, event) => { console.log(event.oldVersion, event.newVersion); people(db); });
        const tx = db.transaction('people', 'readwrite'), store = tx.objectStore('people');
        for (const [id, town, tags] of [[3, 'Ulm', ['x', 'y']], [1, 'Bonn', ['y']], [2, 'Ulm', []]]) store.put({ id, town, tags, mail: id + '@' });
        console.log(await end(tx), db.version, db.objectStoreNames.contains('people'), db.objectStoreNames.length);
        const read = db.transaction('people').objectStore('people');
        console.log(show(await wait(read.get(2))), await wait(read.get(9)), await wait(read.count()));
        console.log(show(await wait(read.getAllKeys())), show((await wait(read.index('town').getAll('Ulm'))).map(p => p.id)), show(await wait(read.index('tags').getAllKeys('y'))));
        console.log(show(await wait(read.getAllKeys(IDBKeyRange.lowerBound(1, true)))), show(await wait(read.getAllKeys(null, 1))), await wait(read.index('town').getKey('Bonn')));
        console.log(show(Array.from(read.indexNames)), String(db), String(indexedDB), show(await indexedDB.databases()));
    "#);
    assert_eq!(out, "0 2\ncomplete 2 true 1\n{\"id\":2,\"town\":\"Ulm\",\"tags\":[],\"mail\":\"2@\"} undefined 3\n\
        [1,2,3] [2,3] [1,3]\n[2,3] [1] 1\n[\"mail\",\"tags\",\"town\"] [object IDBDatabase] [object IDBFactory] [{\"name\":\"a\",\"version\":2}]");
}

#[test]
fn a_failed_change_leaves_nothing_behind() {
    let out = run(r#"
        const db = await open('b', 1, people);
        const first = db.transaction('people', 'readwrite');
        first.objectStore('people').add({ id: 1, mail: 'a' });
        await end(first);
        const second = db.transaction('people', 'readwrite'), store = second.objectStore('people'), ended = end(second);
        store.put({ id: 1, mail: 'changed' }); store.add({ id: 5, mail: 'e' });
        const bad = store.add({ id: 6, mail: 'changed' });
        bad.onerror = event => console.log('error', bad.error.name, event.target === bad, second.error);
        console.log(await ended, second.error.name, name(() => store.get(1)));
        const read = db.transaction('people').objectStore('people');
        console.log(show(await wait(read.getAll())), await wait(read.index('mail').count()));
        const third = db.transaction('people', 'readwrite'), kept = end(third);
        await wait(third.objectStore('people').add({ id: 1 })).catch(error => console.log(error.name));
        third.objectStore('people').add({ id: 2 });
        console.log(await kept, await wait(db.transaction('people').objectStore('people').count()));
        await open('b', 2, (db, event, tx) => { db.deleteObjectStore('people'); db.createObjectStore('new'); tx.abort(); }).catch(error => console.log(error.name));
    "#);
    assert!(out.starts_with("error ConstraintError true null\nabort ConstraintError TransactionInactiveError\n\
        [{\"id\":1,\"mail\":\"a\"}] 1\nConstraintError\ncomplete 2"), "{out}");
}

#[test]
fn cursors_walk_change_and_delete() {
    let out = run(r#"
        const db = await open('c', 1, db => { db.createObjectStore('n', { autoIncrement: true }).createIndex('kind', 'kind'); });
        const tx = db.transaction('n', 'readwrite'), store = tx.objectStore('n');
        for (let i = 0; i < 6; i++) store.add({ i, kind: i % 2 ? 'odd' : 'even' });
        const walk = (source, range, direction, each) => new Promise(done => {
            const seen = [], request = source.openCursor(range, direction);
            request.onsuccess = () => { const c = request.result; if (!c) return done(seen.join()); seen.push(c.key + ':' + c.primaryKey); (each || (() => c.continue()))(c); };
        });
        console.log(await walk(store, IDBKeyRange.bound(2, 5, false, true)), await walk(store, null, 'prev', c => c.advance(2)));
        console.log(await walk(store.index('kind')), await walk(store.index('kind'), null, 'nextunique'), await walk(store.index('kind'), null, 'prevunique'));
        await walk(store, null, 'next', c => { if (c.value.i < 3) c.delete(); else c.update({ i: c.value.i * 10 }); c.continue(); });
        console.log(show(await wait(store.getAll())), await wait(store.index('kind').count()), await wait(store.add('x')));
        console.log(await walk(store, null, 'next', c => c.continue(c.key < 6 ? 6 : undefined)));
    "#);
    assert_eq!(out, "2:2,3:3,4:4 6:6,4:4,2:2\neven:1,even:3,even:5,odd:2,odd:4,odd:6 even:1,odd:2 odd:2,even:1\n\
        [{\"i\":30},{\"i\":40},{\"i\":50}] 0 7\n4:4,6:6,7:7");
}

#[test]
fn keys_have_an_order_and_misuse_is_refused() {
    let out = run(r#"
        const keys = [[], 'b', new Date(5), 3, [1, 'a'], 'a', -1, new Uint8Array([1]), [1]];
        console.log(show(keys.sort(indexedDB.cmp)), indexedDB.cmp(new Uint8Array([1, 2]), new Uint8Array([1, 3]).buffer));
        console.log([name(() => indexedDB.cmp(NaN, 1)), name(() => indexedDB.cmp({}, 1)), name(() => IDBKeyRange.bound(2, 1)), name(() => indexedDB.open('x', 0)), name(() => new IDBDatabase())].join());
        const db = await open('d', 1, db => { db.createObjectStore('plain'); db.createObjectStore('deep', { keyPath: 'a.b', autoIncrement: true }); console.log(name(() => db.createObjectStore('plain')), name(() => db.createObjectStore('p', { keyPath: 'a b' }))); });
        const tx = db.transaction(['plain', 'deep'], 'readwrite'), plain = tx.objectStore('plain'), deep = tx.objectStore('deep');
        console.log([name(() => plain.put(1)), name(() => deep.put({}, 1)), name(() => plain.put(() => 1, 1)), name(() => tx.objectStore('none')), name(() => db.createObjectStore('late'))].join());
        const value = { list: [1] };
        plain.put(value, ['k', 1]); value.list.push(2); deep.put({}); deep.put({ a: { b: 7 } }); deep.put({ a: { c: 1 } });
        console.log(show(await wait(plain.get(['k', 1]))), show(await wait(deep.getAll())));
        console.log(name(() => db.transaction('plain').objectStore('plain').put(1, 1)), name(() => db.transaction([])), name(() => db.transaction('none')));
        db.close(); console.log(name(() => db.transaction('plain')));
    "#);
    assert_eq!(out, "[-1,3,\"1970-01-01T00:00:00.005Z\",\"a\",\"b\",{\"0\":1},[],[1],[1,\"a\"]] -1\n\
        DataError,DataError,DataError,TypeError,TypeError\nConstraintError SyntaxError\n\
        DataError,DataError,DataCloneError,NotFoundError,InvalidStateError\n\
        {\"list\":[1]} [{\"a\":{\"b\":1}},{\"a\":{\"b\":7}},{\"a\":{\"c\":1,\"b\":8}}]\nReadOnlyError InvalidAccessError NotFoundError\nInvalidStateError");
}

#[test]
fn new_versions_wait_for_old_connections() {
    let out = run(r#"
        const old = await open('e', 1, db => db.createObjectStore('s'));
        old.onversionchange = event => { console.log('asked', event.oldVersion, event.newVersion); setTimeout(() => old.close(), 20); };
        const request = indexedDB.open('e', 3);
        request.onblocked = () => console.log('blocked');
        request.onupgradeneeded = event => { console.log('upgrade', event.oldVersion); request.transaction.objectStore('s').put(1, 1); };
        const db = await wait(request);
        console.log(db.version, await wait(db.transaction('s').objectStore('s').get(1)), await open('e', 2).catch(error => error.name));
        const one = db.transaction('s', 'readwrite'), two = db.transaction('s', 'readwrite'), order = [];
        two.objectStore('s').put('second', 1).onsuccess = () => order.push('second');
        const put = one.objectStore('s').put('first', 1); put.onsuccess = () => { order.push('first'); one.objectStore('s').get(1).onsuccess = event => order.push(event.target.result); };
        await end(two); console.log(order.join());
        db.onversionchange = () => db.close();
        await wait(indexedDB.deleteDatabase('e'));
        console.log((await indexedDB.databases()).length);
    "#);
    assert_eq!(out, "asked 1 3\nblocked\nupgrade 1\n3 1 VersionError\nfirst,first,second\n0");
}

#[test]
fn answers_are_stored_with_their_requests() {
    let out = run(r#"
        const cache = await caches.open('v1'), url = 'https://site.test/a?x=1';
        const response = new Response('text', { status: 201, headers: { 'X-Own': 'yes', Vary: 'Accept' } });
        await cache.put(url, response);
        const found = await cache.match('/a?x=1#part');
        console.log(found.status, found.headers.get('x-own'), await found.text(), await (await caches.match(url)).text(), response.bodyUsed);
        console.log(await cache.match('/a'), (await cache.match('/a', { ignoreSearch: true })).status, await cache.match(new Request(url, { headers: { Accept: 'image/png' } })));
        await cache.put(url, new Response('new'));
        console.log((await cache.keys()).map(request => request.url).join(), (await cache.matchAll()).length, await (await cache.match(url)).text());
        console.log(await cache.put(new Request(url, { method: 'POST', body: '1' }), new Response('')).catch(error => error.name), await cache.put(url, response).catch(error => error.name));
        console.log(await cache.delete(url), await cache.delete(url), await caches.has('v1'), (await caches.keys()).join(), await caches.delete('v1'), await caches.has('v1'), String(caches), cache instanceof Cache);
    "#);
    assert_eq!(out, "201 yes text text true\nundefined 201 undefined\nhttps://site.test/a?x=1 1 new\nTypeError TypeError\n\
        true false true v1 true false [object CacheStorage] true");
}
