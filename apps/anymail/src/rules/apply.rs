// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Planning (dry run), executing and undoing filter actions.
//! IMAP goes first, the local store follows; nothing local changes if the
//! server refuses.

use anyos_std::{format, String, Vec};

use super::engine::*;
use super::{log, tags};
use crate::mail::message::*;
use crate::storage::account::Account;
use crate::storage::maildir;

/// Redirects per run; a misconfigured rule must not flood a mailbox.
const MAX_REDIRECTS: usize = 20;

#[derive(Default)]
pub(crate) struct Report {
    /// Rules skipped because the previous rule did not run correctly.
    pub(crate) skipped_dependent: Vec<String>,
    pub(crate) checked: usize,
    pub(crate) matched: usize,
    pub(crate) moved: usize,
    pub(crate) flagged: usize,
    pub(crate) tagged: usize,
    pub(crate) redirected: usize,
    pub(crate) copied: usize,
    pub(crate) errors: usize,
    /// First reason worth showing next to the error count.
    pub(crate) first_error: Option<String>,
    pub(crate) skipped_rules: Vec<String>,
}

pub(crate) fn summary(r: &Report) -> String {
    let t = anyos_std::i18n::t;
    let mut s = format!(
        "{}: {} {}, {} {}, {} {}",
        t("Filters"),
        r.matched,
        t("matched"),
        r.moved,
        t("moved"),
        r.flagged + r.tagged,
        t("flagged")
    );
    if r.copied > 0 {
        s.push_str(&format!(", {} {}", r.copied, t("copied")));
    }
    if r.redirected > 0 {
        s.push_str(&format!(", {} {}", r.redirected, t("redirected")));
    }
    if r.errors > 0 {
        s.push_str(&format!(", {} {}", r.errors, t("errors")));
        if let Some(e) = &r.first_error {
            s.push_str(&format!(" ({})", e));
        }
    }
    if !r.skipped_rules.is_empty() {
        s.push_str(&format!(" ({} {})", r.skipped_rules.len(), t("invalid rules skipped")));
    }
    if !r.skipped_dependent.is_empty() {
        s.push_str(&format!(" ({}: {})", t("Skipped, previous rule failed"), r.skipped_dependent.join(", ")));
    }
    s
}

pub(crate) struct PlanItem {
    pub(crate) account_idx: usize,
    pub(crate) folder: String,
    pub(crate) uid: u32,
    pub(crate) message_id: String,
    pub(crate) from: String,
    pub(crate) subject: String,
    pub(crate) rules: Vec<String>,
    pub(crate) actions: Vec<Action>,
    /// Create a missing target folder instead of failing.
    pub(crate) create_folders: bool,
}

/// (account index, folder, uid) of a message.
pub(crate) type Key = (usize, String, u32);

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) attachment_updates: Vec<(Key, u32)>,
    pub(crate) items: Vec<PlanItem>,
    /// Every message a rule matched, even if there was nothing left to do.
    pub(crate) matched: Vec<Key>,
    pub(crate) report: Report,
}

/// (account index, folder) pairs any enabled rule looks at.
pub(crate) fn targets(rules: &[Rule], accounts: &[Account], known: &[(usize, String)]) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (ai, acc) in accounts.iter().enumerate() {
        let mut folders: Vec<String> = known.iter().filter(|(i, _)| *i == ai).map(|(_, f)| f.clone()).collect();
        if !folders.iter().any(|f| f == "INBOX") {
            folders.push(String::from("INBOX"));
        }
        for f in folders {
            if rules.iter().any(|r| r.watches(&acc.id, &f)) && !out.iter().any(|(i, n)| *i == ai && *n == f) {
                out.push((ai, f));
            }
        }
    }
    out
}

