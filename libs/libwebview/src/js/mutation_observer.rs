//! CharacterData records for document-local MutationObservers. A single
//! notification microtask drains all observers scheduled in this turn.
use alloc::vec::Vec;
use libjs::{vm::native_fn, JsValue, Vm};

struct Watch {
    observer: JsValue,
    target: JsValue,
    subtree: bool,
    old: bool,
}

#[derive(Default)]
pub(super) struct Queue {
    watches: Vec<Watch>,
    pending: Vec<(JsValue, Vec<JsValue>)>,
    scheduled: bool,
}

impl Queue {
    fn take(&mut self, observer: &JsValue) -> Vec<JsValue> {
        self.pending
            .iter_mut()
            .find(|(owner, _)| owner.strict_eq(observer))
            .map(|(_, records)| core::mem::take(records))
            .unwrap_or_default()
    }
}

pub(super) fn constructor(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let observer = JsValue::new_object();
    observer.set_hidden_property(
        "__callback".into(),
        args.first().cloned().unwrap_or(JsValue::Undefined),
    );
    observer.set_hidden_property("observe".into(), native_fn("observe", observe));
    observer.set_hidden_property("disconnect".into(), native_fn("disconnect", disconnect));
    observer.set_hidden_property(
        "takeRecords".into(),
        native_fn("takeRecords", |vm, _| {
            JsValue::new_array(
                super::get_bridge(vm)
                    .map(|b| b.observers.clone())
                    .map(|q| q.borrow_mut().take(&vm.current_this))
                    .unwrap_or_default(),
            )
        }),
    );
    observer
}

fn observe(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [target, options, ..] = args else {
        return JsValue::Undefined;
    };
    let old = options.get_property("characterDataOldValue").to_boolean();
    let enabled = options.get_property("characterData");
    let owner = vm.current_this.clone();
    let Some(bridge) = super::get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let mut list = bridge.observers.borrow_mut();
    list.watches
        .retain(|entry| !entry.observer.strict_eq(&owner) || !entry.target.strict_eq(target));
    if enabled.to_boolean()
        || (enabled.is_undefined() && !options.get_property("characterDataOldValue").is_undefined())
    {
        list.watches.push(Watch {
            observer: owner,
            target: target.clone(),
            subtree: options.get_property("subtree").to_boolean(),
            old,
        });
    }
    JsValue::Undefined
}

fn disconnect(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    if let Some(bridge) = super::get_bridge(vm) {
        let mut list = bridge.observers.borrow_mut();
        list.watches.retain(|e| !e.observer.strict_eq(&owner));
        list.take(&owner);
    }
    JsValue::Undefined
}

fn notify(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(bridge) = super::get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let state = bridge.observers.clone();
    let owners = {
        let mut queue = state.borrow_mut();
        queue.scheduled = false;
        queue
            .pending
            .iter()
            .map(|(owner, _)| owner.clone())
            .collect::<Vec<_>>()
    };
    // A previous callback may have disconnected another observer, taken its
    // records or appended new ones. Drain each list just before calling it.
    for observer in owners {
        let records = {
            let mut queue = state.borrow_mut();
            let records = queue.take(&observer);
            queue
                .pending
                .retain(|(owner, _)| !owner.strict_eq(&observer));
            records
        };
        if !records.is_empty() {
            let callback = observer.get_property("__callback");
            vm.call_value(
                &callback,
                &[JsValue::new_array(records), observer.clone()],
                observer,
            );
        }
    }
    JsValue::Undefined
}

pub(super) fn changing(vm: &mut Vm, id: i64) {
    let Some(bridge) = super::get_bridge(vm) else {
        return;
    };
    let state = bridge.observers.clone();
    let target = vm.current_this.clone();
    let mut interested: Vec<(JsValue, bool)> = Vec::new();
    for entry in &state.borrow().watches {
        let root = &entry.target;
        if !root.strict_eq(&target) {
            if !entry.subtree {
                continue;
            }
            let mut cursor = target.clone();
            for _ in 0..256 {
                cursor = super::element::live_parent(vm, &cursor);
                if !cursor.is_object() || cursor.strict_eq(root) {
                    break;
                }
            }
            if !cursor.strict_eq(root) {
                continue;
            }
        }
        let observer = entry.observer.clone();
        let old = entry.old;
        if let Some((_, needed)) = interested
            .iter_mut()
            .find(|(other, _)| other.strict_eq(&observer))
        {
            *needed |= old;
        } else {
            interested.push((observer, old));
        }
    }
    for (observer, old) in interested {
        let record = JsValue::new_object();
        record.set_property("type".into(), JsValue::String("characterData".into()));
        record.set_property("target".into(), target.clone());
        let previous = if old {
            match target.get_property("__dom_prop_textContent") {
                JsValue::Undefined => JsValue::String(super::read_text_content(vm, id).into()),
                value => value,
            }
        } else {
            JsValue::Null
        };
        record.set_property("oldValue".into(), previous);
        for name in [
            "previousSibling",
            "nextSibling",
            "attributeName",
            "attributeNamespace",
        ] {
            record.set_property(name.into(), JsValue::Null);
        }
        for name in ["addedNodes", "removedNodes"] {
            record.set_property(name.into(), JsValue::new_array(Vec::new()));
        }
        let mut queue = state.borrow_mut();
        if !queue.scheduled {
            queue.scheduled = true;
            vm.enqueue_microtask(native_fn("notifyMutationObservers", notify), Vec::new());
        }
        if let Some((_, records)) = queue
            .pending
            .iter_mut()
            .find(|(owner, _)| owner.strict_eq(&observer))
        {
            records.push(record);
        } else {
            queue.pending.push((observer, alloc::vec![record]));
        }
    }
}

#[test]
fn character_data_changes_deliver_batched_records_at_checkpoints() {
    let dom = crate::html::parse("<main></main>");
    let mut runtime = super::JsRuntime::new();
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
    let mut runtime = super::JsRuntime::new();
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
