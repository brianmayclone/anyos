// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Filter management dialog: rule list, condition tree (AND/OR groups) and actions.

use alloc::rc::Rc;
use anyos_std::{format, String, Vec};
use core::cell::RefCell;
use libanyui_client as anyui;
use libanyui_client::Widget;

use super::engine::*;
use super::quick::Quick;

pub(super) const FIELDS: [Field; 21] = [
    Field::From,
    Field::To,
    Field::Cc,
    Field::Subject,
    Field::Body,
    Field::Size,
    Field::Age,
    Field::Attachment,
    Field::AttachCount,
    Field::ToCount,
    Field::CcCount,
    Field::RcptCount,
    Field::TextSize,
    Field::Html,
    Field::Read,
    Field::Starred,
    Field::Answered,
    Field::Header,
    Field::AttachName,
    Field::AttachType,
    Field::FromKnown,
];
pub(super) const OPS: [Op; 11] = [
    Op::Contains,
    Op::Equals,
    Op::StartsWith,
    Op::EndsWith,
    Op::Wildcard,
    Op::Regex,
    Op::In,
    Op::Greater,
    Op::Less,
    Op::Is,
    Op::Exists,
];

pub(super) fn field_label(f: Field) -> &'static str {
    let t = anyos_std::i18n::t;
    match f {
        Field::From => t("From"),
        Field::To => t("To"),
        Field::Cc => t("Cc"),
        Field::Subject => t("Subject"),
        Field::Body => t("Body"),
        Field::Size => t("Size (KB)"),
        Field::Age => t("Age (days)"),
        Field::Attachment => t("Attachment"),
        Field::AttachCount => t("Attachments (count)"),
        Field::ToCount => t("Recipients (To)"),
        Field::CcCount => t("Recipients (Cc)"),
        Field::RcptCount => t("Recipients (all)"),
        Field::TextSize => t("Text size (chars)"),
        Field::Html => t("HTML mail"),
        Field::Read => t("Read"),
        Field::Starred => t("Starred"),
        Field::Answered => t("Answered"),
        Field::Header => t("Header"),
        Field::AttachName => t("Attachment name"),
        Field::AttachType => t("Attachment type"),
        Field::FromKnown => t("Sender in address book"),
    }
}

pub(super) fn op_label(o: Op) -> &'static str {
    let t = anyos_std::i18n::t;
    match o {
        Op::Contains => t("contains"),
        Op::Equals => t("equals"),
        Op::StartsWith => t("starts with"),
        Op::EndsWith => t("ends with"),
        Op::Wildcard => t("matches wildcard"),
        Op::Regex => t("matches regex"),
        Op::In => t("is in list"),
        Op::Greater => t("greater than / older than"),
        Op::Less => t("less than / newer than"),
        Op::Is => t("is"),
        Op::Exists => t("exists"),
    }
}

pub(super) fn join_items<T: Copy>(items: &[T], label: fn(T) -> &'static str) -> String {
    let mut s = String::new();
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        s.push_str(label(*it));
    }
    s
}

fn action_label(a: &Action) -> String {
    super::apply::action_text(a)
}

fn logic_label(l: Logic) -> &'static str {
    if l == Logic::And { anyos_std::i18n::t("AND") } else { anyos_std::i18n::t("OR") }
}

/// The value as shown. Rules keep "yes" and "no" in every language.
fn value_label(l: &Leaf) -> &str {
    let yes_no = is_bool(l.field);
    match l.value.as_str() {
        "yes" if yes_no => anyos_std::i18n::t("yes"),
        "no" if yes_no => anyos_std::i18n::t("no"),
        other => other,
    }
}