fn facts_for(m: &MessageSummary, full: Option<&FullMessage>, raw: Option<&[u8]>, now: &str) -> Facts {
    let known = crate::app()
        .address_book
        .contacts
        .iter()
        .any(|c| c.email.eq_ignore_ascii_case(&m.from.address));
    let mut f = Facts {
        from_name: m.from.name.clone(),
        from_addr: m.from.address.clone(),
        to: m.to.iter().map(|a| (a.name.clone(), a.address.clone())).collect(),
        subject: m.subject.clone(),
        size: m.size,
        has_attachment: m.has_attachment(),
        age_days: age_in_days(&m.date, now),
        read: m.is_seen(),
        starred: m.is_flagged(),
        answered: m.is_answered(),
        from_known: known,
        ..Facts::default()
    };
    if let Some(full) = full {
        f.cc = full.cc.iter().map(|a| (a.name.clone(), a.address.clone())).collect();
        f.body = if full.text_body.is_empty() { full.html_body.clone() } else { full.text_body.clone() };
        f.has_attachment = full.body_flags(m.flags) & FLAG_HAS_ATTACHMENT != 0;
        f.attach_count = Some(full.attachments.len() as u64);
        f.cc_count = Some(full.cc.len() as u64);
        f.text_len = Some(full.text_body.chars().count() as u64);
        f.html = Some(!full.html_body.is_empty());
        f.attach_names = Some(full.attachments.iter().map(|a| a.filename.clone()).collect());
        f.attach_types = Some(
            full.attachments
                .iter()
                .map(|a| String::from(a.content_type.split(';').next().unwrap_or("").trim().to_lowercase()))
                .collect(),
        );
    }
    if let Some(raw) = raw {
        f.headers = Some(
            parse_headers(raw)
                .into_iter()
                .map(|(n, v)| (n, crate::mail::rfc2047::decode_header(&v)))
                .collect(),
        );
    }
    f
}

/// Plan without applying actions. Allowed body downloads populate the local cache.
pub(crate) fn plan(
    base_dir: &str,
    rules: &[Rule],
    accounts: &[Account],
    targets: &[(usize, String)],
    excluded: &[Key],
) -> Plan {
    let mut plan = Plan::default();
    let mut compiled: Vec<(&Rule, Compiled)> = Vec::new();
    for r in rules.iter().filter(|r| r.enabled) {
        match (compile(&r.cond), r.check_actions()) {
            (Ok(c), Ok(())) => compiled.push((r, c)),
            _ => plan.report.skipped_rules.push(r.name.clone()),
        }
    }
    let now = crate::now_string();
    for (ai, folder) in targets {
        let Some(account) = accounts.get(*ai) else { continue };
        let active: Vec<(&Rule, &Compiled)> = compiled
            .iter()
            .filter(|(r, _)| r.watches(&account.id, folder))
            .map(|(r, c)| (*r, c))
            .collect();
        if active.is_empty() {
            continue;
        }
        let need_full = active
            .iter()
            .any(|(r, c)| c.needs_message() || r.actions.iter().any(|a| matches!(a, Action::Redirect(_))));
        let messages = maildir::load_index(&maildir::index_path(base_dir, &account.id, folder));
        // Bodies missing locally (headers-only account, storage limit) are
        // downloaded over one connection when the setting allows it.
        let fetch_missing = need_full
            && account.is_imap()
            && folder != "Drafts"
            && crate::app().config.filter_fetch_bodies;
        let mut fetcher: Option<Option<crate::protocol::imap::ImapClient>> = None;
        let mut fetched = 0u32;
        for m in &messages {
            if m.is_deleted() || m.is_draft() || excluded.iter().any(|(i, f, u)| *i == *ai && f == folder && *u == m.uid) {
                continue;
            }
            plan.report.checked += 1;
            let path = maildir::message_path(base_dir, &account.id, folder, m.uid);
            let mut raw = if need_full { maildir::load_message(&path) } else { None };
            let mut full = raw.as_deref().map(crate::mail::mime::parse_message);
            if raw.is_none() && fetch_missing && fetched < MAX_BODY_FETCH {
                let conn = fetcher.get_or_insert_with(|| {
                    crate::connect_imap_client(account).ok().and_then(|mut c| {
                        c.select(&account.remote_folder(folder)).ok()?;
                        Some(c)
                    })
                });
                if let Some(c) = conn.as_mut() {
                    fetched += 1;
                    if let Ok(body) = c.fetch_body(m.uid) {
                        let parsed = crate::message_source::cache_download(base_dir, &account.id, folder, m, &body);
                        let flags = parsed.body_flags(m.flags);
                        if flags != m.flags {
                            plan.attachment_updates.push(((*ai, folder.clone(), m.uid), flags));
                        }
                        full = Some(parsed);
                        raw = Some(body);
                    }
                }
            }
            let facts = facts_for(m, full.as_ref(), raw.as_deref(), &now);
            let (acts, names, create) = actions_for(&active, &facts);
            if acts.is_empty() {
                continue;
            }
            plan.report.matched += 1;
            plan.matched.push((*ai, folder.clone(), m.uid));
            let looped = facts
                .headers
                .as_ref()
                .map(|h| h.iter().any(|(n, _)| n == "x-anymail-redirected"))
                .unwrap_or(false);
            // Drop actions that would change nothing.
            let acts: Vec<Action> = acts
                .into_iter()
                .filter(|a| match a {
                    Action::MarkRead => !m.is_seen(),
                    Action::Star => !m.is_flagged(),
                    Action::MoveTo(f) => !super::imap_update::same_folder(account, folder, f),
                    Action::MoveToAccount(acc, f) => {
                        *acc != account.id || !super::imap_update::same_folder(account, folder, f)
                    }
                    Action::Trash => !super::imap_update::same_folder(account, folder, "Trash"),
                    Action::CopyTo(f) => {
                        !m.message_id.is_empty()
                            && !log::already_redirected(base_dir, &copy_key(&m.message_id, &account.id, f))
                    }
                    Action::CopyToAccount(acc, f) => {
                        !m.message_id.is_empty()
                            && !log::already_redirected(base_dir, &copy_key(&m.message_id, acc, f))
                    }
                    Action::Tag(t) => tags::name_of(&m.message_id) != Some(t.as_str()),
                    Action::Redirect(addr) => {
                        !looped
                            && !m.message_id.is_empty()
                            && !log::already_redirected(base_dir, &log::sent_key(&m.message_id, addr))
                    }
                })
                .collect();
            if !acts.is_empty() {
                plan.items.push(PlanItem {
                    account_idx: *ai,
                    folder: folder.clone(),
                    uid: m.uid,
                    message_id: m.message_id.clone(),
                    from: m.from.to_header_string(),
                    subject: m.subject.clone(),
                    rules: names,
                    actions: acts,
                    create_folders: create,
                });
            }
        }
        if let Some(Some(mut c)) = fetcher {
            c.logout();
        }
    }
    plan
}

