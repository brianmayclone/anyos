// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Quick-add lists of the filter dialog: conditions and actions that can be
//! added with one click. Entries are ranked favourites first, then by how
//! often they were used; the lists persist in `<base_dir>/filter_quick.json`.

use anyos_std::json::Value;
use anyos_std::{String, Vec};

use super::engine::*;
use super::store::{action_from_json, action_to_json, leaf_from_json, leaf_to_json};

pub(crate) struct Entry<T> {
    pub item: T,
    pub count: u32,
    pub fav: bool,
}

pub(crate) struct Quick {
    pub conds: Vec<Entry<Leaf>>,
    pub acts: Vec<Entry<Action>>,
}

fn path(base_dir: &str) -> String {
    alloc::format!("{}/filter_quick.json", base_dir)
}

pub(crate) fn same_leaf(a: &Leaf, b: &Leaf) -> bool {
    a.field == b.field && a.op == b.op && a.negate == b.negate && a.value == b.value && a.arg == b.arg
}

fn leaf(field: Field, op: Op, value: &str, negate: bool) -> Leaf {
    Leaf { field, arg: String::new(), op, value: String::from(value), negate }
}

/// Address specific conditions are not worth remembering.
fn recordable(l: &Leaf) -> bool {
    !matches!(l.field, Field::From | Field::To | Field::Cc | Field::Header) && (!l.value.is_empty() || l.op == Op::Exists)
}

impl Quick {
    pub(crate) fn load(base_dir: &str) -> Quick {
        let mut q = Quick { conds: Vec::new(), acts: Vec::new() };
        if let Ok(text) = anyos_std::fs::read_to_string(&path(base_dir)) {
            if let Ok(root) = Value::parse(&text) {
                for v in root["conds"].as_array().into_iter().flatten() {
                    if let Some(l) = leaf_from_json(v) {
                        q.conds.push(Entry { item: l, count: v["count"].as_i64().unwrap_or(0) as u32, fav: v["fav"].as_bool().unwrap_or(false) });
                    }
                }
                for v in root["acts"].as_array().into_iter().flatten() {
                    if let Some(a) = action_from_json(v) {
                        q.acts.push(Entry { item: a, count: v["count"].as_i64().unwrap_or(0) as u32, fav: v["fav"].as_bool().unwrap_or(false) });
                    }
                }
            }
        }
        q.add_defaults();
        q.sort();
        q
    }

    fn add_defaults(&mut self) {
        let conds = [
            leaf(Field::Age, Op::Greater, "3", false),
            leaf(Field::Age, Op::Greater, "7", false),
            leaf(Field::Age, Op::Greater, "30", false),
            leaf(Field::Age, Op::Greater, "90", false),
            leaf(Field::Read, Op::Is, "yes", false),
            leaf(Field::Read, Op::Is, "no", false),
            leaf(Field::Starred, Op::Is, "no", false),
            leaf(Field::Attachment, Op::Is, "yes", false),
            leaf(Field::Size, Op::Greater, "1024", false),
        ];
        for c in conds {
            if !self.conds.iter().any(|e| same_leaf(&e.item, &c)) {
                self.conds.push(Entry { item: c, count: 0, fav: false });
            }
        }
        for a in [Action::MarkRead, Action::Trash, Action::Star] {
            if !self.acts.iter().any(|e| e.item == a) {
                self.acts.push(Entry { item: a, count: 0, fav: false });
            }
        }
    }

    /// Favourites first, then most used; the sort is stable so defaults keep their order.
    pub(crate) fn sort(&mut self) {
        self.conds.sort_by(|a, b| (b.fav, b.count).cmp(&(a.fav, a.count)));
        self.acts.sort_by(|a, b| (b.fav, b.count).cmp(&(a.fav, a.count)));
    }

    pub(crate) fn save(&self, base_dir: &str) {
        let mut conds = Value::new_array();
        for e in &self.conds {
            let mut o = leaf_to_json(&e.item);
            o.set("count", (e.count as i64).into());
            o.set("fav", e.fav.into());
            conds.push(o);
        }
        let mut acts = Value::new_array();
        for e in &self.acts {
            let mut o = action_to_json(&e.item);
            o.set("count", (e.count as i64).into());
            o.set("fav", e.fav.into());
            acts.push(o);
        }
        let mut root = Value::new_object();
        root.set("conds", conds);
        root.set("acts", acts);
        let _ = anyos_std::fs::write_bytes(&path(base_dir), root.to_json_string_pretty().as_bytes());
    }

    /// Counts the conditions and actions of a saved rule as used.
    pub(crate) fn record(&mut self, rule: &Rule) {
        fn walk(g: &Group, out: &mut Vec<Leaf>) {
            for c in &g.children {
                match c {
                    Node::Leaf(l) => out.push(l.clone()),
                    Node::Group(g) => walk(g, out),
                }
            }
        }
        let mut leaves = Vec::new();
        walk(&rule.cond, &mut leaves);
        for l in leaves.into_iter().filter(recordable) {
            match self.conds.iter_mut().find(|e| same_leaf(&e.item, &l)) {
                Some(e) => e.count += 1,
                None => self.conds.push(Entry { item: l, count: 1, fav: false }),
            }
        }
        for a in &rule.actions {
            match self.acts.iter_mut().find(|e| e.item == *a) {
                Some(e) => e.count += 1,
                None => self.acts.push(Entry { item: a.clone(), count: 1, fav: false }),
            }
        }
        self.sort();
    }
}
