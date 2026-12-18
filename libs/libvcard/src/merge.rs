//! Three-way merge of a contact (base = last synchronised state).
use crate::model::*;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Policy {
    NewerWins,
    RemoteWins,
    LocalWins,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Conflict {
    pub field: &'static str,
    pub local: String,
    pub remote: String,
}

fn scalar<T: Clone + PartialEq + core::fmt::Debug>(
    field: &'static str,
    base: &T,
    local: &T,
    remote: &T,
    local_wins: bool,
    conflicts: &mut Vec<Conflict>,
) -> T {
    if local == remote {
        local.clone()
    } else if local == base {
        remote.clone()
    } else if remote == base {
        local.clone()
    } else {
        conflicts.push(Conflict { field, local: alloc::format!("{:?}", local), remote: alloc::format!("{:?}", remote) });
        if local_wins { local.clone() } else { remote.clone() }
    }
}

/// Set-like merge of list fields: removals and additions from both sides apply.
fn list<T: Clone + PartialEq>(base: &[T], local: &[T], remote: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    // Start from local (keeps its order), drop what the remote removed.
    for x in local {
        let removed_remote = base.contains(x) && !remote.contains(x);
        if !removed_remote && !out.contains(x) {
            out.push(x.clone());
        }
    }
    // Add what the remote added, unless the local side removed it.
    for x in remote {
        let removed_local = base.contains(x) && !local.contains(x);
        if !removed_local && !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// Merge `local` and `remote` relative to `base`. `newer_local` says whether the local
/// side was modified later (used by [`Policy::NewerWins`]).
pub fn merge(base: &Contact, local: &Contact, remote: &Contact, policy: Policy) -> (Contact, Vec<Conflict>) {
    let local_wins = match policy {
        Policy::LocalWins => true,
        Policy::RemoteWins => false,
        Policy::NewerWins => !local.rev.is_empty() && local.rev >= remote.rev,
    };
    let mut cf = Vec::new();
    let mut m = local.clone();
    macro_rules! s {
        ($f:ident) => {
            m.$f = scalar(stringify!($f), &base.$f, &local.$f, &remote.$f, local_wins, &mut cf);
        };
    }
    s!(prefix);
    s!(given);
    s!(additional);
    s!(family);
    s!(suffix);
    s!(display_name);
    s!(nickname);
    s!(org);
    s!(department);
    s!(title);
    s!(birthday);
    s!(anniversary);
    s!(notes);
    s!(photo_mime);
    m.photo = scalar("photo", &base.photo, &local.photo, &remote.photo, local_wins, &mut cf);
    m.kind = if local.kind == remote.kind { local.kind } else if local.kind == base.kind { remote.kind } else { local.kind };
    m.emails = list(&base.emails, &local.emails, &remote.emails);
    m.phones = list(&base.phones, &local.phones, &remote.phones);
    m.urls = list(&base.urls, &local.urls, &remote.urls);
    m.addresses = list(&base.addresses, &local.addresses, &remote.addresses);
    // Groups are local metadata plus server categories: union minus removals.
    m.groups = list(&base.groups, &local.groups, &remote.groups);
    m.extra = remote.extra.clone();
    m.rev = if local_wins { local.rev.clone() } else { remote.rev.clone() };
    (m, cf)
}

/// Equality of everything that is synchronised (ignores id, book, rev, sync links, favourite).
pub fn same_content(a: &Contact, b: &Contact) -> bool {
    let strip = |c: &Contact| {
        let mut c = c.clone();
        c.id.clear();
        c.book.clear();
        c.rev.clear();
        c.sync.clear();
        c.favorite = false;
        c.groups.sort();
        c
    };
    strip(a) == strip(b)
}