fn node_label(n: &Node, root: bool) -> String {
    let not = anyos_std::i18n::t("NOT");
    match n {
        Node::Group(g) => format!(
            "{}[{}]{}",
            if g.negate { format!("{} ", not) } else { String::new() },
            logic_label(g.logic),
            if root { "" } else { "" }
        ),
        Node::Leaf(l) => format!(
            "{}{}{} {} \"{}\"",
            if l.negate { format!("{} ", not) } else { String::new() },
            field_label(l.field),
            if l.field == Field::Header { format!(" [{}]", l.arg) } else { String::new() },
            op_label(l.op),
            value_label(l)
        ),
    }
}

struct Dlg {
    rules: Vec<Rule>,
    cur: Option<usize>,
    /// Tree node id -> path from the root group (empty = root).
    nodes: Vec<(u32, Vec<usize>)>,
    sel: Vec<usize>,
    quick: Quick,
}

fn group_at<'a>(root: &'a mut Group, path: &[usize]) -> Option<&'a mut Group> {
    let mut g = root;
    for &i in path {
        match g.children.get_mut(i)? {
            Node::Group(inner) => g = inner,
            Node::Leaf(_) => return None,
        }
    }
    Some(g)
}

fn node_at<'a>(root: &'a mut Group, path: &[usize]) -> Option<&'a mut Node> {
    let (last, parent) = path.split_last()?;
    group_at(root, parent)?.children.get_mut(*last)
}

#[derive(Clone, Copy)]
pub(super) struct Ui {
    pub list: anyui::ListBox,
    pub name: anyui::TextField,
    pub folder: anyui::TextField,
    pub account: anyui::ComboBox,
    pub enabled: anyui::Toggle,
    pub stop: anyui::Toggle,
    pub create: anyui::Toggle,
    pub after: anyui::Toggle,
    pub tree: anyui::TreeView,
    pub logic: anyui::ComboBox,
    pub field: anyui::ComboBox,
    pub op: anyui::ComboBox,
    pub value: anyui::TextField,
    pub arg: anyui::TextField,
    pub not: anyui::Checkbox,
    pub actions: anyui::ListBox,
    pub act_kind: anyui::ComboBox,
    pub act_folder: anyui::TextField,
    pub act_account: anyui::ComboBox,
    pub msg: anyui::Label,
    pub q_conds: anyui::ListBox,
    pub q_acts: anyui::ListBox,
    pub q_edit: anyui::Toggle,
}

fn text(f: &anyui::TextField) -> String {
    crate::get_field_text(f)
}

fn rules_items(d: &Dlg) -> String {
    let mut s = String::new();
    for (i, r) in d.rules.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        if !r.enabled {
            s.push_str("(off) ");
        }
        s.push_str(if r.name.is_empty() { anyos_std::i18n::t("(unnamed)") } else { &r.name });
    }
    s
}

fn refresh_list(ui: &Ui, d: &Dlg) {
    ui.list.set_items(&rules_items(d));
    if let Some(c) = d.cur {
        ui.list.set_selected_index(c as u32);
    }
}

fn refresh_actions(ui: &Ui, d: &Dlg) {
    let mut s = String::new();
    if let Some(r) = d.cur.and_then(|c| d.rules.get(c)) {
        for (i, a) in r.actions.iter().enumerate() {
            if i > 0 {
                s.push('|');
            }
            s.push_str(&action_label(a));
        }
    }
    ui.actions.set_items(&s);
}

/// Short label of a quick-add condition.
fn quick_cond_label(l: &Leaf) -> String {
    let t = anyos_std::i18n::t;
    if l.field == Field::Age && l.op == Op::Greater && !l.negate {
        return format!("{} {} {}", t("Older than"), l.value, t("days"));
    }
    node_label(&Node::Leaf(l.clone()), false)
}

fn refresh_quick(ui: &Ui, d: &Dlg) {
    let star = |fav: bool| if fav { "\u{2605} " } else { "    " };
    let mut c = String::new();
    for (i, e) in d.quick.conds.iter().enumerate() {
        if i > 0 {
            c.push('|');
        }
        c.push_str(star(e.fav));
        c.push_str(&quick_cond_label(&e.item));
    }
    ui.q_conds.set_items(&c);
    let mut a = String::new();
    for (i, e) in d.quick.acts.iter().enumerate() {
        if i > 0 {
            a.push('|');
        }
        a.push_str(star(e.fav));
        a.push_str(&action_label(&e.item));
    }
    ui.q_acts.set_items(&a);
}

