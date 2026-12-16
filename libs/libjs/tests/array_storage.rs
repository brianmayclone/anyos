// SPDX-License-Identifier: MIT
#![cfg(feature = "host")]

use libjs::value::{Elements, JsArray, MAX_ARRAY_INDEX};
use libjs::{JsEngine, JsValue};
use std::collections::BTreeMap;

#[test]
fn packed_holes_preserve_present_undefined_and_sparse_length() {
    let mut a = JsArray::from_vec(vec![
        JsValue::Empty,
        JsValue::Undefined,
        JsValue::Number(7.),
    ]);
    assert!(!a.has(0));
    assert!(a.has(1));
    assert_eq!(a.len(), 3);
    a.set(0, JsValue::Number(3.));
    a.set(MAX_ARRAY_INDEX, JsValue::Number(8.));
    assert_eq!(a.len(), MAX_ARRAY_INDEX + 1);
    assert_eq!(a.count(), 4);
    a.delete(1);
    assert_eq!(
        a.elements.keys().copied().collect::<Vec<_>>(),
        [0, 2, MAX_ARRAY_INDEX]
    );
    assert_eq!(a.pop().to_number(), 8.);
    a.set_length(2);
    assert_eq!(a.count(), 1);
    assert_eq!(a.get(0).to_number(), 3.);
    a.set_length(0);
    a.push(JsValue::Number(4.));
    assert_eq!(a.get(0).to_number(), 4.);
}

#[test]
fn list_splices_keep_names_and_values_in_sync() {
    let mut a = JsArray::new();
    let mut reference = Vec::new();
    for i in 0..250 {
        let index = i * 19 % (reference.len() + 1);
        a.insert_and_shift(index, JsValue::Number(i as f64));
        reference.insert(index, i);
        if i % 3 == 2 {
            let index = i * 37 % reference.len();
            assert_eq!(
                a.remove_and_shift(index).to_number(),
                reference.remove(index) as f64
            );
        }
        if i % 5 == 0 {
            a.reverse();
            reference.reverse();
        }
        assert_eq!(a.len(), reference.len());
        for (k, v) in reference.iter().enumerate() {
            assert_eq!(a.get(k).to_number(), *v as f64);
        }
        assert!(a.elements.keys().copied().eq(0..reference.len()));
    }
}

#[test]
fn packed_queue_ranges_and_sparse_edits_agree_with_ordered_map() {
    let mut elements = Elements::default();
    let mut reference = BTreeMap::new();
    let mut seed = 37u32;
    for i in 0..1024 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let k = if i < 128 {
            i
        } else {
            (seed >> 17) as usize % 191
        };
        if i < 128 || seed & 1 == 0 {
            let previous = elements.insert(k, JsValue::Number(i as f64));
            assert_eq!(
                previous.map(|v| v.to_number()),
                reference.insert(k, i as f64)
            );
        } else {
            assert_eq!(
                elements.remove(&k).map(|v| v.to_number()),
                reference.remove(&k)
            );
        }
        if i % 7 == 0 {
            assert_eq!(
                elements.pop_first().map(|(k, v)| (k, v.to_number())),
                reference.pop_first()
            );
        }
        assert_eq!(elements.len(), reference.len());
        assert!(elements
            .range(..k)
            .map(|(k, _)| k)
            .eq(reference.range(..k).map(|(k, _)| k)));
        assert!(elements
            .range(k..)
            .rev()
            .map(|(k, v)| (*k, v.to_number()))
            .eq(reference.range(k..).rev().map(|(k, v)| (*k, *v))));
    }
    assert!(elements
        .into_values()
        .map(|v| v.to_number())
        .eq(reference.into_values()));
}

#[test]
fn push_observes_descriptors_and_custom_prototypes() {
    let mut engine = JsEngine::new();
    let value = engine.eval(
        r#"
        let a = [], count = 0;
        Object.defineProperty(Array.prototype, '0', {
            set: function (v) { count += v; }, configurable: true
        });
        a.push(7, 9);
        delete Array.prototype[0];
        let b = [];
        Object.defineProperty(b, 'length', {writable: false});
        let rejected = false;
        try { b.push(5); } catch (e) { rejected = true; }
        [count, a.length, a[1], rejected].join(',')
        "#,
    );
    assert_eq!(value.to_js_string(), "7,2,9,true");
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn edit_dense_lists() {
    let mut list = JsArray::new();
    for index in 0..100 {
        list.push(JsValue::Number(index as f64));
    }
    let start = std::time::Instant::now();
    for n in 0..10000 {
        let i = n * 37 % 100;
        let value = list.remove_and_shift(i);
        list.insert_and_shift(i, value);
    }
    let elapsed = start.elapsed().as_micros();
    assert_eq!(list.len(), 100);
    for index in 0..100 {
        assert_eq!(list.get(index).to_number(), index as f64);
    }
    eprintln!("BENCH edit {elapsed} pairs=10000");
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn reconcile_indexed_children() {
    let mut engine = JsEngine::new();
    engine.set_step_limit(100_000_000);
    let start = std::time::Instant::now();
    let value = engine.eval(
        r#"
        function reconcile() {
            let old = [], changes = 0;
            for (let i=0; i<512; i++) old.push(i);
            for (let pass=0; pass<500; pass++) {
                let next = [];
                for (let i=0; i<old.length; i++) next.push(old[i]);
                next[pass]++;
                for (let i=0; i<next.length; i++) {
                    if (next[i] !== old[i]) changes++;
                }
                old = next;
            }
            return changes;
        }
        reconcile()
        "#,
    );
    let elapsed = start.elapsed().as_micros();
    assert_eq!(value.to_number(), 500.);
    eprintln!("BENCH indexed {elapsed} steps={}", engine.vm().steps);
}
