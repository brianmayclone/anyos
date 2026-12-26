//! Shows who calls the function at the caret, or the family of the type.
use alloc::string::String;
use anyos_std::{
    i18n::{t, tf},
    json::Value,
};

use super::{
    assist, commands,
    language_server::Kind,
    lsp::{
        relatives::{Direction, Relative},
        Position,
    },
    relation_tree::Tree,
};
use crate::app;

/// The place of the view in the side bar. It has no button of its own there.
pub const VIEW: u32 = 9;
/// Marks our questions to the server.
const NAME: &str = "relations";

pub struct Relations {
    pub direction: Direction,
    pub tree: Tree,
    server: Kind,
    /// Late answers to older questions have another number.
    number: u32,
    /// What was asked first, to look from there in the other direction.
    start: Option<(String, Position)>,
    /// The server can also look the other way.
    pub both: bool,
    preparing: bool,
    tried_old: bool,
}

impl Relations {
    pub fn new() -> Self {
        Self {
            direction: Direction::Callers,
            tree: Tree::default(),
            server: Kind::Clangd,
            number: 0,
            start: None,
            both: false,
            preparing: false,
            tried_old: false,
        }
    }
}

/// Looks from the caret.
pub fn show(direction: Direction) {
    let s = app();
    let mut asked = None;
    let known = assist::ask(false, |client, file, at| {
        if client.knows_relatives(direction) {
            asked = Some((String::from(file), at));
        }
        true
    });
    let Some((file, at)) = asked else {
        if known {
            s.status.set_analysis_status(t("Not available for this language"));
        } else {
            assist::no_server();
        }
        return;
    };
    let Some(server) = s.assist.servers.ready(&file) else { return };
    s.relations.server = server.kind;
    s.relations.both = direction.of_types() || server.client.knows_relatives(Direction::Calls);
    s.relations.start = Some((file, at));
    look(direction);
    commands::switch_sidebar_view(VIEW);
}

/// Looks from the same place in this direction.
pub fn look(direction: Direction) {
    let s = app();
    let r = &mut s.relations;
    r.direction = direction;
    r.tree = Tree::default();
    r.number += 1;
    r.preparing = false;
    r.tried_old = false;
    if let Some((file, at)) = r.start.clone() {
        if let Some(server) = s.assist.servers.of(r.server).filter(|x| x.client.is_open(&file)) {
            server.client.prepare_relatives(direction, &file, at, NAME, r.number);
            server.flush();
            r.preparing = true;
            assist::hurry();
        }
    }
    let text = if r.preparing { t("Searching…") } else { t("Nothing found") };
    s.relations_panel.show(&s.relations, text);
}

/// Whether the answer was for this view.
pub fn answered(name: &str, number: u32, node: u32, result: &Result<Value, String>) -> bool {
    if name != NAME {
        return false;
    }
    let s = app();
    let r = &mut s.relations;
    if number != r.number {
        return true;
    }
    let Some(server) = s.assist.servers.of(r.server) else { return true };
    let first = core::mem::take(&mut r.preparing);
    if first && result.is_err() && r.direction.of_types() && !r.tried_old {
        if let Some((file, at)) = &r.start {
            server.client.whole_family(file, *at, NAME, number);
            server.flush();
            r.tried_old = true;
            r.preparing = true;
            return true;
        }
    }
    let list = result.as_ref().map(|v| server.client.relatives(r.direction, v)).unwrap_or_default();
    let failed = result.is_err();
    if first {
        r.tree = Tree::new(list);
    } else {
        r.tree.add(Some(node as usize), list);
    }
    let text = match r.tree.nodes.is_empty() {
        true if r.direction.of_types() => t("Put the cursor on the name of a type"),
        true => t("Put the cursor on the name of a function"),
        false if failed => t("Not available for this language"),
        false => "",
    };
    ask_on();
    s.relations_panel.show(&s.relations, text);
    true
}

/// Asks for whatever was opened.
pub fn ask_on() {
    let s = app();
    let r = &mut s.relations;
    let Some(server) = s.assist.servers.of(r.server) else { return };
    let mut any = false;
    while let Some(index) = r.tree.next_question() {
        server.client.ask_relatives(r.direction, &r.tree.nodes[index].relative, NAME, r.number, index);
        any = true;
    }
    if any {
        server.flush();
        assist::hurry();
    }
}

/// Opens the place of an entry. Of several calls each further click shows the
/// next one.
pub fn open(node: usize, turn: usize) {
    let s = app();
    let Some(entry) = s.relations.tree.nodes.get(node) else { return };
    let Relative { path, at, calls, .. } = &entry.relative;
    if path.starts_with("jdt:") {
        if let Some(server) = s.assist.servers.of(s.relations.server) {
            server.client.library(path, *at);
            server.flush();
            assist::hurry();
        }
        return;
    }
    let place = if calls.is_empty() { *at } else { calls[turn % calls.len()] };
    if calls.len() > 1 {
        s.status.set_analysis_status(&tf("Call {} of {}", &[&(turn % calls.len() + 1), &calls.len()]));
    }
    assist::open_at(&path.clone(), place);
}