fn add_tree(ui: &Ui, d: &mut Dlg, parent: Option<u32>, g: &Group, path: &mut Vec<usize>, root: bool) {
    let label = node_label(&Node::Group(g.clone_shallow()), root);
    let id = match parent {
        Some(p) => ui.tree.add_child(p, &label),
        None => ui.tree.add_root(&label),
    };
    d.nodes.push((id, path.clone()));
    for (i, c) in g.children.iter().enumerate() {
        path.push(i);
        match c {
            Node::Group(inner) => add_tree(ui, d, Some(id), inner, path, false),
            Node::Leaf(_) => {
                let cid = ui.tree.add_child(id, &node_label(c, false));
                d.nodes.push((cid, path.clone()));
            }
        }
        path.pop();
    }
    ui.tree.set_expanded(id, true);
}

impl Group {
    fn clone_shallow(&self) -> Group {
        Group { logic: self.logic, negate: self.negate, children: Vec::new() }
    }
}

fn refresh_tree(ui: &Ui, d: &mut Dlg) {
    ui.tree.clear();
    d.nodes.clear();
    let Some(r) = d.cur.and_then(|c| d.rules.get(c)).cloned() else { return };
    let mut path = Vec::new();
    add_tree(ui, d, None, &r.cond, &mut path, true);
    if let Some((id, _)) = d.nodes.iter().find(|(_, p)| *p == d.sel) {
        ui.tree.set_selected(*id);
    }
}

/// Fill the node editor from the selected node.
fn load_node(ui: &Ui, d: &mut Dlg) {
    let sel = d.sel.clone();
    let Some(rule) = d.cur.and_then(|c| d.rules.get_mut(c)) else { return };
    let is_group = sel.is_empty() || matches!(node_at(&mut rule.cond, &sel), Some(Node::Group(_)));
    ui.logic.set_visible(is_group);
    ui.field.set_visible(!is_group);
    ui.op.set_visible(!is_group);
    ui.value.set_visible(!is_group);
    ui.arg.set_visible(false);
    if is_group {
        let g = group_at(&mut rule.cond, &sel).map(|g| (g.logic, g.negate));
        if let Some((logic, neg)) = g {
            ui.logic.set_selected_index(Some(if logic == Logic::And { 0 } else { 1 }));
            ui.not.set_state(neg as u32);
        }
    } else if let Some(Node::Leaf(l)) = node_at(&mut rule.cond, &sel) {
        ui.field.set_selected_index(FIELDS.iter().position(|f| *f == l.field).map(|i| i as u32));
        ui.op.set_selected_index(OPS.iter().position(|o| *o == l.op).map(|i| i as u32));
        ui.value.set_text(value_label(l));
        ui.arg.set_text(&l.arg);
        ui.arg.set_visible(l.field == Field::Header);
        ui.not.set_state(l.negate as u32);
    }
}

/// Write the node editor back into the selected node.
fn store_node(ui: &Ui, d: &mut Dlg) {
    let sel = d.sel.clone();
    let Some(rule) = d.cur.and_then(|c| d.rules.get_mut(c)) else { return };
    let negate = ui.not.get_state() != 0;
    let is_group = sel.is_empty() || matches!(node_at(&mut rule.cond, &sel), Some(Node::Group(_)));
    if is_group {
        if let Some(g) = group_at(&mut rule.cond, &sel) {
            g.logic = if ui.logic.selected_index() == Some(1) { Logic::Or } else { Logic::And };
            g.negate = negate;
        }
    } else if let Some(Node::Leaf(l)) = node_at(&mut rule.cond, &sel) {
        if let Some(i) = ui.field.selected_index() {
            l.field = FIELDS[(i as usize).min(FIELDS.len() - 1)];
        }
        if let Some(i) = ui.op.selected_index() {
            l.op = OPS[(i as usize).min(OPS.len() - 1)];
        }
        l.value = String::from(text(&ui.value).trim());
        if is_bool(l.field) {
            if let Some(word) = ["yes", "no"].into_iter().find(|w| l.value.eq_ignore_ascii_case(anyos_std::i18n::t(w))) {
                l.value = String::from(word);
            }
        }
        l.arg = String::from(text(&ui.arg).trim());
        l.negate = negate;
    }
}

