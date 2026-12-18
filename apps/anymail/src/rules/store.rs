// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! JSON persistence of filter rules (`<base_dir>/filters.json`).

use anyos_std::json::Value;
use anyos_std::{String, Vec};

use super::engine::*;

pub(crate) fn path(base_dir: &str) -> String {
    alloc::format!("{}/filters.json", base_dir)
}

const FIELDS: [(Field, &str); 21] = [
    (Field::From, "from"),
    (Field::To, "to"),
    (Field::Cc, "cc"),
    (Field::Subject, "subject"),
    (Field::Body, "body"),
    (Field::Size, "size"),
    (Field::Age, "age"),
    (Field::Attachment, "attachment"),
    (Field::AttachCount, "attachcount"),
    (Field::ToCount, "tocount"),
    (Field::CcCount, "cccount"),
    (Field::RcptCount, "rcptcount"),
    (Field::TextSize, "textsize"),
    (Field::Html, "html"),
    (Field::Read, "read"),
    (Field::Starred, "starred"),
    (Field::Answered, "answered"),
    (Field::Header, "header"),
    (Field::AttachName, "attachname"),
    (Field::AttachType, "attachtype"),
    (Field::FromKnown, "fromknown"),
];

const OPS: [(Op, &str); 10] = [
    (Op::Contains, "contains"),
    (Op::Equals, "equals"),
    (Op::StartsWith, "starts"),
    (Op::EndsWith, "ends"),
    (Op::Wildcard, "wildcard"),
    (Op::Regex, "regex"),
    (Op::In, "in"),
    (Op::Greater, "greater"),
    (Op::Less, "less"),
    (Op::Exists, "exists"),
];

fn field_name(f: Field) -> &'static str {
    FIELDS.iter().find(|(x, _)| *x == f).map(|(_, n)| *n).unwrap_or("subject")
}
fn op_name(o: Op) -> &'static str {
    if o == Op::Is {
        return "is";
    }
    OPS.iter().find(|(x, _)| *x == o).map(|(_, n)| *n).unwrap_or("contains")
}

pub(crate) fn leaf_to_json(l: &Leaf) -> Value {
    node_to_json(&Node::Leaf(l.clone()))
}

pub(crate) fn leaf_from_json(v: &Value) -> Option<Leaf> {
    match node_from_json(v, 0)? {
        Node::Leaf(l) => Some(l),
        _ => None,
    }
}

fn node_to_json(n: &Node) -> Value {
    let mut o = Value::new_object();
    match n {
        Node::Leaf(l) => {
            o.set("t", "leaf".into());
            o.set("field", field_name(l.field).into());
            o.set("op", op_name(l.op).into());
            o.set("value", l.value.as_str().into());
            o.set("arg", l.arg.as_str().into());
            o.set("not", l.negate.into());
        }
        Node::Group(g) => return group_to_json(g),
    }
    o
}

fn group_to_json(g: &Group) -> Value {
    let mut o = Value::new_object();
    o.set("t", "group".into());
    o.set("logic", if g.logic == Logic::And { "and" } else { "or" }.into());
    o.set("not", g.negate.into());
    let mut arr = Value::new_array();
    for c in &g.children {
        arr.push(node_to_json(c));
    }
    o.set("children", arr);
    o
}

fn node_from_json(v: &Value, depth: usize) -> Option<Node> {
    if depth > 8 {
        return None;
    }
    if v["t"].as_str() == Some("group") {
        return group_from_json(v, depth).map(Node::Group);
    }
    let field = FIELDS.iter().find(|(_, n)| Some(*n) == v["field"].as_str())?.0;
    let op_s = v["op"].as_str()?;
    let op = if op_s == "is" { Op::Is } else { OPS.iter().find(|(_, n)| *n == op_s)?.0 };
    Some(Node::Leaf(Leaf {
        field,
        op,
        value: String::from(v["value"].as_str().unwrap_or("")),
        arg: String::from(v["arg"].as_str().unwrap_or("")),
        negate: v["not"].as_bool().unwrap_or(false),
    }))
}

fn group_from_json(v: &Value, depth: usize) -> Option<Group> {
    let mut g = Group::new(if v["logic"].as_str() == Some("or") { Logic::Or } else { Logic::And });
    g.negate = v["not"].as_bool().unwrap_or(false);
    if let Some(arr) = v["children"].as_array() {
        for c in arr {
            if let Some(n) = node_from_json(c, depth + 1) {
                g.children.push(n);
            }
        }
    }
    Some(g)
}

