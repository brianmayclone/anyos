// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Mail filter engine: condition trees with AND/OR groups, wildcards, regular
//! expressions and "in list" matching. Pure logic (no I/O) so it can be tested
//! on the host.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Longest text a pattern is matched against (bounds regex backtracking).
const MAX_TEXT: usize = 8192;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field {
    From,
    To,
    Cc,
    Subject,
    Body,
    /// Message size in kilobytes.
    Size,
    /// Age of the message in days (use greater/less than).
    Age,
    Attachment,
    /// Number of attachments.
    AttachCount,
    /// Number of To recipients.
    ToCount,
    /// Number of Cc recipients.
    CcCount,
    /// Number of To + Cc recipients.
    RcptCount,
    /// Length of the plain text body in characters.
    TextSize,
    /// Message has an HTML part.
    Html,
    Read,
    Starred,
    Answered,
    /// Any header; the header name is `Leaf::arg`.
    Header,
    /// File names of the attachments.
    AttachName,
    /// MIME types of the attachments.
    AttachType,
    /// Sender is in the address book.
    FromKnown,
}

fn is_numeric(f: Field) -> bool {
    matches!(
        f,
        Field::Size | Field::Age | Field::AttachCount | Field::ToCount | Field::CcCount | Field::RcptCount | Field::TextSize
    )
}

pub(super) fn is_bool(f: Field) -> bool {
    matches!(f, Field::Attachment | Field::Html | Field::Read | Field::Starred | Field::Answered | Field::FromKnown)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Contains,
    Equals,
    StartsWith,
    EndsWith,
    /// Whole text matches a pattern with `*` and `?`.
    Wildcard,
    /// Regular expression found anywhere in the text (ECMAScript syntax).
    Regex,
    /// Equals one entry of a comma-separated list; entries may use `*`/`?`.
    In,
    Greater,
    Less,
    /// Boolean fields: value `yes` or `no`.
    Is,
    /// Header is present (value ignored).
    Exists,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Logic {
    And,
    Or,
}

#[derive(Clone, Debug)]
pub struct Leaf {
    pub field: Field,
    /// Header name for `Field::Header`.
    pub arg: String,
    pub op: Op,
    pub value: String,
    pub negate: bool,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub logic: Logic,
    pub negate: bool,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug)]
pub enum Node {
    Leaf(Leaf),
    Group(Group),
}

impl Group {
    pub fn new(logic: Logic) -> Self {
        Group { logic, negate: false, children: Vec::new() }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    /// Folder of the message's own account.
    MoveTo(String),
    /// Folder of a fixed account (`account id`, `folder`).
    MoveToAccount(String, String),
    /// Copy into a folder of the message's own account (the original stays).
    CopyTo(String),
    /// Copy into a folder of a fixed account.
    CopyToAccount(String, String),
    MarkRead,
    Star,
    Trash,
    /// Colour tag, see `TAGS`.
    Tag(String),
    /// Resend the message to this address.
    Redirect(String),
}

pub const TAGS: [&str; 7] = ["red", "orange", "yellow", "green", "blue", "purple", "gray"];

#[derive(Clone, Debug)]
pub struct Rule {
    pub name: String,
    pub enabled: bool,
    /// Account id; empty applies to all accounts.
    pub account: String,
    /// Folder the rule looks at; empty means INBOX.
    pub folder: String,
    pub cond: Group,
    pub actions: Vec<Action>,
    /// Stop evaluating later rules for a message this rule matched.
    pub stop: bool,
    /// Create a missing target folder instead of failing.
    pub create_folders: bool,
    /// Only run if the previous rule in the list ran without errors.
    pub after_previous: bool,
}

impl Rule {
    pub fn new(name: &str) -> Self {
        Rule {
            name: String::from(name),
            enabled: true,
            account: String::new(),
            folder: String::new(),
            cond: Group::new(Logic::And),
            actions: Vec::new(),
            stop: false,
            create_folders: false,
            after_previous: false,
        }
    }

    pub fn watches(&self, account_id: &str, folder: &str) -> bool {
        self.enabled
            && (self.account.is_empty() || self.account == account_id)
            && folder_matches(&self.folder, folder)
    }

