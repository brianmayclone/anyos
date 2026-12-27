use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use libdb_client::Database;

#[path = "../../../../libs/libconf/src/text.rs"]
mod text;
use text::{escape_value, unescape_value};

use crate::{files, identity, schema, ConfState, ConfValue, NodeKind, Registration, RegistryEntry, Scope};

const MAX_PENDING_REQUEST_BYTES: usize = 256 * 1024;
const MAX_REQUEST_LINE_BYTES: usize = 192 * 1024;

pub fn handle_requests(db: &Database, state: &mut ConfState, pipe_id: u32, buf: &mut [u8]) -> bool {
    let n = anyos_std::ipc::pipe_read(pipe_id, buf);
    if n == 0 || n == u32::MAX {
        return false;
    }

    let data = &buf[..n as usize];
    if state.pending_request.len().saturating_add(data.len()) > MAX_PENDING_REQUEST_BYTES {
        anyos_std::println!(
            "confd: dropping oversized pending request buffer ({} + {} bytes)",
            state.pending_request.len(),
            data.len()
        );
        state.pending_request.clear();
        return true;
    }
    state.pending_request.extend_from_slice(data);

    while let Some(pos) = state.pending_request.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = state.pending_request.drain(..=pos).collect();
        if pos > MAX_REQUEST_LINE_BYTES {
            anyos_std::println!("confd: dropping oversized request line ({} bytes)", pos);
            continue;
        }
        // Only whole lines are text. A read can end within a letter.
        let Ok(line) = core::str::from_utf8(&line[..pos]) else {
            continue;
        };
        let line = String::from(line.trim_end_matches('\r'));
        if !line.is_empty() {
            handle_single_request(db, state, &line);
        }
    }

    true
}

fn handle_single_request(db: &Database, state: &mut ConfState, line: &str) {
    let Some(first_tab) = line.find('\t') else {
        return;
    };
    let Some(tid) = parse_u32(&line[..first_tab]) else {
        return;
    };
    let rest = &line[first_tab + 1..];
    let (reply_pipe_name, cmd) = if let Some(second_tab) = rest.find('\t') {
        (&rest[..second_tab], rest[second_tab + 1..].trim())
    } else {
        ("", rest.trim())
    };
    if cmd.is_empty() || !identity::valid_reply_name(tid, reply_pipe_name) {
        return;
    }
    dispatch(db, state, tid, reply_pipe_name, cmd);
}

fn dispatch(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, cmd: &str) {
    let (verb, rest) = split_first_word(cmd);
    match verb {
        "HELLO" | "hello" => {
            cmd_hello(state, tid, reply_pipe_name, rest);
        }
        "PING" | "ping" => {
            let _ = send_line(reply_pipe_name, tid, "PONG");
        }
        "REGISTER" | "register" => {
            cmd_register(db, state, tid, reply_pipe_name, rest);
        }
        "REFRESH" | "refresh" => {
            cmd_refresh(db, state, tid, reply_pipe_name, rest);
        }
        "MKDIR" | "mkdir" => {
            cmd_mkdir(db, state, tid, reply_pipe_name, rest);
        }
        "SET" | "set" => {
            cmd_set(db, state, tid, reply_pipe_name, rest);
        }
        "SETALL" | "setall" => {
            cmd_set_all(db, state, tid, reply_pipe_name, rest);
        }
        "GET" | "get" => {
            cmd_get(state, tid, reply_pipe_name, rest);
        }
        "DEL" | "del" => {
            cmd_del(db, state, tid, reply_pipe_name, rest);
        }
        "LIST" | "list" => {
            cmd_list(state, tid, reply_pipe_name, rest);
        }
        "LISTCHILDREN" | "listchildren" | "LIST_CHILDREN" | "list_children" => {
            cmd_list_children(state, tid, reply_pipe_name, rest);
        }
        "AUDIT" | "audit" => {
            cmd_audit(db, state, tid, reply_pipe_name, rest);
        }
        "WATCH" | "watch" => {
            cmd_watch(state, tid, reply_pipe_name, rest);
        }
        "UNWATCH" | "unwatch" => {
            cmd_unwatch(state, tid, reply_pipe_name, rest);
        }
        _ => {
            let _ = send_line(reply_pipe_name, tid, "ERR unknown_command");
        }
    }
}

fn cmd_hello(state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let pipe = reply_pipe(reply_pipe_name, tid);
    if pipe == 0 || pipe == u32::MAX {
        return;
    }
    let Some(uid) = uid_for_tid(tid) else {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        return;
    };
    let mut name = rest.trim();
    if name.is_empty() {
        name = if uid == 0 { "service" } else { "app" };
    }
    if !is_valid_client_name(name) {
        send_line(reply_pipe_name, tid, "ERR invalid_client_name");
        return;
    }
    let mut resp = String::from("OK hello ");
    push_u32(&mut resp, uid as u32);
    if send_line(reply_pipe_name, tid, &resp) {
        state.set_client(tid, reply_pipe_name, pipe, uid, name);
    }
}

fn cmd_mkdir(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let Some((scope, logical_path, canonical_path, actor_uid, actor_name, owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, rest)
    else {
        return;
    };

    if !can_write(scope, actor_uid, owner_uid) || libopen::types::is_guarded(&logical_path) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "mkdir",
            scope,
            &logical_path,
            "forbidden",
            "",
            0,
        );
        return;
    }

    if !ensure_parent_dirs(
        db,
        state,
        scope,
        owner_uid,
        actor_uid,
        &logical_path,
        &actor_name,
    ) {
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "mkdir",
            scope,
            &logical_path,
            "persist_failed",
            "parents",
            0,
        );
        return;
    }

    let now = now_ms();
    let (entry, changed) = state.upsert_dir(
        scope,
        owner_uid,
        &canonical_path,
        &logical_path,
        actor_uid,
        &actor_name,
        now,
    );
    if changed && schema::persist_entry(db, &entry).is_err() {
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "mkdir",
            scope,
            &logical_path,
            "persist_failed",
            "",
            entry.version,
        );
        return;
    }

    let mut resp = String::from("OK mkdir ");
    resp.push_str(scope_name(scope));
    resp.push(' ');
    resp.push_str(&entry.logical_path);
    resp.push(' ');
    push_u64(&mut resp, entry.version);
    resp.push(' ');
    push_u64(&mut resp, entry.updated_at);
    send_line(reply_pipe_name, tid, &resp);

    audit_deferred(
        state,
        db,
        actor_uid,
        owner_uid,
        &actor_name,
        tid,
        "mkdir",
        scope,
        &logical_path,
        "ok",
        "",
        entry.version,
    );
    if changed {
        emit_change_events(state, &entry, "mkdir");
    }
}

