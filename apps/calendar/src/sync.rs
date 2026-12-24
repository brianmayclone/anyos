//! Background synchronisation worker (CalDAV + ICS subscriptions).
//!
//! The UI thread queues [`Job`]s; one worker thread processes them and posts
//! [`Outcome`]s that the UI drains from a timer. Network I/O never blocks the UI.
use crate::caldav::{self, Creds};
use crate::date::Tz;
use crate::ics;
use crate::model::*;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};

/// What to push for one event resource.
pub struct Push {
    pub uid: String,
    pub href: String,
    pub etag: String,
    pub ics: String,
    pub delete: bool,
}

pub struct Known {
    pub href: String,
    pub etag: String,
}

pub enum Job {
    Accounts(bool),
    Sync {
        cal: Calendar,
        tz: Tz,
        pushes: Vec<Push>,
        known: Vec<Known>,
    },
    Discover {
        url: String,
        user: String,
        pass: String,
        /// Access token for OAuth sign-ins (then `user`/`pass` are unused).
        bearer: String,
    },
}

pub struct Remote {
    pub href: String,
    pub etag: String,
    pub events: Vec<Event>,
}

pub enum Outcome {
    Accounts(Result<Vec<libaccounts::Account>, String>, bool),
    Microsoft { cal: u32, result: Result<Vec<Event>, String> },
    Synced {
        cal: u32,
        ctag: String,
        /// `None` when the collection tag is unchanged.
        remote: Option<Vec<Remote>>,
        /// (uid, new href, new etag) for successful uploads.
        pushed: Vec<(String, String, String)>,
        /// uids deleted on the server.
        deleted: Vec<String>,
        /// Whole-calendar replacement (ICS feeds).
        replace: bool,
        warnings: Vec<String>,
    },
    Failed { cal: u32, message: String },
    Discovered(Result<Vec<caldav::Found>, String>),
}

struct Lock(AtomicBool);
impl Lock {
    const fn new() -> Self {
        Lock(AtomicBool::new(false))
    }
    fn with<R>(&self, f: impl FnOnce() -> R) -> R {
        while self.0.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            anyos_std::process::yield_cpu();
        }
        let r = f();
        self.0.store(false, Ordering::Release);
        r
    }
}

static LOCK: Lock = Lock::new();
static mut JOBS: Vec<Job> = Vec::new();
static mut DONE: Vec<Outcome> = Vec::new();
static RUNNING: AtomicBool = AtomicBool::new(false);
static mut WORKER: Option<anyos_std::process::Thread> = None;

#[allow(static_mut_refs)]
pub fn submit(job: Job) {
    LOCK.with(|| unsafe { JOBS.push(job) });
    start_worker();
}

#[allow(static_mut_refs)]
pub fn drain() -> Vec<Outcome> {
    // Reap a finished worker so its stack is released.
    unsafe {
        if !RUNNING.load(Ordering::Acquire) {
            if let Some(mut w) = WORKER.take() {
                if w.try_join().is_none() {
                    WORKER = Some(w);
                }
            }
        }
    }
    LOCK.with(|| unsafe { core::mem::take(&mut DONE) })
}

#[allow(static_mut_refs)]
pub fn busy() -> bool {
    RUNNING.load(Ordering::Acquire) || LOCK.with(|| unsafe { !JOBS.is_empty() })
}

#[allow(static_mut_refs)]
fn start_worker() {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    unsafe {
        if let Some(w) = WORKER.take() {
            drop(w); // already finished, joins immediately
        }
        match anyos_std::process::Thread::spawn_with_stack(worker, 512 * 1024, "calendar-sync") {
            Ok(t) => WORKER = Some(t),
            Err(_) => RUNNING.store(false, Ordering::Release),
        }
    }
}

#[allow(static_mut_refs)]
fn worker() {
    loop {
        let job = LOCK.with(|| unsafe { if JOBS.is_empty() { None } else { Some(JOBS.remove(0)) } });
        let Some(job) = job else {
            // Re-check under the flag to avoid losing a job queued while exiting.
            RUNNING.store(false, Ordering::Release);
            if LOCK.with(|| unsafe { JOBS.is_empty() }) || RUNNING.swap(true, Ordering::AcqRel) {
                return;
            }
            continue;
        };
        let out = run(job);
        LOCK.with(|| unsafe { DONE.push(out) });
    }
}