fn leaves_folder(actions: &[Action]) -> bool {
    actions.iter().any(|a| matches!(a, Action::MoveTo(_) | Action::MoveToAccount(..) | Action::Trash))
}

/// Dry run of the whole rule list in run order. Rules that depend on the
/// previous one are shown as if it succeeds.
pub(crate) fn plan_all(base_dir: &str, rules: &[Rule], accounts: &[Account], known: &[(usize, String)]) -> Plan {
    let mut all = Plan::default();
    let mut excluded: Vec<Key> = Vec::new();
    let mut prev_ok = false;
    for r in rules {
        if !r.enabled {
            prev_ok = false;
            continue;
        }
        if r.after_previous && !prev_ok {
            all.report.skipped_dependent.push(r.name.clone());
            continue;
        }
        let one = core::slice::from_ref(r);
        let targets = targets(one, accounts, known);
        let p = plan(base_dir, one, accounts, &targets, &excluded);
        prev_ok = p.report.skipped_rules.is_empty();
        all.report.skipped_rules.extend(p.report.skipped_rules);
        all.attachment_updates.extend(p.attachment_updates);
        all.report.checked = all.report.checked.max(p.report.checked);
        all.report.matched += p.report.matched;
        for it in &p.items {
            if leaves_folder(&it.actions) {
                excluded.push((it.account_idx, it.folder.clone(), it.uid));
            }
        }
        if r.stop {
            excluded.extend(p.matched.iter().cloned());
        }
        all.items.extend(p.items);
    }
    all
}