fn cmd_register(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let mut parts = rest.splitn(4, ' ');
    let Some(scope_raw) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_register");
        return;
    };
    let Some(namespace) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_register");
        return;
    };
    let Some(version_raw) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_register");
        return;
    };
    let manifest_text = parts.next().unwrap_or("");

    let Some((scope, requested_owner_uid)) = parse_scope_spec(scope_raw) else {
        send_line(reply_pipe_name, tid, "ERR invalid_scope");
        return;
    };
    if !is_valid_logical_path(namespace) || namespace.is_empty() {
        send_line(reply_pipe_name, tid, "ERR invalid_namespace");
        return;
    }
    let Some(schema_version) = parse_u32(version_raw) else {
        send_line(reply_pipe_name, tid, "ERR invalid_schema_version");
        return;
    };

    let Some(actor_uid) = registered_uid(state, tid, reply_pipe_name) else {
        return;
    };
    let actor_name = String::from(state.client_name(tid, reply_pipe_name));
    let owner_uid = owner_uid_for_scope(scope, actor_uid, requested_owner_uid);
    if !can_write(scope, actor_uid, owner_uid) || libopen::types::is_guarded_namespace(namespace) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "register",
            scope,
            namespace,
            "forbidden",
            "",
            0,
        );
        return;
    }

    // Programs register at each start. Most of the time nothing is new.
    let registration = Registration {
        scope, owner_uid, schema_version,
        namespace: String::from(namespace),
        manifest: String::from(manifest_text),
    };
    if let Some(applied_version) = state.registered(&registration) {
        send_registered(tid, reply_pipe_name, &registration, applied_version);
        return;
    }

    let original_entries = state.entries.clone();
    let losses_before = state.losses;

    let namespace_root = canonical_path(scope, owner_uid, namespace);
    if !ensure_parent_dirs(
        db,
        state,
        scope,
        owner_uid,
        actor_uid,
        namespace,
        &actor_name,
    ) {
        rollback_register(db, state, original_entries, false);
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "register",
            scope,
            namespace,
            "persist_failed",
            "parents",
            0,
        );
        return;
    }
    let now = now_ms();
    let (root_entry, root_changed) = state.upsert_dir(
        scope,
        owner_uid,
        &namespace_root,
        namespace,
        actor_uid,
        &actor_name,
        now,
    );
    if root_changed {
        if let Err(err) = schema::persist_entry_deferred(db, &root_entry) {
            anyos_std::println!(
                "confd: REGISTER persist namespace_root '{}' failed: {}",
                namespace,
                err
            );
            rollback_register(db, state, original_entries, false);
            send_line(reply_pipe_name, tid, "ERR persist_failed");
            audit(
                state,
                db,
                actor_uid,
                owner_uid,
                &actor_name,
                tid,
                "register",
                scope,
                namespace,
                "persist_failed",
                "namespace_root",
                root_entry.version,
            );
            return;
        }
    }

    let stored = schema::load_schema(db, scope, owner_uid, namespace);
    let mut applied_version = stored.applied_version;

    let mut persist_failed = false;
    let mut persist_failed_detail = "";

    for op in manifest_text.split(';') {
        if persist_failed {
            break;
        }
        if op.is_empty() {
            continue;
        }
        let mut fields = op.split('|');
        match fields.next() {
            Some("D") => {
                let Some(rel_path) = fields.next() else {
                    continue;
                };
                if !is_valid_logical_path(rel_path) {
                    continue;
                }
                let full_path = join_namespace(namespace, rel_path);
                if !ensure_parent_dirs(
                    db,
                    state,
                    scope,
                    owner_uid,
                    actor_uid,
                    &full_path,
                    &actor_name,
                ) {
                    persist_failed = true;
                    persist_failed_detail = "dir_parents";
                    continue;
                }
                let canonical = canonical_path(scope, owner_uid, &full_path);
                let (entry, changed) = state.upsert_dir(
                    scope,
                    owner_uid,
                    &canonical,
                    &full_path,
                    actor_uid,
                    &actor_name,
                    now_ms(),
                );
                if changed {
                    if let Err(err) = schema::persist_entry_deferred(db, &entry) {
                        anyos_std::println!(
                            "confd: REGISTER persist dir '{}' failed: {}",
                            full_path,
                            err
                        );
                        persist_failed = true;
                        persist_failed_detail = "dir";
                    }
                }
            }
            Some("K") => {
                let Some(rel_path) = fields.next() else {
                    continue;
                };
                let Some(value_type) = fields.next() else {
                    continue;
                };
                let Some(raw_value) = fields.next() else {
                    continue;
                };
                if !is_valid_logical_path(rel_path) {
                    continue;
                }
                let Some(value) = decode_value(value_type, raw_value) else {
                    continue;
                };
                let full_path = join_namespace(namespace, rel_path);
                let canonical = canonical_path(scope, owner_uid, &full_path);
                if state.find_entry(&canonical).is_some() {
                    continue;
                }
                if !ensure_parent_dirs(
                    db,
                    state,
                    scope,
                    owner_uid,
                    actor_uid,
                    &full_path,
                    &actor_name,
                ) {
                    persist_failed = true;
                    persist_failed_detail = "default_parents";
                    continue;
                }
                let (entry, _) = state.upsert_value(
                    scope,
                    owner_uid,
                    &canonical,
                    &full_path,
                    value,
                    actor_uid,
                    &actor_name,
                    now_ms(),
                );
                if let Err(err) = schema::persist_entry_deferred(db, &entry) {
                    anyos_std::println!(
                        "confd: REGISTER persist default '{}' failed: {}",
                        full_path,
                        err
                    );
                    persist_failed = true;
                    persist_failed_detail = "default";
                }
            }
            Some("M") => {
                let Some(step_version_raw) = fields.next() else {
                    continue;
                };
                let Some(rel_path) = fields.next() else {
                    continue;
                };
                let Some(value_type) = fields.next() else {
                    continue;
                };
                let Some(raw_value) = fields.next() else {
                    continue;
                };
                let Some(step_version) = parse_u32(step_version_raw) else {
                    continue;
                };
                if step_version <= applied_version || step_version > schema_version {
                    continue;
                }
                if !is_valid_logical_path(rel_path) {
                    continue;
                }
                let Some(value) = decode_value(value_type, raw_value) else {
                    continue;
                };
                let full_path = join_namespace(namespace, rel_path);
                if !ensure_parent_dirs(
                    db,
                    state,
                    scope,
                    owner_uid,
                    actor_uid,
                    &full_path,
                    &actor_name,
                ) {
                    persist_failed = true;
                    persist_failed_detail = "migration_parents";
                    continue;
                }
                let canonical = canonical_path(scope, owner_uid, &full_path);
                let (entry, _) = state.upsert_value(
                    scope,
                    owner_uid,
                    &canonical,
                    &full_path,
                    value,
                    actor_uid,
                    &actor_name,
                    now_ms(),
                );
                if let Err(err) = schema::persist_entry_deferred(db, &entry) {
                    anyos_std::println!(
                        "confd: REGISTER persist migration set '{}' failed: {}",
                        full_path,
                        err
                    );
                    persist_failed = true;
                    persist_failed_detail = "migration_set";
                    continue;
                }
                applied_version = step_version;
            }
            Some("X") => {
                let Some(step_version_raw) = fields.next() else {
                    continue;
                };
                let Some(rel_path) = fields.next() else {
                    continue;
                };
                let Some(step_version) = parse_u32(step_version_raw) else {
                    continue;
                };
                if step_version <= applied_version || step_version > schema_version {
                    continue;
                }
                if !is_valid_logical_path(rel_path) {
                    continue;
                }
                let full_path = join_namespace(namespace, rel_path);
                if !delete_registry_subtree(db, state, scope, owner_uid, &full_path) {
                    persist_failed = true;
                    persist_failed_detail = "migration_delete";
                    continue;
                }
                applied_version = step_version;
            }
            Some("R") => {
                let Some(step_version_raw) = fields.next() else {
                    continue;
                };
                let Some(from_rel) = fields.next() else {
                    continue;
                };
                let Some(to_rel) = fields.next() else {
                    continue;
                };
                let Some(step_version) = parse_u32(step_version_raw) else {
                    continue;
                };
                if step_version <= applied_version || step_version > schema_version {
                    continue;
                }
                if !is_valid_logical_path(from_rel) || !is_valid_logical_path(to_rel) {
                    continue;
                }
                let from_full = join_namespace(namespace, from_rel);
                let to_full = join_namespace(namespace, to_rel);
                if !rename_registry_subtree(
                    db,
                    state,
                    scope,
                    owner_uid,
                    actor_uid,
                    &actor_name,
                    &from_full,
                    &to_full,
                ) {
                    persist_failed = true;
                    persist_failed_detail = "migration_rename";
                    continue;
                }
                applied_version = step_version;
            }
            Some("C") => {
                let Some(step_version_raw) = fields.next() else {
                    continue;
                };
                let Some(from_rel) = fields.next() else {
                    continue;
                };
                let Some(to_rel) = fields.next() else {
                    continue;
                };
                let Some(step_version) = parse_u32(step_version_raw) else {
                    continue;
                };
                if step_version <= applied_version || step_version > schema_version {
                    continue;
                }
                // Never registered before: the defaults above are current, there
                // is no older setting to carry over.
                if applied_version == 0 {
                    continue;
                }
                if !is_valid_logical_path(from_rel) || !is_valid_logical_path(to_rel) {
                    continue;
                }
                let from_full = join_namespace(namespace, from_rel);
                let to_full = join_namespace(namespace, to_rel);
                if !copy_registry_subtree(
                    db,
                    state,
                    scope,
                    owner_uid,
                    actor_uid,
                    &actor_name,
                    &from_full,
                    &to_full,
                ) {
                    persist_failed = true;
                    persist_failed_detail = "migration_copy";
                    continue;
                }
                applied_version = step_version;
            }
            _ => {}
        }
    }

    if persist_failed {
        rollback_register(db, state, original_entries, false);
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "register",
            scope,
            namespace,
            "persist_failed",
            persist_failed_detail,
            schema_version as u64,
        );
        return;
    }

    if applied_version < schema_version {
        applied_version = schema_version;
    }
    // The same program as before the last start of the computer.
    if stored.schema_version == schema_version
        && stored.applied_version == applied_version
        && stored.manifest == manifest_text
        && state.entries.len() == original_entries.len()
        && state.losses == losses_before
    {
        send_registered(tid, reply_pipe_name, &registration, applied_version);
        state.remember(registration, applied_version);
        return;
    }
    if let Err(err) = schema::persist_schema_deferred(
        db,
        scope,
        owner_uid,
        namespace,
        schema_version,
        applied_version,
        manifest_text,
        now_ms(),
        &actor_name,
    ) {
        anyos_std::println!(
            "confd: REGISTER persist schema '{}' failed: {}",
            namespace,
            err
        );
        rollback_register(db, state, original_entries, false);
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "register",
            scope,
            namespace,
            "persist_failed",
            "",
            schema_version as u64,
        );
        return;
    }

    send_registered(tid, reply_pipe_name, &registration, applied_version);
    state.remember(registration, applied_version);

    audit_deferred(
        state,
        db,
        actor_uid,
        owner_uid,
        &actor_name,
        tid,
        "register",
        scope,
        namespace,
        "ok",
        "",
        schema_version as u64,
    );
}