/// Fill the rule form (name, folder, ...) from the current rule.
fn load_rule(ui: &Ui, d: &mut Dlg) {
    d.sel = Vec::new();
    let Some(r) = d.cur.and_then(|c| d.rules.get(c)) else {
        ui.name.set_text("");
        ui.folder.set_text("");
        refresh_tree(ui, d);
        refresh_actions(ui, d);
        return;
    };
    ui.name.set_text(&r.name);
    ui.folder.set_text(&r.folder);
    ui.enabled.set_state(r.enabled as u32);
    ui.stop.set_state(r.stop as u32);
    ui.create.set_state(r.create_folders as u32);
    ui.after.set_state(r.after_previous as u32);
    let accounts = &crate::app().config.accounts;
    let idx = if r.account.is_empty() {
        0
    } else {
        accounts.iter().position(|a| a.id == r.account).map(|i| i as u32 + 1).unwrap_or(0)
    };
    ui.account.set_selected_index(Some(idx));
    refresh_tree(ui, d);
    refresh_actions(ui, d);
    load_node(ui, d);
}

/// Store the rule form back into the current rule.
fn store_rule(ui: &Ui, d: &mut Dlg) {
    store_node(ui, d);
    let accounts = &crate::app().config.accounts;
    let acc = match ui.account.selected_index() {
        Some(i) if i > 0 => accounts.get(i as usize - 1).map(|a| a.id.clone()).unwrap_or_default(),
        _ => String::new(),
    };
    let Some(r) = d.cur.and_then(|c| d.rules.get_mut(c)) else { return };
    r.name = String::from(text(&ui.name).trim());
    r.folder = String::from(text(&ui.folder).trim());
    r.enabled = ui.enabled.get_state() != 0;
    r.stop = ui.stop.get_state() != 0;
    r.create_folders = ui.create.get_state() != 0;
    r.after_previous = ui.after.get_state() != 0;
    r.account = acc;
}

pub(crate) fn open() {
    open_with(None);
}