/// Runs the rules one after the other. A rule with `after_previous` runs only
/// if the previous rule ran without errors; messages that an earlier rule
/// moved away, or that matched a rule with `stop`, are not seen by later rules.
pub(crate) fn run_all(base_dir: &str, rules: &[Rule], accounts: &[Account], known: &[(usize, String)]) -> Report {
    let mut total = Report::default();
    let mut excluded: Vec<Key> = Vec::new();
    let mut prev_ok = false;
    for r in rules {
        if !r.enabled {
            prev_ok = false;
            continue;
        }
        if r.after_previous && !prev_ok {
            total.skipped_dependent.push(r.name.clone());
            continue;
        }
        let one = core::slice::from_ref(r);
        let targets = targets(one, accounts, known);
        let p = plan(base_dir, one, accounts, &targets, &excluded);
        if !p.report.skipped_rules.is_empty() {
            total.skipped_rules.extend(p.report.skipped_rules);
            prev_ok = false;
            continue;
        }
        let rep = execute(base_dir, accounts, &p.items);
        prev_ok = rep.errors == 0;
        total.checked = total.checked.max(p.report.checked);
        total.matched += p.report.matched;
        total.moved += rep.moved;
        total.flagged += rep.flagged;
        total.tagged += rep.tagged;
        total.copied += rep.copied;
        total.redirected += rep.redirected;
        total.errors += rep.errors;
        if total.first_error.is_none() {
            total.first_error = rep.first_error;
        }
        if rep.errors == 0 {
            for it in &p.items {
                if leaves_folder(&it.actions) {
                    excluded.push((it.account_idx, it.folder.clone(), it.uid));
                }
            }
        }
        if r.stop {
            excluded.extend(p.matched.iter().cloned());
        }
    }
    total
}

/// Key remembering that this message was already copied there.
fn copy_key(message_id: &str, account_id: &str, folder: &str) -> String {
    log::sent_key(message_id, &format!("copy:{}:{}", account_id, folder))
}

pub(crate) fn action_text(a: &Action) -> String {
    let t = anyos_std::i18n::t;
    match a {
        Action::MoveTo(f) => format!("{} {}", t("Move to"), f),
        Action::MoveToAccount(acc, f) => {
            let label = crate::app().config.accounts.iter().find(|a| a.id == *acc).map(|a| a.label()).unwrap_or("?");
            format!("{} {} ({})", t("Move to"), f, label)
        }
        Action::CopyTo(f) => format!("{} {}", t("Copy to"), f),
        Action::CopyToAccount(acc, f) => {
            let label = crate::app().config.accounts.iter().find(|a| a.id == *acc).map(|a| a.label()).unwrap_or("?");
            format!("{} {} ({})", t("Copy to"), f, label)
        }
        Action::MarkRead => String::from(t("Mark as read")),
        Action::Star => String::from(t("Star")),
        Action::Trash => String::from(t("Move to Trash")),
        Action::Tag(c) => format!("{} {}", t("Tag"), c),
        Action::Redirect(a) => format!("{} {}", t("Redirect to"), a),
    }
}