/// Reads the file types of bundles again. Everybody may ask for that: what is
/// stored comes from the bundles and never from the request.
fn cmd_refresh(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, path: &str) {
    let Some(actor_uid) = registered_uid(state, tid, reply_pipe_name) else {
        return;
    };
    let changes = match files::refresh(db, state, actor_uid, path) {
        Ok(changes) => changes,
        Err(reason) => {
            send_line(reply_pipe_name, tid, &format!("ERR {reason}"));
            return;
        }
    };
    let mut resp = String::from("OK refresh ");
    push_u32(&mut resp, changes);
    send_line(reply_pipe_name, tid, &resp);
}

fn send_registered(tid: u32, reply_pipe_name: &str, registration: &Registration, applied_version: u32) {
    let resp = alloc::format!(
        "OK register {} {} {} {}",
        scope_name(registration.scope), registration.namespace, registration.schema_version, applied_version,
    );
    send_line(reply_pipe_name, tid, &resp);
}

fn cmd_set(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let mut parts = rest.splitn(4, ' ');
    let Some(scope_name_raw) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_set");
        return;
    };
    let Some(path) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_set");
        return;
    };
    let Some(type_name) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_set");
        return;
    };
    let Some(raw_value) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_set");
        return;
    };

    let meta = format!("{} {}", scope_name_raw, path);
    let Some((scope, logical_path, canonical_path, actor_uid, actor_name, owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, &meta)
    else {
        return;
    };
    if !can_write(scope, actor_uid, owner_uid) || libopen::types::is_guarded(&logical_path) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "set",
            scope,
            &logical_path,
            "forbidden",
            "",
            0,
        );
        return;
    }

    let Some(value) = decode_value(type_name, raw_value) else {
        send_line(reply_pipe_name, tid, "ERR invalid_value");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "set",
            scope,
            &logical_path,
            "invalid_value",
            type_name,
            0,
        );
        return;
    };

    if !ensure_parent_dirs(
        db,
        state,
        scope,
        owner_uid,
        actor_uid,
        &logical_path,
        &actor_name,
    ) {
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "set",
            scope,
            &logical_path,
            "persist_failed",
            "parents",
            0,
        );
        return;
    }

    let now = now_ms();
    let (entry, changed) = state.upsert_value(
        scope,
        owner_uid,
        &canonical_path,
        &logical_path,
        value,
        actor_uid,
        &actor_name,
        now,
    );
    if changed && schema::persist_entry(db, &entry).is_err() {
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "set",
            scope,
            &logical_path,
            "persist_failed",
            "",
            entry.version,
        );
        return;
    }

    let mut resp = String::from("OK set ");
    resp.push_str(scope_name(scope));
    resp.push(' ');
    resp.push_str(&entry.logical_path);
    resp.push(' ');
    push_u64(&mut resp, entry.version);
    resp.push(' ');
    push_u64(&mut resp, entry.updated_at);
    send_line(reply_pipe_name, tid, &resp);

    audit(
        state,
        db,
        actor_uid,
        owner_uid,
        &actor_name,
        tid,
        "set",
        scope,
        &logical_path,
        "ok",
        "",
        entry.version,
    );
    if changed {
        emit_change_events(state, &entry, "set");
    }
}