fn run(job: Job) -> Outcome {
    match job {
        Job::Accounts(force) => Outcome::Accounts(libaccounts::list(libaccounts::Service::Calendar), force),
        Job::Discover { url, user, pass, bearer } => {
            Outcome::Discovered(caldav::discover(&url, &Creds { user: &user, pass: &pass, bearer: &bearer }))
        }
        Job::Sync { cal, tz, pushes, known } => {
            if cal.kind == Kind::Microsoft {
                let access = match libaccounts::access_token(&cal.url, libaccounts::Service::Calendar) {
                    Ok(pair) => pair,
                    Err(message) => return Outcome::Failed { cal: cal.id, message },
                };
                return Outcome::Microsoft {
                    cal: cal.id,
                    result: crate::graph::fetch(cal.id, tz, crate::data::today(), &access),
                };
            }
            let token = if cal.oauth {
                match crate::oauth::access_token(&cal.user, &cal.pass) {
                    Ok(t) => t,
                    Err(m) => return Outcome::Failed { cal: cal.id, message: m },
                }
            } else {
                String::new()
            };
            let c = if cal.oauth {
                Creds { user: "", pass: "", bearer: &token }
            } else {
                Creds { user: &cal.user, pass: &cal.pass, bearer: "" }
            };
            match cal.kind {
                Kind::Ics => match caldav::fetch_ics(&cal.url, &c) {
                    Ok(text) => {
                        let events = ics::parse(&text, tz);
                        let remote = events
                            .into_iter()
                            .map(|e| Remote { href: String::new(), etag: String::new(), events: alloc::vec![e] })
                            .collect();
                        Outcome::Synced {
                            cal: cal.id,
                            ctag: String::new(),
                            remote: Some(remote),
                            pushed: Vec::new(),
                            deleted: Vec::new(),
                            replace: true,
                            warnings: Vec::new(),
                        }
                    }
                    Err(m) => Outcome::Failed { cal: cal.id, message: m },
                },
                Kind::CalDav => sync_caldav(&cal, tz, pushes, known, &c),
                Kind::Microsoft => unreachable!(),
                Kind::Local => Outcome::Failed { cal: cal.id, message: "Local calendars are not synchronised".into() },
            }
        }
    }
}