/// One redirected copy: Resent-* headers on top, CRLF normalised, dot-stuffed.
fn redirect_payload(account: &Account, to: &str, raw: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "Resent-From: {}\r\nResent-To: {}\r\nResent-Date: {}\r\nX-AnyMail-Redirected: 1\r\n",
        account.email,
        to,
        crate::mail::compose::rfc2822_date()
    )
    .into_bytes();
    let mut lines: Vec<&[u8]> = raw.split(|b| *b == b'\n').collect();
    if lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    for line in lines {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.first() == Some(&b'.') {
            out.push(b'.');
        }
        out.extend_from_slice(line);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn move_error() -> String {
    String::from(anyos_std::i18n::t("Cannot move message. Check the target folder for a conflicting message."))
}

pub(crate) fn execute(base_dir: &str, accounts: &[Account], items: &[PlanItem]) -> Report {
    let mut rep = Report::default();
    let mut entries: Vec<log::Entry> = Vec::new();
    let mut sent_keys: Vec<String> = Vec::new();
    let mut redirects_left = MAX_REDIRECTS;
    let now = crate::now_string();

    let mut groups: Vec<(usize, String)> = Vec::new();
    for it in items {
        if !groups.iter().any(|(i, f)| *i == it.account_idx && *f == it.folder) {
            groups.push((it.account_idx, it.folder.clone()));
        }
    }

    for (ai, folder) in groups {
        let Some(account) = accounts.get(ai) else { continue };
        let group: Vec<&PlanItem> = items.iter().filter(|i| i.account_idx == ai && i.folder == folder).collect();
        let index = maildir::index_path(base_dir, &account.id, &folder);
        let mut messages = maildir::load_index(&index);

        let mut client = None;
        if super::imap_update::remote_source(account, &folder) {
            let connected = crate::connect_imap_client(account).and_then(|mut c| {
                c.select(&account.remote_folder(&folder)).map_err(|e| format!("{:?}", e))?;
                Ok(c)
            });
            match connected {
                Ok(c) => client = Some(c),
                Err(_) => {
                    rep.errors += group.len();
                    continue;
                }
            }
        }
        let mut remote_known: Option<Vec<String>> = client
            .as_mut()
            .and_then(|c: &mut crate::protocol::imap::ImapClient| c.list_folders().ok())
            .map(|l| l.into_iter().map(|f| f.name).collect());
        let mut smtp: Option<Result<crate::protocol::smtp::SmtpClient, ()>> = None;
        let mut remote_targets: Vec<(String, crate::protocol::imap::ImapClient)> = Vec::new();
        let mut index_changed = false;

        for it in group {
            let mut set_flags = 0u32;
            let mut target: Option<String> = None;
            let mut is_trash = false;
            let mut xtarget: Option<(usize, String)> = None;
            let mut bad_target = false;
            let mut copies: Vec<(usize, String)> = Vec::new();
            let mut tag: Option<String> = None;
            let mut redirects: Vec<String> = Vec::new();
            for a in &it.actions {
                match a {
                    Action::MarkRead => set_flags |= FLAG_SEEN,
                    Action::Star => set_flags |= FLAG_FLAGGED,
                    Action::MoveTo(f) => {
                        target = Some(f.clone());
                        is_trash = false;
                        xtarget = None;
                    }
                    Action::MoveToAccount(acc, f) => match accounts.iter().position(|x| x.id == *acc) {
                        Some(i) => {
                            xtarget = Some((i, f.clone()));
                            target = None;
                        }
                        None => bad_target = true,
                    },
                    Action::Trash => {
                        set_flags |= FLAG_DELETED;
                        target = Some(String::from("Trash"));
                        is_trash = true;
                        xtarget = None;
                    }
                    Action::CopyTo(f) => copies.push((ai, f.clone())),
                    Action::CopyToAccount(acc, f) => match accounts.iter().position(|x| x.id == *acc) {
                        Some(i) => copies.push((i, f.clone())),
                        None => bad_target = true,
                    },
                    Action::Tag(c) => tag = Some(c.clone()),
                    Action::Redirect(addr) => redirects.push(addr.clone()),
                }
            }
            if bad_target {
                rep.errors += 1;
                continue;
            }
            // Reject collisions before creating folders, copying, redirecting
            // or changing any server flags.
            let blocked = |dest: &String| {
                !maildir::move_target_free(base_dir, &account.id, &folder, dest, it.uid)
            };
            let mut sources = messages.iter().filter(|m| m.uid == it.uid);
            if target.is_some()
                && (!sources.next().is_some_and(|m| m.message_id == it.message_id)
                    || sources.next().is_some()
                    || target.as_ref().is_some_and(blocked))
            {
                rep.errors += 1;
                rep.first_error.get_or_insert_with(move_error);
                continue;
            }
            let mut entry = log::Entry {
                time: now.clone(),
                rule: it.rules.join(", "),
                account_id: account.id.clone(),
                folder: folder.clone(),
                message_id: it.message_id.clone(),
                subject: it.subject.clone(),
                ..log::Entry::default()
            };

            // A missing target folder is created or makes the whole item fail,
            // before anything has been changed.
            let mut check: Vec<String> = copies.iter().filter(|(i, _)| *i == ai).map(|(_, f)| f.clone()).collect();
            if let (Some(t), false) = (&target, is_trash) {
                check.push(t.clone());
            }
            let mut folder_failed = false;
            for tf in &check {
                let ready = match client.as_mut() {
                    Some(c) => super::imap_update::ensure_folder(
                        c, remote_known.as_mut(), account, tf, it.create_folders,
                    ),
                    None => local_folder_exists(base_dir, account, tf)
                        || (it.create_folders && create_local_folder(base_dir, account, tf)),
                };
                if !ready {
                    rep.errors += 1;
                    rep.first_error.get_or_insert_with(|| format!("{} {}", anyos_std::i18n::t("Target folder missing:"), tf));
                    folder_failed = true;
                    break;
                }
            }
            if folder_failed {
                continue;
            }

            // Copies come before the move: a failed copy must not lose the message.
            let mut copy_failed = false;
            for (tidx, tf) in &copies {
                let acc_id = &accounts[*tidx].id;
                match cross_move(base_dir, account, &folder, it.uid, &accounts[*tidx], tf, 0, it.create_folders, false, &mut messages, client.as_mut(), &mut remote_targets) {
                    Ok(()) => {
                        sent_keys.push(copy_key(&it.message_id, acc_id, tf));
                        if !entry.copied.is_empty() {
                            entry.copied.push_str(", ");
                        }
                        entry.copied.push_str(&format!("{} ({})", tf, accounts[*tidx].label()));
                        rep.copied += 1;
                    }
                    Err(e) => {
                        rep.errors += 1;
                        rep.first_error.get_or_insert(e);
                        copy_failed = true;
                        break;
                    }
                }
            }
            // A local copy can consume a previously free UID.
            if !copy_failed && !copies.is_empty() && target.as_ref().is_some_and(blocked) {
                rep.errors += 1;
                rep.first_error.get_or_insert_with(move_error);
                copy_failed = true;
            }
            if copy_failed {
                if !entry.copied.is_empty() {
                    entries.push(entry);
                }
                continue;
            }

            // Redirect first: it needs the message where it is now.
            for addr in &redirects {
                if redirects_left == 0 {
                    rep.errors += 1;
                    continue;
                }
                let raw = maildir::load_message(&maildir::message_path(base_dir, &account.id, &folder, it.uid));
                let conn = smtp.get_or_insert_with(|| crate::connect_smtp_client(account).map_err(|_| ()));
                let sent = match (raw, conn) {
                    (Some(raw), Ok(c)) => {
                        c.send_mail(&account.email, &[addr.as_str()], &redirect_payload(account, addr, &raw)).is_ok()
                    }
                    _ => false,
                };
                if sent {
                    redirects_left -= 1;
                    rep.redirected += 1;
                    sent_keys.push(log::sent_key(&it.message_id, addr));
                    if !entry.redirected.is_empty() {
                        entry.redirected.push_str(", ");
                    }
                    entry.redirected.push_str(addr);
                } else {
                    rep.errors += 1;
                }
            }

            if let Some((tidx, tfolder)) = xtarget {
                match cross_move(base_dir, account, &folder, it.uid, &accounts[tidx], &tfolder, set_flags, it.create_folders, true, &mut messages, client.as_mut(), &mut remote_targets) {
                    Ok(()) => {
                        rep.moved += 1;
                        index_changed = true;
                        entry.moved_to = tfolder;
                        entry.moved_account = accounts[tidx].id.clone();
                        entry.flags = set_flags;
                        if let Some(c) = tag {
                            tags::set(&it.message_id, Some(&c));
                            rep.tagged += 1;
                            entry.tag = c;
                        }
                        entries.push(entry);
                    }
                    Err(_) => {
                        rep.errors += 1;
                        if !entry.redirected.is_empty() {
                            entries.push(entry);
                        }
                    }
                }
                continue;
            }

            if let Some(c) = client.as_mut() {
                let dest = target.as_deref().map(|t| account.remote_folder(t));
                if let Err(err) = super::imap_update::update(c, it.uid, set_flags, false, dest.as_deref()) {
                    rep.first_error.get_or_insert_with(|| format!("{}", err));
                    rep.errors += 1;
                    if !entry.redirected.is_empty() {
                        entries.push(entry);
                    }
                    continue;
                }
            }
            if account.is_exchange() && folder != "Drafts" && folder != "Sent" {
                use crate::protocol::exchange;
                let mut ok = true;
                if set_flags & FLAG_SEEN != 0 {
                    ok &= exchange::apply_flag(account, base_dir, it.uid, true, true).is_ok();
                }
                if set_flags & FLAG_FLAGGED != 0 {
                    ok &= exchange::apply_flag(account, base_dir, it.uid, false, true).is_ok();
                }
                if ok {
                    if let Some(t) = &target {
                        ok &= exchange::move_message(account, base_dir, it.uid, t).is_ok();
                    }
                }
                if !ok {
                    rep.errors += 1;
                    if !entry.redirected.is_empty() {
                        entries.push(entry);
                    }
                    continue;
                }
            }
            if let Some(t) = target {
                let Some(pos) = messages.iter().position(|m| m.uid == it.uid) else {
                    rep.errors += 1;
                    continue;
                };
                let mut moved = messages[pos].clone();
                moved.flags |= set_flags;
                if !maildir::move_to_free_slot(base_dir, &account.id, &folder, &t, &moved) {
                    rep.errors += 1;
                    rep.first_error.get_or_insert_with(move_error);
                    if !entry.copied.is_empty() || !entry.redirected.is_empty() {
                        entries.push(entry);
                    }
                    continue;
                }
                messages.remove(pos);
                index_changed = true;
                entry.moved_to = t;
                entry.flags = set_flags;
                rep.moved += 1;
            } else if let Some(m) = messages.iter_mut().find(|m| m.uid == it.uid) {
                m.flags |= set_flags & !FLAG_DELETED;
                index_changed |= set_flags != 0;
            }
            if set_flags & (FLAG_SEEN | FLAG_FLAGGED) != 0 {
                rep.flagged += 1;
                entry.flags = set_flags;
            }
            if let Some(c) = tag {
                tags::set(&it.message_id, Some(&c));
                rep.tagged += 1;
                entry.tag = c;
            }
            entries.push(entry);
        }
        if let Some(mut c) = client {
            c.logout();
        }
        if let Some(Ok(mut s)) = smtp {
            s.quit();
        }
        for (_, mut c) in remote_targets {
            c.logout();
        }

        if index_changed {
            maildir::save_index(&index, &messages);
        }
    }
    rep.matched = items.len();
    log::mark_redirected(base_dir, &sent_keys);
    log::append(base_dir, entries);
    rep
}

/// Set when a filter created a folder, so the UI can rebuild the tree.
pub(crate) static FOLDERS_DIRTY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Most bodies one filter run downloads per folder (keeps the UI responsive).
const MAX_BODY_FETCH: u32 = 100;

const BUILTIN_FOLDERS: [&str; 6] = ["INBOX", "Sent", "Drafts", "Archive", "Trash", "Spam"];

/// Does `folder` exist in the local store of `account`?
fn local_folder_exists(base_dir: &str, account: &Account, folder: &str) -> bool {
    BUILTIN_FOLDERS.iter().any(|b| b.eq_ignore_ascii_case(folder))
        || crate::storage::local::folders(base_dir, &account.id).iter().any(|f| f.eq_ignore_ascii_case(folder))
}

fn create_local_folder(base_dir: &str, account: &Account, folder: &str) -> bool {
    if !crate::storage::local::add_folder(base_dir, &account.id, folder) {
        return false;
    }
    FOLDERS_DIRTY.store(true, core::sync::atomic::Ordering::Release);
    true
}

/// Moves one message into a folder of another (or the same) account:
/// append at the target first, remove at the source only after that worked.
/// IMAP targets get the copy by APPEND and show it after their next sync;
/// storage-only targets get it in their local store right away.
fn cross_move(
    base_dir: &str,
    src: &Account,
    src_folder: &str,
    uid: u32,
    target: &Account,
    tfolder: &str,
    extra_flags: u32,
    create: bool,
    remove_source: bool,
    messages: &mut Vec<MessageSummary>,
    src_client: Option<&mut crate::protocol::imap::ImapClient>,
    remote_targets: &mut Vec<(String, crate::protocol::imap::ImapClient)>,
) -> Result<(), String> {
    if target.is_exchange() {
        return Err(String::from(anyos_std::i18n::t("Moving or copying into Exchange accounts is not supported.")));
    }
    if src.is_exchange() && remove_source {
        return Err(String::from(anyos_std::i18n::t("Moving messages out of Exchange accounts is not supported.")));
    }
    let src_path = maildir::message_path(base_dir, &src.id, src_folder, uid);
    let raw = maildir::load_message(&src_path).ok_or_else(|| String::from(anyos_std::i18n::t("The message file is missing.")))?;
    let pos = messages
        .iter()
        .position(|m| m.uid == uid)
        .ok_or_else(|| String::from(anyos_std::i18n::t("The message is not in the index.")))?;
    let mut msg = messages[pos].clone();
    msg.flags |= extra_flags & !FLAG_DELETED;

    if target.is_imap() {
        let slot = match remote_targets.iter().position(|(id, _)| *id == target.id) {
            Some(i) => i,
            None => {
                remote_targets.push((target.id.clone(), crate::connect_imap_client(target)?));
                remote_targets.len() - 1
            }
        };
        let c = &mut remote_targets[slot].1;
        let mut fl = String::new();
        for (bit, name) in [(FLAG_SEEN, "\\Seen"), (FLAG_FLAGGED, "\\Flagged"), (FLAG_ANSWERED, "\\Answered")] {
            if msg.flags & bit != 0 {
                if !fl.is_empty() {
                    fl.push(' ');
                }
                fl.push_str(name);
            }
        }
        c.append_to_folder(&target.remote_folder(tfolder), &fl, &raw, create)
            .map_err(|e| format!("{}", e))?;
    } else {
        if !local_folder_exists(base_dir, target, tfolder) {
            if !create {
                return Err(format!("{} {}", anyos_std::i18n::t("Target folder missing:"), tfolder));
            }
            if !create_local_folder(base_dir, target, tfolder) {
                return Err(String::from(anyos_std::i18n::t("Invalid folder name.")));
            }
        }
        maildir::ensure_dirs(base_dir, &target.id);
        let tpath = maildir::index_path(base_dir, &target.id, tfolder);
        let mut tmsgs = maildir::load_index(&tpath);
        let new_uid = tmsgs.iter().map(|m| m.uid).max().unwrap_or(0) + 1;
        maildir::save_message(&maildir::message_path(base_dir, &target.id, tfolder, new_uid), &raw);
        msg.uid = new_uid;
        msg.category = maildir::classify_message(&msg, tfolder);
        tmsgs.push(msg);
        maildir::save_index(&tpath, &tmsgs);
    }

    if !remove_source {
        return Ok(());
    }
    // The copy exists; now remove the original.
    if let Some(c) = src_client {
        c.mark_deleted(uid).map_err(|e| format!("{:?}", e))?;
        c.expunge().map_err(|e| format!("{:?}", e))?;
    }
    messages.remove(pos);
    maildir::delete_message(&src_path);
    Ok(())
}

fn quote_id(id: &str) -> Result<String, String> {
    if id.contains(['"', '\\', '\r', '\n']) {
        return Err(String::from(anyos_std::i18n::t("The Message-ID cannot be searched.")));
    }
    Ok(format!("HEADER Message-ID \"{}\"", id))
}

/// Reverts moves, flags and tags of one log entry (not redirects).
pub(crate) fn undo(base_dir: &str, accounts: &[Account], e: &log::Entry) -> Result<(), String> {
    let account = accounts
        .iter()
        .find(|a| a.id == e.account_id)
        .ok_or_else(|| String::from(anyos_std::i18n::t("The account no longer exists.")))?;
    if e.message_id.is_empty() {
        return Err(String::from(anyos_std::i18n::t("The message has no Message-ID.")));
    }
    let moved = !e.moved_to.is_empty();
    let cur = if moved { e.moved_to.clone() } else { e.folder.clone() };

    let cur_path = maildir::index_path(base_dir, &account.id, &cur);
    let mut msgs = maildir::load_index(&cur_path);
    let mut matches = msgs.iter().enumerate().filter(|(_, m)| m.message_id == e.message_id);
    let pos = matches.next().map(|(i, _)| i);
    if moved {
        let Some(i) = pos else { return Err(move_error()) };
        if matches.next().is_some()
            || msgs.iter().filter(|m| m.uid == msgs[i].uid).count() != 1
            || !maildir::move_target_free(base_dir, &account.id, &cur, &e.folder, msgs[i].uid)
        {
            return Err(move_error());
        }
    }

    if super::imap_update::remote_source(account, &cur) && (moved || e.flags != 0) {
        let mut c = crate::connect_imap_client(account)?;
        c.select(&account.remote_folder(&cur)).map_err(|x| format!("{:?}", x))?;
        let uids = c.search(&quote_id(&e.message_id)?).map_err(|x| format!("{:?}", x))?;
        if moved && uids.len() > 1 {
            return Err(move_error());
        }
        let uid = *uids.first().ok_or_else(|| String::from(anyos_std::i18n::t("The message was not found on the server.")))?;
        let dest = moved.then(|| account.remote_folder(&e.folder));
        super::imap_update::update(&mut c, uid, e.flags, true, dest.as_deref())
            .map_err(|err| format!("{}", err))?;
        c.logout();
    }

    if let Some(pos) = pos {
        let mut m = msgs.remove(pos);
        m.flags &= !e.flags;
        if moved {
            if !maildir::move_to_free_slot(base_dir, &account.id, &cur, &e.folder, &m) {
                return Err(move_error());
            }
        } else {
            msgs.push(m);
        }
        maildir::save_index(&cur_path, &msgs);
    }
    if !e.tag.is_empty() {
        tags::set(&e.message_id, None);
    }
    Ok(())
}