/// Store several values of one hive with a single write to the disk. Either all
/// of them are stored or none. `rest` is the scope and `path|type|value`
/// fields, separated by semicolons.
fn cmd_set_all(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let (scope_raw, list) = split_first_word(rest);
    let Some((scope, requested_owner_uid)) = parse_scope_spec(scope_raw) else {
        send_line(reply_pipe_name, tid, "ERR invalid_scope");
        return;
    };
    let mut values = Vec::new();
    for item in list.split(';') {
        let mut fields = item.splitn(3, '|');
        let (Some(path), Some(kind), Some(raw)) = (fields.next(), fields.next(), fields.next()) else {
            send_line(reply_pipe_name, tid, "ERR invalid_set");
            return;
        };
        if path.is_empty() || !is_valid_logical_path(path) {
            send_line(reply_pipe_name, tid, "ERR invalid_path");
            return;
        }
        let Some(value) = decode_value(kind, raw) else {
            send_line(reply_pipe_name, tid, "ERR invalid_value");
            return;
        };
        values.push((path, value));
    }

    let Some(actor_uid) = registered_uid(state, tid, reply_pipe_name) else {
        return;
    };
    let actor_name = String::from(state.client_name(tid, reply_pipe_name));
    let owner_uid = owner_uid_for_scope(scope, actor_uid, requested_owner_uid);
    if !can_write(scope, actor_uid, owner_uid) || values.iter().any(|(path, _)| libopen::types::is_guarded(path)) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        audit(
            state, db, actor_uid, owner_uid, &actor_name, tid, "set", scope, values[0].0,
            "forbidden", "", 0,
        );
        return;
    }

    let original_entries = state.entries.clone();
    let first = values[0].0;
    let mut changes = Vec::new();
    for (path, value) in values {
        let stored = ensure_parent_dirs(db, state, scope, owner_uid, actor_uid, path, &actor_name) && {
            let canonical = canonical_path(scope, owner_uid, path);
            let (entry, changed) = state.upsert_value(
                scope, owner_uid, &canonical, path, value, actor_uid, &actor_name, now_ms(),
            );
            let stored = !changed || schema::persist_entry_deferred(db, &entry).is_ok();
            if changed {
                changes.push(entry);
            }
            stored
        };
        if !stored {
            // Nothing has reached the disk. Restore the rows in memory, too.
            state.entries = original_entries;
            for entry in &changes {
                let _ = match state.find_entry(&entry.canonical_path) {
                    Some(old) => schema::persist_entry_deferred(db, old),
                    None => schema::delete_entry_deferred(db, &entry.canonical_path),
                };
            }
            send_line(reply_pipe_name, tid, "ERR persist_failed");
            audit(
                state, db, actor_uid, owner_uid, &actor_name, tid, "set", scope, first,
                "persist_failed", "", 0,
            );
            return;
        }
    }
    for entry in &changes {
        audit_deferred(
            state, db, actor_uid, owner_uid, &actor_name, tid, "set", scope, &entry.logical_path,
            "ok", "", entry.version,
        );
    }
    if !changes.is_empty() {
        let _ = db.flush();
    }

    let mut resp = String::from("OK setall ");
    resp.push_str(scope_name(scope));
    resp.push(' ');
    push_u32(&mut resp, changes.len() as u32);
    send_line(reply_pipe_name, tid, &resp);
    for entry in &changes {
        emit_change_events(state, entry, "set");
    }
}