    /// Checks that all actions are well-formed.
    pub fn check_actions(&self) -> Result<(), String> {
        if self.actions.is_empty() {
            return Err(String::from("The rule has no actions."));
        }
        let moves = self
            .actions
            .iter()
            .filter(|a| matches!(a, Action::MoveTo(_) | Action::MoveToAccount(..) | Action::Trash))
            .count();
        if moves > 1 {
            return Err(String::from("A rule can have only one move action."));
        }
        for a in &self.actions {
            match a {
                Action::CopyTo(f) if f.trim().is_empty() => {
                    return Err(String::from("Enter a target folder."))
                }
                Action::CopyToAccount(acc, f) if acc.trim().is_empty() || f.trim().is_empty() => {
                    return Err(String::from("Enter a target folder."))
                }
                Action::MoveTo(f) if f.trim().is_empty() => {
                    return Err(String::from("Enter a target folder."))
                }
                Action::MoveToAccount(acc, f) if acc.trim().is_empty() || f.trim().is_empty() => {
                    return Err(String::from("Enter a target folder."))
                }
                Action::Tag(t) if !TAGS.contains(&t.as_str()) => {
                    return Err(String::from("Unknown tag colour."))
                }
                Action::Redirect(addr) if !valid_address(addr) => {
                    return Err(String::from("The redirect address is invalid."))
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Folders to look at: comma separated names or globs (`*`); empty = INBOX.
/// A glob never matches Drafts, Sent, Trash or Spam; name those explicitly.
pub fn folder_matches(spec: &str, folder: &str) -> bool {
    let spec = if spec.trim().is_empty() { "INBOX" } else { spec };
    let f = folder.to_lowercase();
    let system = matches!(f.as_str(), "drafts" | "sent" | "trash" | "spam" | "junk");
    split_list(spec).iter().any(|p| {
        if p.contains(['*', '?']) {
            !system && glob(p, &f)
        } else {
            *p == f
        }
    })
}

/// One plain address, no display name, no control or list characters.
pub fn valid_address(a: &str) -> bool {
    let a = a.trim();
    let Some(at) = a.find('@') else { return false };
    at > 0
        && at + 1 < a.len()
        && a[at + 1..].contains('.')
        && !a[at + 1..].contains('@')
        && !a.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';' | '"'))
}

/// Header lines of a raw message as (lowercase name, raw value), unfolded.
pub fn parse_headers(raw: &[u8]) -> Vec<(String, String)> {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n"))
        .unwrap_or(raw.len());
    let text = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(last) = out.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some(c) = line.find(':') {
            out.push((line[..c].trim().to_lowercase(), String::from(line[c + 1..].trim())));
        }
    }
    out
}

/// What a rule may look at for one message.
#[derive(Default, Clone)]
pub struct Facts {
    pub from_name: String,
    pub from_addr: String,
    /// (display name, address) pairs.
    pub to: Vec<(String, String)>,
    pub cc: Vec<(String, String)>,
    pub subject: String,
    pub body: String,
    pub size: u64,
    pub has_attachment: bool,
    /// Age in whole days; `None` if the date is unknown.
    pub age_days: Option<u64>,
    pub read: bool,
    pub starred: bool,
    pub answered: bool,
    // The following need the full message; `None` while it is not loaded.
    pub attach_count: Option<u64>,
    pub cc_count: Option<u64>,
    pub text_len: Option<u64>,
    pub html: Option<bool>,
    /// Unfolded, decoded headers (lowercase name, value); `None` if not loaded.
    pub headers: Option<Vec<(String, String)>>,
    pub attach_names: Option<Vec<String>>,
    pub attach_types: Option<Vec<String>>,
    pub from_known: bool,
}

enum Pat {
    Exists,
    Text(String),
    List(Vec<String>),
    Glob(String),
    Re(libjs::regexp::Regex),
    Num(u64),
    Bool(bool),
}

enum CNode {
    Leaf { field: Field, arg: String, op: Op, negate: bool, pat: Pat },
    Group { logic: Logic, negate: bool, children: Vec<CNode> },
}

/// A validated condition tree with compiled patterns.
pub struct Compiled {
    root: Box<CNode>,
    body: bool,
}

pub fn compile(group: &Group) -> Result<Compiled, String> {
    if group.children.is_empty() {
        return Err(String::from("The rule has no conditions."));
    }
    let mut body = false;
    let root = compile_group(group, &mut body, 0)?;
    Ok(Compiled { root: Box::new(root), body })
}

fn compile_group(g: &Group, body: &mut bool, depth: usize) -> Result<CNode, String> {
    if depth > 8 {
        return Err(String::from("Groups are nested too deeply."));
    }
    let mut children = Vec::new();
    for child in &g.children {
        children.push(match child {
            Node::Group(inner) => compile_group(inner, body, depth + 1)?,
            Node::Leaf(l) => {
                if matches!(
                    l.field,
                    Field::Body | Field::Cc | Field::AttachCount | Field::CcCount | Field::RcptCount | Field::TextSize | Field::Html
                        | Field::Header | Field::AttachName | Field::AttachType
                ) {
                    *body = true;
                }
                compile_leaf(l)?
            }
        });
    }
    Ok(CNode::Group { logic: g.logic, negate: g.negate, children })
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(|c| matches!(c, ',' | ';' | '\n'))
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn compile_leaf(l: &Leaf) -> Result<CNode, String> {
    let value = l.value.trim();
    let bad_op = || Err(String::from("This operator does not fit the chosen field."));
    let pat = if l.field == Field::Header {
        let name = l.arg.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(String::from("Enter a valid header name."));
        }
        if l.op == Op::Exists {
            Pat::Exists
        } else {
            compile_text(l.op, value)?
        }
    } else if is_numeric(l.field) {
        if !matches!(l.op, Op::Greater | Op::Less | Op::Equals) {
            return bad_op();
        }
        Pat::Num(value.parse::<u64>().map_err(|_| format!("'{}' is not a number.", value))?)
    } else if is_bool(l.field) {
        if l.op != Op::Is {
            return bad_op();
        }
        match value.to_lowercase().as_str() {
            "yes" | "true" | "1" | "ja" | "jo" | "oui" | "sì" | "si" => Pat::Bool(true),
            "no" | "false" | "0" | "nein" | "nei" | "non" => Pat::Bool(false),
            _ => return Err(String::from("Use yes or no for this field.")),
        }
    } else {
        compile_text(l.op, value)?
    };
    Ok(CNode::Leaf { field: l.field, arg: l.arg.trim().to_lowercase(), op: l.op, negate: l.negate, pat })
}

fn compile_text(op: Op, value: &str) -> Result<Pat, String> {
    let pat = match op {
        Op::Greater | Op::Less | Op::Is | Op::Exists => {
            return Err(String::from("This operator does not fit the chosen field."))
        }
        Op::In => {
            let list = split_list(value);
            if list.is_empty() {
                return Err(String::from("The list is empty."));
            }
            Pat::List(list)
        }
        Op::Wildcard => Pat::Glob(value.to_lowercase()),
        Op::Regex => {
            check_balanced(value)?;
            let re = libjs::regexp::Regex::new(value, "i")
                .map_err(|e| format!("Invalid regular expression: {}", e))?;
            Pat::Re(re)
        }
        _ => Pat::Text(value.to_lowercase()),
    };
    if let Pat::Text(t) = &pat {
        if t.is_empty() {
            return Err(String::from("A condition has an empty value."));
        }
    }
    Ok(pat)
}

impl Compiled {
    /// True if the rule needs the full message (body or Cc), not just the index entry.
    pub fn needs_message(&self) -> bool {
        self.body
    }

    pub fn matches(&self, facts: &Facts) -> bool {
        eval(&self.root, facts)
    }
}

fn eval(node: &CNode, f: &Facts) -> bool {
    match node {
        CNode::Group { logic, negate, children } => {
            let r = !children.is_empty()
                && match logic {
                    Logic::And => children.iter().all(|c| eval(c, f)),
                    Logic::Or => children.iter().any(|c| eval(c, f)),
                };
            r != *negate
        }
        // Unknown data (e.g. message not loaded) never matches, negated or not.
        CNode::Leaf { field, arg, op, negate, pat } => match eval_leaf(*field, arg, *op, pat, f) {
            Some(r) => r != *negate,
            None => false,
        },
    }
}

/// (lowercase text for plain operators, original text for regex); `None` = unknown.
fn texts(field: Field, arg: &str, f: &Facts) -> Option<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |s: String| out.push((s.to_lowercase(), s));
    let person = |name: &str, addr: &str, push: &mut dyn FnMut(String)| {
        push(String::from(addr));
        if !name.is_empty() {
            push(String::from(name));
            push(format!("{} <{}>", name, addr));
        }
    };
    match field {
        Field::From => person(&f.from_name, &f.from_addr, &mut push),
        Field::To => f.to.iter().for_each(|(n, a)| person(n, a, &mut push)),
        Field::Cc => f.cc.iter().for_each(|(n, a)| person(n, a, &mut push)),
        Field::Subject => push(f.subject.clone()),
        Field::Body => push(f.body.chars().take(MAX_TEXT).collect()),
        Field::Header => {
            for (n, v) in f.headers.as_ref()? {
                if n == arg {
                    push(v.chars().take(MAX_TEXT).collect());
                }
            }
        }
        Field::AttachName => f.attach_names.as_ref()?.iter().for_each(|s| push(s.clone())),
        Field::AttachType => f.attach_types.as_ref()?.iter().for_each(|s| push(s.clone())),
        _ => {}
    }
    Some(out)
}

fn eval_leaf(field: Field, arg: &str, op: Op, pat: &Pat, f: &Facts) -> Option<bool> {
    match pat {
        Pat::Num(n) => {
            let (v, n) = match field {
                Field::Size if op == Op::Equals => (Some(f.size / 1024), *n),
                Field::Size => (Some(f.size), n.saturating_mul(1024)),
                Field::Age => (f.age_days, *n),
                Field::AttachCount => (f.attach_count, *n),
                Field::ToCount => (Some(f.to.len() as u64), *n),
                Field::CcCount => (f.cc_count, *n),
                Field::RcptCount => (f.cc_count.map(|c| c + f.to.len() as u64), *n),
                Field::TextSize => (f.text_len, *n),
                _ => (None, *n),
            };
            return v.map(|v| match op {
                Op::Greater => v > n,
                Op::Less => v < n,
                _ => v == n,
            });
        }
        Pat::Bool(want) => {
            let v = match field {
                Field::Attachment => Some(f.has_attachment),
                Field::Html => f.html,
                Field::Read => Some(f.read),
                Field::Starred => Some(f.starred),
                Field::Answered => Some(f.answered),
                Field::FromKnown => Some(f.from_known),
                _ => None,
            };
            return v.map(|v| v == *want);
        }
        Pat::Exists => {
            return Some(f.headers.as_ref()?.iter().any(|(n, _)| n == arg));
        }
        _ => {}
    }
    let cands = texts(field, arg, f)?;
    Some(match pat {
        Pat::Text(p) => cands.iter().any(|(c, _)| match op {
            Op::Equals => c == p,
            Op::StartsWith => c.starts_with(p.as_str()),
            Op::EndsWith => c.ends_with(p.as_str()),
            _ => c.contains(p.as_str()),
        }),
        Pat::Glob(p) => cands.iter().any(|(c, _)| glob(p, c)),
        Pat::List(items) => cands.iter().any(|(c, _)| items.iter().any(|i| list_item_matches(i, c))),
        Pat::Re(re) => cands.iter().any(|(_, o)| re.test(o, 0)),
        _ => false,
    })
}

/// The regex parser is lenient; reject unbalanced groups and classes up front.
fn check_balanced(p: &str) -> Result<(), String> {
    let (mut depth, mut class, mut esc) = (0i32, false, false);
    for c in p.chars() {
        if esc {
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if class {
            class = c != ']';
        } else if c == '[' {
            class = true;
        } else if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth < 0 {
                return Err(String::from("Invalid regular expression: unmatched ')'."));
            }
        }
    }
    if depth != 0 || class || esc {
        return Err(String::from("Invalid regular expression: unclosed group or class."));
    }
    Ok(())
}

/// One list entry against one lowercase candidate. Entries with `*`/`?` are
/// wildcards; plain entries match the whole text, or a whole domain when the
/// entry contains no `@` (so `shop.de` matches `news@shop.de`).
fn list_item_matches(item: &str, cand: &str) -> bool {
    if item.contains(['*', '?']) {
        return glob(item, cand);
    }
    cand == item || (!item.contains('@') && cand.ends_with(&format!("@{}", item)))
}

/// Case-sensitive glob over chars: `*` any run, `?` one char.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) && p[pi] != '*' {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn day_number(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y = s.get(0..4)?.parse::<i64>().ok()?;
    let m = s.get(5..7)?.parse::<i64>().ok()?;
    let d = s.get(8..10)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 1970 {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

/// Whole days from `date` to `now` (both `YYYY-MM-DD ...`); 0 for future dates.
pub fn age_in_days(date: &str, now: &str) -> Option<u64> {
    let diff = day_number(now)? - day_number(date)?;
    Some(if diff < 0 { 0 } else { diff as u64 })
}

/// Actions, names of the rules they come from, and whether any of those rules
/// may create missing target folders, for a message:
/// all matching rules in order, honouring `stop`.
pub fn actions_for(rules: &[(&Rule, &Compiled)], facts: &Facts) -> (Vec<Action>, Vec<String>, bool) {
    let mut out: Vec<Action> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut create = false;
    for (rule, compiled) in rules {
        if compiled.matches(facts) {
            names.push(rule.name.clone());
            create |= rule.create_folders;
            for a in &rule.actions {
                if !out.contains(a) {
                    out.push(a.clone());
                }
            }
            if rule.stop {
                break;
            }
        }
    }
    (out, names, create)
}