fn sync_caldav(cal: &Calendar, tz: Tz, pushes: Vec<Push>, known: Vec<Known>, c: &Creds) -> Outcome {
    let mut pushed = Vec::new();
    let mut deleted = Vec::new();
    let mut warnings = Vec::new();
    for p in pushes {
        if p.delete {
            match caldav::delete(&p.href, &p.etag, c) {
                Ok(()) => deleted.push(p.uid),
                Err(e) => warnings.push(format!("Delete failed: {}", e)),
            }
        } else {
            let href = if p.href.is_empty() {
                format!("{}/{}.ics", cal.url.trim_end_matches('/'), p.uid.replace(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_' && ch != '@' && ch != '.', "_"))
            } else {
                p.href.clone()
            };
            match caldav::put(&href, &p.ics, &p.etag, c) {
                Ok(etag) => pushed.push((p.uid, href, etag)),
                Err(e) => warnings.push(format!("Upload failed: {}", e)),
            }
        }
    }
    let new_ctag = caldav::ctag(&cal.url, c).unwrap_or_default();
    let changed_locally = !pushed.is_empty() || !deleted.is_empty();
    let unchanged = !new_ctag.is_empty() && new_ctag == cal.ctag && !changed_locally && !known.is_empty();
    if unchanged {
        return Outcome::Synced { cal: cal.id, ctag: new_ctag, remote: None, pushed, deleted, replace: false, warnings };
    }
    match caldav::fetch_all(&cal.url, c) {
        Ok(res) => {
            let mut remote = Vec::new();
            for r in res {
                let events = ics::parse(&r.ics, tz);
                if !events.is_empty() {
                    remote.push(Remote { href: r.href, etag: r.etag, events });
                }
            }
            // The tag moved because of our own uploads: read it again so we don't refetch next time.
            let ctag = caldav::ctag(&cal.url, c).unwrap_or(new_ctag);
            Outcome::Synced { cal: cal.id, ctag, remote: Some(remote), pushed, deleted, replace: false, warnings }
        }
        Err(m) => Outcome::Failed { cal: cal.id, message: m },
    }
}

// ── Glue between Data and the worker ─────────────────────────────────────────

use crate::data::{now, Data};

/// Queue a synchronisation of calendar `cal_id` (no-op for local calendars).
pub fn request(data: &Data, cal_id: u32) {
    let Some(cal) = data.cal(cal_id) else { return };
    if cal.kind == Kind::Local {
        return;
    }
    let tz = Tz(anyos_std::timezone::system());
    let zone = anyos_std::timezone::system_id();
    let stamp = anyos_std::timezone::now_utc().div_euclid(60);
    let mut pushes = Vec::new();
    let mut known = Vec::new();
    if cal.kind == Kind::CalDav && !cal.readonly {
        let mut seen: Vec<&str> = Vec::new();
        for e in data.events.iter().filter(|e| e.cal == cal_id) {
            if !e.href.is_empty() {
                known.push(Known { href: e.href.clone(), etag: e.etag.clone() });
            }
            if !e.dirty || seen.contains(&e.uid.as_str()) {
                continue;
            }
            seen.push(&e.uid);
            let group: Vec<&Event> = data.events.iter().filter(|g| g.uid == e.uid && g.cal == cal_id && !g.deleted).collect();
            let master = data.events.iter().find(|g| g.uid == e.uid && g.rid.is_none());
            let (href, etag) = master.map(|m| (m.href.clone(), m.etag.clone())).unwrap_or_default();
            if group.is_empty() {
                if !href.is_empty() {
                    pushes.push(Push { uid: e.uid.clone(), href, etag, ics: String::new(), delete: true });
                }
            } else {
                let text = ics::write(&group, tz, &zone, stamp);
                pushes.push(Push { uid: e.uid.clone(), href, etag, ics: text, delete: false });
            }
        }
    } else {
        for e in data.events.iter().filter(|e| e.cal == cal_id && !e.href.is_empty()) {
            known.push(Known { href: e.href.clone(), etag: e.etag.clone() });
        }
    }
    submit(Job::Sync { cal: cal.clone(), tz, pushes, known });
}

/// Merge a worker result into `data`. Returns a status message for the UI.
pub fn apply(data: &mut Data, out: Outcome) -> Option<String> {
    match out {
        Outcome::Accounts(Err(message), _) => Some(message),
        Outcome::Accounts(Ok(accounts), force) => {
            let removed: Vec<_> = data.calendars.iter().filter(|c| c.kind == Kind::Microsoft &&
                !accounts.iter().any(|a| a.id == c.url)).map(|c| c.id).collect();
            for id in removed { data.remove_calendar(id); }
            for account in accounts {
                let id = match data.calendars.iter().find(|c| c.kind == Kind::Microsoft && c.url == account.id) {
                    Some(_) if !force => continue,
                    Some(c) => c.id,
                    None => {
                        let mut cal = Calendar::local(0, &account.email, crate::data::PALETTE[0]);
                        cal.kind = Kind::Microsoft;
                        cal.url = account.id;
                        cal.user = account.email;
                        cal.readonly = true;
                        data.add_calendar(cal)
                    }
                };
                request(data, id);
            }
            None
        }
        Outcome::Microsoft { cal, result } => {
            data.cal(cal).filter(|c| c.kind == Kind::Microsoft)?;
            match result {
                Err(message) => Some(message),
                Ok(mut events) => {
                    data.events.retain(|e| e.cal != cal);
                    data.events.append(&mut events);
                    if let Some(c) = data.calendars.iter_mut().find(|c| c.id == cal) {
                        c.last_sync = now();
                    }
                    data.changed = true;
                    None
                }
            }
        }
        Outcome::Failed { cal, message } => {
            let name = data.cal(cal).map(|c| c.name.clone()).unwrap_or_default();
            Some(format!("{}: {}", name, message))
        }
        Outcome::Discovered(_) => None,
        Outcome::Synced { cal, ctag, remote, pushed, deleted, replace, warnings } => {
            for (uid, href, etag) in pushed {
                for e in data.events.iter_mut().filter(|e| e.uid == uid && e.cal == cal) {
                    e.href = href.clone();
                    e.etag = etag.clone();
                    e.dirty = false;
                }
            }
            for uid in deleted {
                data.events.retain(|e| !(e.uid == uid && e.cal == cal));
            }
            if let Some(remote) = remote {
                if replace {
                    data.events.retain(|e| e.cal != cal);
                    for r in remote {
                        for mut e in r.events {
                            e.cal = cal;
                            e.dirty = false;
                            data.events.push(e);
                        }
                    }
                } else {
                    merge_caldav(data, cal, remote);
                }
            }
            if let Some(c) = data.calendars.iter_mut().find(|c| c.id == cal) {
                c.ctag = ctag;
                c.last_sync = now();
            }
            data.changed = true;
            let name = data.cal(cal).map(|c| c.name.clone()).unwrap_or_default();
            warnings.into_iter().next().map(|w| format!("{}: {}", name, w))
        }
    }
}

fn merge_caldav(data: &mut Data, cal: u32, remote: Vec<Remote>) {
    // Resources that vanished on the server were deleted elsewhere (unless we still owe an upload).
    data.events.retain(|e| {
        e.cal != cal || e.href.is_empty() || e.dirty || remote.iter().any(|r| r.href == e.href)
    });
    for r in remote {
        let uid = match r.events.first() {
            Some(e) => e.uid.clone(),
            None => continue,
        };
        let pending = data.events.iter().any(|e| e.cal == cal && e.uid == uid && e.dirty);
        if pending {
            // Local edit wins; adopt the server's ETag so the next PUT overwrites it.
            for e in data.events.iter_mut().filter(|e| e.cal == cal && e.uid == uid) {
                e.href = r.href.clone();
                e.etag = r.etag.clone();
            }
            continue;
        }
        data.events.retain(|e| !(e.cal == cal && e.uid == uid));
        for mut e in r.events {
            e.cal = cal;
            e.href = r.href.clone();
            e.etag = r.etag.clone();
            e.dirty = false;
            data.events.push(e);
        }
    }
}