fn cmd_get(state: &ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let Some((scope, _logical_path, canonical_path, _actor_uid, _actor_name, _owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, rest)
    else {
        return;
    };
    let Some(entry) = state.find_entry(&canonical_path) else {
        send_line(reply_pipe_name, tid, "ERR not_found");
        return;
    };
    send_line(
        reply_pipe_name,
        tid,
        &format_entry_line("ITEM", scope, entry),
    );
}

fn cmd_del(db: &Database, state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let Some((scope, logical_path, canonical_path, actor_uid, actor_name, owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, rest)
    else {
        return;
    };
    if !can_write(scope, actor_uid, owner_uid) || libopen::types::is_guarded(&logical_path) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "del",
            scope,
            &logical_path,
            "forbidden",
            "",
            0,
        );
        return;
    }

    let Some(old_entry) = state.remove_entry(&canonical_path) else {
        send_line(reply_pipe_name, tid, "ERR not_found");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "del",
            scope,
            &logical_path,
            "not_found",
            "",
            0,
        );
        return;
    };

    if schema::delete_entry(db, &canonical_path).is_err() {
        state.entries.push(old_entry);
        send_line(reply_pipe_name, tid, "ERR persist_failed");
        audit(
            state,
            db,
            actor_uid,
            owner_uid,
            &actor_name,
            tid,
            "del",
            scope,
            &logical_path,
            "persist_failed",
            "",
            0,
        );
        return;
    }

    let version = old_entry.version.saturating_add(1);
    let updated_at = now_ms();
    let mut resp = String::from("OK del ");
    resp.push_str(scope_name(scope));
    resp.push(' ');
    resp.push_str(&logical_path);
    resp.push(' ');
    push_u64(&mut resp, version);
    resp.push(' ');
    push_u64(&mut resp, updated_at);
    send_line(reply_pipe_name, tid, &resp);

    audit(
        state,
        db,
        actor_uid,
        owner_uid,
        &actor_name,
        tid,
        "del",
        scope,
        &logical_path,
        "ok",
        "",
        version,
    );
    emit_delete_events(
        state,
        scope,
        &logical_path,
        &canonical_path,
        version,
        updated_at,
    );
}