pub(crate) fn action_to_json(a: &Action) -> Value {
    let mut ao = Value::new_object();
    match a {
        Action::MoveTo(f) => {
            ao.set("t", "move".into());
            ao.set("folder", f.as_str().into());
        }
        Action::CopyTo(f) => {
            ao.set("t", "copy".into());
            ao.set("folder", f.as_str().into());
        }
        Action::CopyToAccount(acc, f) => {
            ao.set("t", "copy".into());
            ao.set("folder", f.as_str().into());
            ao.set("account", acc.as_str().into());
        }
        Action::MoveToAccount(acc, f) => {
            ao.set("t", "move".into());
            ao.set("folder", f.as_str().into());
            ao.set("account", acc.as_str().into());
        }
        Action::MarkRead => ao.set("t", "read".into()),
        Action::Star => ao.set("t", "star".into()),
        Action::Trash => ao.set("t", "trash".into()),
        Action::Tag(c) => {
            ao.set("t", "tag".into());
            ao.set("value", c.as_str().into());
        }
        Action::Redirect(a) => {
            ao.set("t", "redirect".into());
            ao.set("value", a.as_str().into());
        }
    }
    ao
}

pub(crate) fn action_from_json(a: &Value) -> Option<Action> {
    let folder = || String::from(a["folder"].as_str().unwrap_or(""));
    let acc = a["account"].as_str().filter(|s| !s.is_empty());
    Some(match a["t"].as_str()? {
        "copy" => match acc {
            Some(acc) => Action::CopyToAccount(String::from(acc), folder()),
            None => Action::CopyTo(folder()),
        },
        "move" => match acc {
            Some(acc) => Action::MoveToAccount(String::from(acc), folder()),
            None => Action::MoveTo(folder()),
        },
        "read" => Action::MarkRead,
        "star" => Action::Star,
        "trash" => Action::Trash,
        "tag" => Action::Tag(String::from(a["value"].as_str().unwrap_or(""))),
        "redirect" => Action::Redirect(String::from(a["value"].as_str().unwrap_or(""))),
        _ => return None,
    })
}

pub(crate) fn to_json(rules: &[Rule]) -> String {
    let mut arr = Value::new_array();
    for r in rules {
        let mut o = Value::new_object();
        o.set("name", r.name.as_str().into());
        o.set("enabled", r.enabled.into());
        o.set("account", r.account.as_str().into());
        o.set("folder", r.folder.as_str().into());
        o.set("stop", r.stop.into());
        o.set("create_folders", r.create_folders.into());
        o.set("after_previous", r.after_previous.into());
        o.set("cond", group_to_json(&r.cond));
        let mut acts = Value::new_array();
        for a in &r.actions {
            acts.push(action_to_json(a));
        }
        o.set("actions", acts);
        arr.push(o);
    }
    let mut root = Value::new_object();
    root.set("rules", arr);
    root.to_json_string_pretty()
}

pub(crate) fn from_json(text: &str) -> Vec<Rule> {
    let mut out = Vec::new();
    let Ok(root) = Value::parse(text) else { return out };
    let Some(arr) = root["rules"].as_array() else { return out };
    for v in arr {
        let mut r = Rule::new(v["name"].as_str().unwrap_or(""));
        r.enabled = v["enabled"].as_bool().unwrap_or(true);
        r.account = String::from(v["account"].as_str().unwrap_or(""));
        r.folder = String::from(v["folder"].as_str().unwrap_or(""));
        r.stop = v["stop"].as_bool().unwrap_or(false);
        r.create_folders = v["create_folders"].as_bool().unwrap_or(false);
        r.after_previous = v["after_previous"].as_bool().unwrap_or(false);
        if let Some(g) = group_from_json(&v["cond"], 0) {
            r.cond = g;
        }
        if let Some(acts) = v["actions"].as_array() {
            r.actions.extend(acts.iter().filter_map(action_from_json));
        }
        out.push(r);
    }
    out
}

pub(crate) fn load(base_dir: &str) -> Vec<Rule> {
    match anyos_std::fs::read_to_string(&path(base_dir)) {
        Ok(t) => from_json(&t),
        Err(_) => Vec::new(),
    }
}

pub(crate) fn save(base_dir: &str, rules: &[Rule]) -> bool {
    anyos_std::fs::write_bytes(&path(base_dir), to_json(rules).as_bytes()).is_ok()
}