/// Opens the dialog; a `prefill` rule is added and selected.
pub(crate) fn open_with(prefill: Option<Rule>) {
    let t = anyos_std::i18n::t;
    let win = anyui::Window::new(t("Filters"), -1, -1, 900, 680);
    win.set_color(crate::tc().window_bg);
    win.set_modal(&crate::app().win);
    win.set_min_size(760, 400);
    let (ui, press) = super::layout::build(&win);
    let d = Rc::new(RefCell::new(Dlg {
        rules: super::store::load(&crate::app().base_dir),
        cur: None,
        nodes: Vec::new(),
        sel: Vec::new(),
        quick: Quick::load(&crate::app().base_dir),
    }));
    {
        let mut dd = d.borrow_mut();
        if let Some(r) = prefill {
            dd.rules.push(r);
        }
        if !dd.rules.is_empty() {
            dd.cur = Some(dd.rules.len() - 1);
        }
        refresh_list(&ui, &dd);
        refresh_quick(&ui, &dd);
        load_rule(&ui, &mut dd);
    }

    {
        let d = d.clone();
        ui.list.on_selection_changed(move |e| {
            let mut dd = d.borrow_mut();
            if Some(e.index as usize) == dd.cur || e.index as usize >= dd.rules.len() {
                return;
            }
            store_rule(&ui, &mut dd);
            dd.cur = Some(e.index as usize);
            load_rule(&ui, &mut dd);
        });
    }
    {
        let d = d.clone();
        press.new.on_click(move |_| {
            let mut dd = d.borrow_mut();
            store_rule(&ui, &mut dd);
            let mut r = Rule::new(t("New rule"));
            r.actions.push(Action::MarkRead);
            dd.rules.push(r);
            dd.cur = Some(dd.rules.len() - 1);
            refresh_list(&ui, &dd);
            load_rule(&ui, &mut dd);
        });
    }
    {
        let d = d.clone();
        press.delete.on_click(move |_| {
            let mut dd = d.borrow_mut();
            if let Some(c) = dd.cur {
                dd.rules.remove(c);
                dd.cur = if dd.rules.is_empty() { None } else { Some(c.min(dd.rules.len() - 1)) };
                refresh_list(&ui, &dd);
                load_rule(&ui, &mut dd);
            }
        });
    }
    {
        let d = d.clone();
        ui.tree.on_selection_changed(move |e| {
            let Ok(mut dd) = d.try_borrow_mut() else { return };
            let Some(path) = dd.nodes.iter().find(|(id, _)| *id == e.index).map(|(_, p)| p.clone()) else { return };
            if path == dd.sel {
                return;
            }
            store_node(&ui, &mut dd);
            refresh_tree_labels(&ui, &mut dd);
            dd.sel = path;
            load_node(&ui, &mut dd);
        });
    }
    {
        let d = d.clone();
        press.apply.on_click(move |_| {
            let mut dd = d.borrow_mut();
            store_node(&ui, &mut dd);
            let keep = dd.sel.clone();
            refresh_tree(&ui, &mut dd);
            dd.sel = keep;
            load_node(&ui, &mut dd);
            refresh_list(&ui, &dd);
        });
    }
    {
        let d = d.clone();
        press.condition.on_click(move |_| add_child(&ui, &d, false));
    }
    {
        let d = d.clone();
        press.group.on_click(move |_| add_child(&ui, &d, true));
    }
    {
        let d = d.clone();
        press.remove.on_click(move |_| {
            let mut dd = d.borrow_mut();
            let sel = dd.sel.clone();
            let Some((last, parent)) = sel.split_last() else {
                ui.msg.set_text(t("The root group cannot be removed."));
                return;
            };
            if let Some(rule) = dd.cur.and_then(|c| dd.rules.get_mut(c)) {
                if let Some(g) = group_at(&mut rule.cond, parent) {
                    if *last < g.children.len() {
                        g.children.remove(*last);
                    }
                }
            }
            dd.sel = Vec::new();
            refresh_tree(&ui, &mut dd);
            load_node(&ui, &mut dd);
        });
    }
    {
        let d = d.clone();
        press.add_action.on_click(move |_| {
            let mut dd = d.borrow_mut();
            let action = match ui.act_kind.selected_index() {
                Some(1) => Action::MarkRead,
                Some(2) => Action::Star,
                Some(3) => Action::Trash,
                Some(4) => {
                    let c = text(&ui.act_folder).trim().to_lowercase();
                    if !TAGS.contains(&c.as_str()) {
                        ui.msg.set_text(&format!("{}: {}", t("Tag colours"), TAGS.join(", ")));
                        return;
                    }
                    Action::Tag(c)
                }
                Some(6) => {
                    let f = text(&ui.act_folder);
                    let f = f.trim();
                    if f.is_empty() {
                        ui.msg.set_text(t("Enter a target folder."));
                        return;
                    }
                    match ui.act_account.selected_index() {
                        Some(i) if i > 0 => match crate::app().config.accounts.get(i as usize - 1) {
                            Some(acc) => Action::CopyToAccount(acc.id.clone(), String::from(f)),
                            None => return,
                        },
                        _ => Action::CopyTo(String::from(f)),
                    }
                }
                Some(5) => {
                    let addr = String::from(text(&ui.act_folder).trim());
                    if !valid_address(&addr) {
                        ui.msg.set_text(t("The redirect address is invalid."));
                        return;
                    }
                    Action::Redirect(addr)
                }
                _ => {
                    let f = text(&ui.act_folder);
                    let f = f.trim();
                    if f.is_empty() {
                        ui.msg.set_text(t("Enter a target folder."));
                        return;
                    }
                    match ui.act_account.selected_index() {
                        Some(i) if i > 0 => match crate::app().config.accounts.get(i as usize - 1) {
                            Some(acc) => Action::MoveToAccount(acc.id.clone(), String::from(f)),
                            None => return,
                        },
                        _ => Action::MoveTo(String::from(f)),
                    }
                }
            };
            if let Some(r) = dd.cur.and_then(|c| dd.rules.get_mut(c)) {
                if !r.actions.contains(&action) {
                    r.actions.push(action);
                }
            }
            refresh_actions(&ui, &dd);
        });
    }
    {
        let d = d.clone();
        press.remove_action.on_click(move |_| {
            let mut dd = d.borrow_mut();
            let i = ui.actions.selected_index() as usize;
            if let Some(r) = dd.cur.and_then(|c| dd.rules.get_mut(c)) {
                if i < r.actions.len() {
                    r.actions.remove(i);
                }
            }
            refresh_actions(&ui, &dd);
        });
    }
    {
        let d = d.clone();
        ui.field.on_selection_changed(move |e| {
            ui.arg.set_visible(FIELDS.get(e.index as usize) == Some(&Field::Header));
            let _ = &d;
        });
    }
    for (btn, delta) in [(press.up, -1i32), (press.down, 1i32)] {
        let d = d.clone();
        btn.on_click(move |_| {
            let mut dd = d.borrow_mut();
            store_rule(&ui, &mut dd);
            let Some(c) = dd.cur else { return };
            let n = c as i32 + delta;
            if n < 0 || n as usize >= dd.rules.len() {
                return;
            }
            dd.rules.swap(c, n as usize);
            dd.cur = Some(n as usize);
            refresh_list(&ui, &dd);
        });
    }
    {
        let d = d.clone();
        press.duplicate.on_click(move |_| {
            let mut dd = d.borrow_mut();
            store_rule(&ui, &mut dd);
            let Some(c) = dd.cur else { return };
            let mut r = dd.rules[c].clone();
            r.name = format!("{} ({})", r.name, t("copy"));
            dd.rules.insert(c + 1, r);
            dd.cur = Some(c + 1);
            refresh_list(&ui, &dd);
            load_rule(&ui, &mut dd);
        });
    }
    {
        let d = d.clone();
        press.preview.on_click(move |_| {
            let mut dd = d.borrow_mut();
            store_rule(&ui, &mut dd);
            for r in dd.rules.iter().filter(|r| r.enabled) {
                if let Err(e) = compile(&r.cond).map(|_| ()).and(r.check_actions()) {
                    ui.msg.set_text(&format!("{}: {}", r.name, t(&e)));
                    return;
                }
            }
            ui.msg.set_text("");
            let rules = dd.rules.clone();
            drop(dd);
            super::review::open_preview(rules, &win);
        });
    }
    {
        let d = d.clone();
        ui.q_conds.on_selection_changed(move |e| {
            let Ok(mut dd) = d.try_borrow_mut() else { return };
            let i = e.index as usize;
            if i >= dd.quick.conds.len() {
                return;
            }
            if ui.q_edit.get_state() != 0 {
                dd.quick.conds[i].fav = !dd.quick.conds[i].fav;
                dd.quick.sort();
                dd.quick.save(&crate::app().base_dir);
                refresh_quick(&ui, &dd);
                return;
            }
            let leaf = dd.quick.conds[i].item.clone();
            drop(dd);
            add_node(&ui, &d, Node::Leaf(leaf));
        });
    }
    {
        let d = d.clone();
        ui.q_acts.on_selection_changed(move |e| {
            let Ok(mut dd) = d.try_borrow_mut() else { return };
            let i = e.index as usize;
            if i >= dd.quick.acts.len() {
                return;
            }
            if ui.q_edit.get_state() != 0 {
                dd.quick.acts[i].fav = !dd.quick.acts[i].fav;
                dd.quick.sort();
                dd.quick.save(&crate::app().base_dir);
                refresh_quick(&ui, &dd);
                return;
            }
            let action = dd.quick.acts[i].item.clone();
            if let Some(r) = dd.cur.and_then(|c| dd.rules.get_mut(c)) {
                if !r.actions.contains(&action) {
                    r.actions.push(action);
                }
            }
            refresh_actions(&ui, &dd);
        });
    }
    press.log.on_click(move |_| super::review::open_log());
    let save = move |d: &Rc<RefCell<Dlg>>, run: bool, win: anyui::Window| {
        let mut dd = d.borrow_mut();
        store_rule(&ui, &mut dd);
        if dd.rules.first().map(|r| r.after_previous).unwrap_or(false) {
            ui.msg.set_text(t("The first rule cannot depend on a previous rule."));
            return;
        }
        for r in dd.rules.iter() {
            if !r.enabled {
                continue;
            }
            if let Err(e) = r.check_actions() {
                ui.msg.set_text(&format!("{}: {}", r.name, t(&e)));
                return;
            }
            if let Err(e) = compile(&r.cond) {
                ui.msg.set_text(&format!("{}: {}", r.name, t(&e)));
                return;
            }
        }
        if let Some(r) = dd.cur.and_then(|c| dd.rules.get(c)).cloned() {
            dd.quick.record(&r);
            dd.quick.save(&crate::app().base_dir);
        }
        if !super::store::save(&crate::app().base_dir, &dd.rules) {
            ui.msg.set_text(t("Could not save the filters."));
            return;
        }
        drop(dd);
        win.destroy();
        if run {
            crate::run_filters_now();
        }
    };
    {
        let d = d.clone();
        press.save.on_click(move |_| save(&d, false, win));
    }
    {
        let d = d.clone();
        press.run.on_click(move |_| save(&d, true, win));
    }
    press.cancel.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}