fn cmd_list(state: &ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let Some((scope, _logical_path, canonical_path, _actor_uid, _actor_name, _owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, rest)
    else {
        return;
    };
    let items = state.list_prefix(&canonical_path);
    for entry in &items {
        if !send_line(
            reply_pipe_name,
            tid,
            &format_entry_line("ITEM", scope, entry),
        ) {
            anyos_std::println!(
                "confd: LIST tid={} reply='{}' failed while sending ITEM '{}'",
                tid,
                reply_pipe_name,
                entry.logical_path
            );
            return;
        }
    }
    if !send_line(reply_pipe_name, tid, "END") {
        anyos_std::println!(
            "confd: LIST tid={} reply='{}' failed while sending END",
            tid,
            reply_pipe_name
        );
        return;
    }
}

fn cmd_list_children(state: &ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let Some((scope, _logical_path, canonical_path, _actor_uid, _actor_name, _owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, rest)
    else {
        return;
    };
    let items = state.list_direct_children(&canonical_path);
    for entry in &items {
        if !send_line(
            reply_pipe_name,
            tid,
            &format_entry_line("ITEM", scope, entry),
        ) {
            anyos_std::println!(
                "confd: LISTCHILDREN tid={} reply='{}' failed while sending ITEM '{}'",
                tid,
                reply_pipe_name,
                entry.logical_path
            );
            return;
        }
    }
    if !send_line(reply_pipe_name, tid, "END") {
        anyos_std::println!(
            "confd: LISTCHILDREN tid={} reply='{}' failed while sending END",
            tid,
            reply_pipe_name
        );
        return;
    }
}

fn cmd_audit(db: &Database, state: &ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let mut parts = rest.split_whitespace();
    let Some(scope_token) = parts.next() else {
        send_line(reply_pipe_name, tid, "ERR invalid_audit");
        return;
    };
    let path = parts.next().unwrap_or("");
    let limit = parts
        .next()
        .and_then(parse_u32)
        .unwrap_or(100)
        .max(1)
        .min(500);

    if !is_valid_logical_path(path) {
        send_line(reply_pipe_name, tid, "ERR invalid_path");
        return;
    }

    let Some((scope, requested_owner_uid)) = parse_scope_spec(scope_token) else {
        send_line(reply_pipe_name, tid, "ERR invalid_scope");
        return;
    };
    let Some(actor_uid) = registered_uid(state, tid, reply_pipe_name) else {
        return;
    };
    let owner_uid = owner_uid_for_scope(scope, actor_uid, requested_owner_uid);
    if !can_read(scope, actor_uid, owner_uid) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        return;
    }

    let entries = schema::query_audit(db, scope, owner_uid, path, limit);
    for entry in &entries {
        send_line(reply_pipe_name, tid, &format_audit_line(entry));
    }
    send_line(reply_pipe_name, tid, "END");
}

fn cmd_watch(state: &mut ConfState, tid: u32, reply_pipe_name: &str, rest: &str) {
    let Some((scope, _logical_path, canonical_path, _actor_uid, _actor_name, _owner_uid)) =
        parse_scope_and_path(state, tid, reply_pipe_name, rest)
    else {
        return;
    };
    let watch_id = state.add_watch(tid, reply_pipe_name, scope, &canonical_path);
    if watch_id == 0 {
        send_line(reply_pipe_name, tid, "ERR watch_limit");
        return;
    }
    let mut resp = String::from("OK watch ");
    push_u32(&mut resp, watch_id);
    send_line(reply_pipe_name, tid, &resp);
}

fn cmd_unwatch(state: &mut ConfState, tid: u32, reply_pipe_name: &str, raw_id: &str) {
    let Some(watch_id) = parse_u32(raw_id) else {
        send_line(reply_pipe_name, tid, "ERR invalid_watch_id");
        return;
    };
    if !state.remove_watch(tid, reply_pipe_name, watch_id) {
        send_line(reply_pipe_name, tid, "ERR not_found");
        return;
    }
    let mut resp = String::from("OK unwatch ");
    push_u32(&mut resp, watch_id);
    send_line(reply_pipe_name, tid, &resp);
}

fn parse_scope_and_path(
    state: &ConfState,
    tid: u32,
    reply_pipe_name: &str,
    rest: &str,
) -> Option<(Scope, String, String, u16, String, u16)> {
    let (scope_token, path) = split_first_word(rest);
    let (scope, requested_owner_uid) = match parse_scope_spec(scope_token) {
        Some(v) => v,
        None => {
            send_line(reply_pipe_name, tid, "ERR invalid_scope");
            return None;
        }
    };
    if !is_valid_logical_path(path) {
        send_line(reply_pipe_name, tid, "ERR invalid_path");
        return None;
    }
    let actor_uid = registered_uid(state, tid, reply_pipe_name)?;
    let actor_name = String::from(state.client_name(tid, reply_pipe_name));
    let owner_uid = owner_uid_for_scope(scope, actor_uid, requested_owner_uid);
    if !can_read(scope, actor_uid, owner_uid) {
        send_line(reply_pipe_name, tid, "ERR forbidden");
        return None;
    }
    let logical_path = String::from(path);
    let canonical_path = canonical_path(scope, owner_uid, &logical_path);
    Some((
        scope,
        logical_path,
        canonical_path,
        actor_uid,
        actor_name,
        owner_uid,
    ))
}

pub(crate) fn ensure_parent_dirs(
    db: &Database,
    state: &mut ConfState,
    scope: Scope,
    owner_uid: u16,
    actor_uid: u16,
    logical_path: &str,
    actor_name: &str,
) -> bool {
    let mut current = String::new();
    let mut segments = logical_path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .peekable();
    while let Some(segment) = segments.next() {
        if segments.peek().is_none() {
            break;
        }
        if segment.is_empty() {
            continue;
        }
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(segment);
        let canonical = canonical_path(scope, owner_uid, &current);
        if state.find_entry(&canonical).is_some() {
            continue;
        }
        let now = now_ms();
        let (entry, _) = state.upsert_dir(
            scope, owner_uid, &canonical, &current, actor_uid, actor_name, now,
        );
        if schema::persist_entry_deferred(db, &entry).is_err() {
            return false;
        }
    }
    true
}

pub(crate) fn delete_registry_subtree(
    db: &Database,
    state: &mut ConfState,
    scope: Scope,
    owner_uid: u16,
    logical_path: &str,
) -> bool {
    let canonical = canonical_path(scope, owner_uid, logical_path);
    let entries = collect_subtree_entries(state, &canonical);
    for entry in entries {
        state.remove_entry(&entry.canonical_path);
        if schema::delete_entry_deferred(db, &entry.canonical_path).is_err() {
            return false;
        }
    }
    true
}

fn rename_registry_subtree(
    db: &Database,
    state: &mut ConfState,
    scope: Scope,
    owner_uid: u16,
    actor_uid: u16,
    actor_name: &str,
    from_logical_path: &str,
    to_logical_path: &str,
) -> bool {
    if from_logical_path == to_logical_path {
        return true;
    }

    let from_canonical = canonical_path(scope, owner_uid, from_logical_path);
    let entries = collect_subtree_entries(state, &from_canonical);
    if entries.is_empty() {
        return true;
    }

    if !ensure_parent_dirs(
        db,
        state,
        scope,
        owner_uid,
        actor_uid,
        to_logical_path,
        actor_name,
    ) || !delete_registry_subtree(db, state, scope, owner_uid, to_logical_path)
    {
        return false;
    }

    for entry in &entries {
        state.remove_entry(&entry.canonical_path);
        if schema::delete_entry_deferred(db, &entry.canonical_path).is_err() {
            return false;
        }
    }

    let now = now_ms();
    for entry in entries {
        let moved = remap_entry(
            entry,
            scope,
            owner_uid,
            actor_uid,
            actor_name,
            now,
            from_logical_path,
            to_logical_path,
        );
        state.entries.push(moved.clone());
        if schema::persist_entry_deferred(db, &moved).is_err() {
            return false;
        }
    }
    true
}

fn copy_registry_subtree(
    db: &Database,
    state: &mut ConfState,
    scope: Scope,
    owner_uid: u16,
    actor_uid: u16,
    actor_name: &str,
    from_logical_path: &str,
    to_logical_path: &str,
) -> bool {
    if from_logical_path == to_logical_path {
        return true;
    }

    let from_canonical = canonical_path(scope, owner_uid, from_logical_path);
    let entries = collect_subtree_entries(state, &from_canonical);
    if entries.is_empty() {
        return true;
    }

    if !ensure_parent_dirs(
        db,
        state,
        scope,
        owner_uid,
        actor_uid,
        to_logical_path,
        actor_name,
    ) || !delete_registry_subtree(db, state, scope, owner_uid, to_logical_path)
    {
        return false;
    }

    let now = now_ms();
    for entry in entries {
        let copied = remap_entry(
            entry,
            scope,
            owner_uid,
            actor_uid,
            actor_name,
            now,
            from_logical_path,
            to_logical_path,
        );
        state.entries.push(copied.clone());
        if schema::persist_entry_deferred(db, &copied).is_err() {
            return false;
        }
    }
    true
}

fn collect_subtree_entries(state: &ConfState, canonical_prefix: &str) -> Vec<RegistryEntry> {
    let mut entries = state.list_prefix(canonical_prefix);
    entries.retain(|entry| path_matches_prefix(&entry.canonical_path, canonical_prefix));
    entries.sort_by(|a, b| b.canonical_path.len().cmp(&a.canonical_path.len()));
    entries
}

fn remap_entry(
    mut entry: RegistryEntry,
    scope: Scope,
    owner_uid: u16,
    actor_uid: u16,
    actor_name: &str,
    now: u64,
    from_logical_path: &str,
    to_logical_path: &str,
) -> RegistryEntry {
    let suffix = entry
        .logical_path
        .strip_prefix(from_logical_path)
        .unwrap_or("");

    let mut new_logical_path = String::from(to_logical_path);
    new_logical_path.push_str(suffix);

    entry.scope = scope;
    entry.owner_uid = owner_uid;
    entry.logical_path = new_logical_path.clone();
    entry.canonical_path = canonical_path(scope, owner_uid, &new_logical_path);
    entry.writer_uid = actor_uid;
    entry.writer_name.clear();
    entry.writer_name.push_str(actor_name);
    entry.version = entry.version.saturating_add(1);
    entry.updated_at = now;
    entry
}

pub(crate) fn emit_change_events(state: &mut ConfState, entry: &RegistryEntry, action: &str) {
    let watchers = state.matching_watch_ids(entry.scope, &entry.canonical_path);
    if watchers.is_empty() {
        return;
    }

    let (type_name, value_str) = encode_value(entry.value.as_ref());
    for (tid, reply_pipe_name, watch_id, scope) in watchers {
        let mut msg = String::from("EVENT ");
        push_u32(&mut msg, watch_id);
        msg.push(' ');
        msg.push_str(action);
        msg.push(' ');
        msg.push_str(scope_name(scope));
        msg.push(' ');
        msg.push_str(&entry.logical_path);
        msg.push(' ');
        msg.push_str(kind_name(entry.kind));
        msg.push(' ');
        msg.push_str(type_name);
        msg.push(' ');
        msg.push_str(&value_str);
        msg.push(' ');
        push_u64(&mut msg, entry.version);
        msg.push(' ');
        push_u64(&mut msg, entry.updated_at);
        if !send_line(&reply_pipe_name, tid, &msg) {
            state.remove_client(tid, &reply_pipe_name);
        }
    }
}

fn emit_delete_events(
    state: &mut ConfState,
    scope: Scope,
    logical_path: &str,
    canonical_path: &str,
    version: u64,
    updated_at: u64,
) {
    let watchers = state.matching_watch_ids(scope, canonical_path);
    if watchers.is_empty() {
        return;
    }

    for (tid, reply_pipe_name, watch_id, event_scope) in watchers {
        let mut msg = String::from("EVENT ");
        push_u32(&mut msg, watch_id);
        msg.push_str(" delete ");
        msg.push_str(scope_name(event_scope));
        msg.push(' ');
        msg.push_str(logical_path);
        msg.push_str(" value none - ");
        push_u64(&mut msg, version);
        msg.push(' ');
        push_u64(&mut msg, updated_at);
        if !send_line(&reply_pipe_name, tid, &msg) {
            state.remove_client(tid, &reply_pipe_name);
        }
    }
}

fn rollback_register(
    db: &Database,
    state: &mut ConfState,
    original_entries: Vec<RegistryEntry>,
    tx_started: bool,
) {
    state.entries = original_entries;
    state.losses += 1;
    if tx_started {
        let _ = db.exec("ROLLBACK");
    }
}

fn audit(
    state: &mut ConfState,
    db: &Database,
    actor_uid: u16,
    owner_uid: u16,
    actor_name: &str,
    tid: u32,
    action: &str,
    scope: Scope,
    logical_path: &str,
    status: &str,
    detail: &str,
    version: u64,
) {
    let seq = state.next_audit_seq;
    state.next_audit_seq = state.next_audit_seq.saturating_add(1);
    schema::append_audit(
        db,
        seq,
        actor_uid,
        owner_uid,
        actor_name,
        tid,
        action,
        scope,
        logical_path,
        status,
        detail,
        version,
        now_ms(),
    );
}

fn audit_deferred(
    state: &mut ConfState,
    db: &Database,
    actor_uid: u16,
    owner_uid: u16,
    actor_name: &str,
    tid: u32,
    action: &str,
    scope: Scope,
    logical_path: &str,
    status: &str,
    detail: &str,
    version: u64,
) {
    let seq = state.next_audit_seq;
    state.next_audit_seq = state.next_audit_seq.saturating_add(1);
    schema::append_audit_deferred(
        db,
        seq,
        actor_uid,
        owner_uid,
        actor_name,
        tid,
        action,
        scope,
        logical_path,
        status,
        detail,
        version,
        now_ms(),
    );
}

fn parse_scope_spec(raw: &str) -> Option<(Scope, Option<u16>)> {
    match raw {
        "system" | "SYSTEM" => Some((Scope::System, None)),
        "user" | "USER" => Some((Scope::User, None)),
        _ => {
            if let Some(uid_raw) = raw
                .strip_prefix("user@")
                .or_else(|| raw.strip_prefix("USER@"))
            {
                return u16::try_from(parse_u32(uid_raw)?)
                    .ok()
                    .map(|uid| (Scope::User, Some(uid)));
            }
            None
        }
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::System => "system",
        Scope::User => "user",
    }
}

fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Directory => "dir",
        NodeKind::Value => "value",
    }
}

fn can_read(scope: Scope, actor_uid: u16, owner_uid: u16) -> bool {
    match scope {
        Scope::System => true,
        Scope::User => actor_uid == 0 || actor_uid == owner_uid,
    }
}

fn can_write(scope: Scope, actor_uid: u16, owner_uid: u16) -> bool {
    match scope {
        Scope::System => actor_uid == 0,
        Scope::User => actor_uid == 0 || actor_uid == owner_uid,
    }
}

fn owner_uid_for_scope(scope: Scope, actor_uid: u16, requested_owner_uid: Option<u16>) -> u16 {
    match scope {
        Scope::System => 0,
        Scope::User => requested_owner_uid.unwrap_or(actor_uid),
    }
}

pub(crate) fn canonical_path(scope: Scope, uid: u16, logical_path: &str) -> String {
    let mut out = String::new();
    match scope {
        Scope::System => out.push_str("system"),
        Scope::User => {
            out.push_str("user/");
            push_u32(&mut out, uid as u32);
        }
    }
    if !logical_path.is_empty() {
        out.push('/');
        out.push_str(logical_path);
    }
    out
}

fn join_namespace(namespace: &str, rel_path: &str) -> String {
    if rel_path.is_empty() {
        return String::from(namespace);
    }
    let mut out = String::from(namespace);
    out.push('/');
    out.push_str(rel_path);
    out
}