/// Keep tree labels in sync after an edit without rebuilding the tree.
fn refresh_tree_labels(ui: &Ui, d: &mut Dlg) {
    let keep = d.sel.clone();
    refresh_tree(ui, d);
    d.sel = keep;
}

fn add_child(ui: &Ui, d: &Rc<RefCell<Dlg>>, group: bool) {
    let node = if group {
        Node::Group(Group::new(Logic::Or))
    } else {
        Node::Leaf(Leaf { field: Field::From, arg: String::new(), op: Op::Contains, value: String::new(), negate: false })
    };
    add_node(ui, d, node);
}

/// Adds `node` to the selected group (or next to the selected condition) and selects it.
fn add_node(ui: &Ui, d: &Rc<RefCell<Dlg>>, node: Node) {
    let mut dd = d.borrow_mut();
    store_node(ui, &mut dd);
    let mut sel = dd.sel.clone();
    let Some(rule) = dd.cur.and_then(|c| dd.rules.get_mut(c)) else { return };
    // A leaf selected: add next to it (into its parent group).
    if !sel.is_empty() && matches!(node_at(&mut rule.cond, &sel), Some(Node::Leaf(_))) {
        sel.pop();
    }
    let Some(g) = group_at(&mut rule.cond, &sel) else { return };
    g.children.push(node);
    let mut new_path = sel;
    new_path.push(g.children.len() - 1);
    dd.sel = new_path;
    refresh_tree(ui, &mut dd);
    load_node(ui, &mut dd);
}