fn path_matches_prefix(path: &str, prefix: &str) -> bool {
    if path == prefix {
        return true;
    }

    if let Some(rest) = path.strip_prefix(prefix) {
        return rest.starts_with('/');
    }

    false
}

fn format_entry_line(prefix: &str, scope: Scope, entry: &RegistryEntry) -> String {
    let (type_name, value_str) = encode_value(entry.value.as_ref());
    let mut line = String::from(prefix);
    line.push(' ');
    line.push_str(scope_name(scope));
    line.push(' ');
    line.push_str(&entry.logical_path);
    line.push(' ');
    line.push_str(kind_name(entry.kind));
    line.push(' ');
    line.push_str(type_name);
    line.push(' ');
    line.push_str(&value_str);
    line.push(' ');
    push_u64(&mut line, entry.version);
    line.push(' ');
    push_u64(&mut line, entry.updated_at);
    line
}

fn format_audit_line(entry: &schema::AuditEntry) -> String {
    let mut line = String::from("AUDIT ");
    push_u64(&mut line, entry.seq);
    line.push(' ');
    push_u32(&mut line, entry.actor_uid as u32);
    line.push(' ');
    push_u32(&mut line, entry.owner_uid as u32);
    line.push(' ');
    line.push_str(&escape_value(&entry.actor_name));
    line.push(' ');
    push_u32(&mut line, entry.tid);
    line.push(' ');
    line.push_str(&escape_value(&entry.action));
    line.push(' ');
    line.push_str(scope_name(entry.scope));
    line.push(' ');
    line.push_str(&entry.logical_path);
    line.push(' ');
    line.push_str(&escape_value(&entry.status));
    line.push(' ');
    line.push_str(&escape_value(&entry.detail));
    line.push(' ');
    push_u64(&mut line, entry.version);
    line.push(' ');
    push_u64(&mut line, entry.at_ms);
    line
}

fn encode_value(value: Option<&ConfValue>) -> (&'static str, String) {
    match value {
        Some(ConfValue::String(s)) => ("string", escape_value(s)),
        Some(ConfValue::Int(v)) => ("int", format!("{}", *v)),
        Some(ConfValue::Bool(v)) => (
            "bool",
            if *v {
                String::from("1")
            } else {
                String::from("0")
            },
        ),
        Some(ConfValue::ExternalRef(path)) => ("external_ref", escape_value(path)),
        None => ("none", String::from("-")),
    }
}

fn decode_value(type_name: &str, raw_value: &str) -> Option<ConfValue> {
    match type_name {
        "string" | "STRING" => Some(ConfValue::String(unescape_value(raw_value))),
        "int" | "INT" => parse_i64(raw_value).map(ConfValue::Int),
        "bool" | "BOOL" => match raw_value {
            "1" | "true" | "TRUE" => Some(ConfValue::Bool(true)),
            "0" | "false" | "FALSE" => Some(ConfValue::Bool(false)),
            _ => None,
        },
        "external_ref" | "EXTERNAL_REF" => Some(ConfValue::ExternalRef(unescape_value(raw_value))),
        _ => None,
    }
}

fn uid_for_tid(tid: u32) -> Option<u16> {
    identity::live_uid(&anyos_std::sys::threads()?, tid)
}

fn registered_uid(state: &ConfState, tid: u32, name: &str) -> Option<u16> {
    let client = state
        .clients
        .iter()
        .find(|c| c.tid == tid && c.reply_pipe_name == name);
    if let Some(client) = client {
        if identity::matches_registration(
            client.uid,
            client.reply_pipe_id,
            uid_for_tid(tid),
            reply_pipe(name, tid),
        ) {
            return Some(client.uid);
        }
    }
    send_line(name, tid, "ERR forbidden");
    None
}

pub(crate) fn now_ms() -> u64 {
    anyos_std::sys::uptime_ms() as u64
}

fn is_valid_client_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(
            |b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'/' | b'_' | b'-'),
        )
}

fn is_valid_logical_path(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    if path.starts_with('/') || path.ends_with('/') || path.contains("//") {
        return false;
    }
    path.split('/').all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'+'))
    })
}

fn reply_pipe(name: &str, tid: u32) -> u32 {
    if name.is_empty() {
        anyos_std::ipc::pipe_open(&format!("confd-{}", tid))
    } else {
        anyos_std::ipc::pipe_open(name)
    }
}

fn send_line(reply_pipe_name: &str, tid: u32, line: &str) -> bool {
    let reply_pipe = reply_pipe(reply_pipe_name, tid);
    if reply_pipe == 0 || reply_pipe == u32::MAX {
        return false;
    }
    let mut msg = String::from(line);
    msg.push('\n');
    let written = anyos_std::ipc::pipe_write(reply_pipe, msg.as_bytes());
    written != 0 && written != u32::MAX
}

fn split_first_word(input: &str) -> (&str, &str) {
    let trimmed = input.trim();
    if let Some(pos) = trimmed.find(' ') {
        (&trimmed[..pos], trimmed[pos + 1..].trim())
    } else {
        (trimmed, "")
    }
}

fn parse_u32(raw: &str) -> Option<u32> {
    if raw.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for b in raw.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(value)
}

fn parse_i64(raw: &str) -> Option<i64> {
    if raw.is_empty() {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut idx = 0usize;
    let mut negative = false;
    if bytes[0] == b'-' {
        negative = true;
        idx = 1;
    }
    if idx >= bytes.len() {
        return None;
    }
    let mut value = 0i64;
    while idx < bytes.len() {
        let b = bytes[idx];
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((b - b'0') as i64)?;
        idx += 1;
    }
    Some(if negative { -value } else { value })
}

fn push_u32(out: &mut String, value: u32) {
    out.push_str(format!("{}", value).as_str());
}

fn push_u64(out: &mut String, value: u64) {
    out.push_str(format!("{}", value).as_str());
}
