//! Application data: calendars, events, settings and JSON persistence.
use crate::date::*;
use crate::model::*;
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

pub const PALETTE: [u32; 10] = [
    0xFF4285F4, 0xFF0B8043, 0xFFE67C73, 0xFFF4511E, 0xFFF6BF26, 0xFF8E24AA, 0xFF039BE5, 0xFF616161,
    0xFF33B679, 0xFFD50000,
];

/// (label, tz rule, IANA id written to servers)
pub const ZONES: [(&str, Tz, &str); 10] = [
    ("UTC", Tz::Utc, "UTC"),
    ("Europe/Zurich, Berlin (CET/CEST)", Tz::CentralEurope, "Europe/Zurich"),
    ("UTC-8 (US Pacific)", Tz::Fixed(-480), "UTC"),
    ("UTC-5 (US Eastern)", Tz::Fixed(-300), "UTC"),
    ("UTC+0 fixed", Tz::Fixed(0), "UTC"),
    ("UTC+2 fixed", Tz::Fixed(120), "UTC"),
    ("UTC+3 fixed", Tz::Fixed(180), "UTC"),
    ("UTC+5:30 (India)", Tz::Fixed(330), "UTC"),
    ("UTC+8 (China, Singapore)", Tz::Fixed(480), "UTC"),
    ("UTC+9 (Japan)", Tz::Fixed(540), "UTC"),
];

pub struct Data {
    pub calendars: Vec<Calendar>,
    pub events: Vec<Event>,
    pub next_cal: u32,
    pub zone: usize,
    pub uid_counter: u32,
    pub path: String,
    pub changed: bool,
}

/// Current local time in minutes since the epoch (RTC is treated as local time).
pub fn now() -> i64 {
    let mut b = [0u8; 8];
    anyos_std::sys::time(&mut b);
    let y = b[0] as i32 | (b[1] as i32) << 8;
    make(y, b[2].max(1) as u32, b[3].max(1) as u32, b[4] as u32, b[5] as u32)
}

pub fn today() -> i64 {
    day_of(now())
}

impl Data {
    pub fn tz(&self) -> Tz {
        ZONES[self.zone.min(ZONES.len() - 1)].1
    }
    pub fn tzid(&self) -> &'static str {
        ZONES[self.zone.min(ZONES.len() - 1)].2
    }

    pub fn new_uid(&mut self) -> String {
        self.uid_counter = self.uid_counter.wrapping_add(1);
        let up = anyos_std::sys::uptime_ms();
        format!("{:x}{:x}{:x}@anyos-calendar", now(), up, self.uid_counter)
    }

    pub fn cal(&self, id: u32) -> Option<&Calendar> {
        self.calendars.iter().find(|c| c.id == id)
    }

    pub fn color_of(&self, id: u32) -> u32 {
        self.cal(id).map(|c| c.color).unwrap_or(0xFF4285F4)
    }

    /// First writable calendar, used as default for new events.
    pub fn default_cal(&self) -> u32 {
        self.calendars
            .iter()
            .find(|c| !c.readonly && c.visible)
            .or_else(|| self.calendars.iter().find(|c| !c.readonly))
            .map(|c| c.id)
            .unwrap_or(1)
    }

    pub fn add_calendar(&mut self, mut c: Calendar) -> u32 {
        c.id = self.next_cal;
        self.next_cal += 1;
        let id = c.id;
        self.calendars.push(c);
        self.changed = true;
        id
    }

    /// Set the password / refresh token of a calendar and put it into the
    /// keyring. Returns false when the keyring is unavailable: the secret then
    /// only lives in memory until the app exits (never in `calendar.json`).
    pub fn set_secret(&mut self, id: u32, secret: &str) -> bool {
        let ok = crate::secrets::store(id, secret);
        if let Some(c) = self.calendars.iter_mut().find(|c| c.id == id) {
            c.pass = secret.into();
            c.legacy_plain = false;
        }
        self.changed = true;
        ok
    }

    pub fn remove_calendar(&mut self, id: u32) {
        self.calendars.retain(|c| c.id != id);
        crate::secrets::delete(id);
        self.events.retain(|e| e.cal != id);
        self.changed = true;
    }

    /// Occurrences of visible, non-deleted events within `[from_day, to_day)`, sorted by start.
    pub fn occurrences(&self, from_day: i64, to_day: i64) -> Vec<Occ> {
        let mut out = Vec::new();
        for (i, e) in self.events.iter().enumerate() {
            if e.deleted || !self.cal(e.cal).is_some_and(|c| c.visible) {
                continue;
            }
            let hidden: Vec<i64> = if e.rid.is_none() && !e.rule.is_none() {
                self.events.iter().filter(|o| o.uid == e.uid && !o.deleted).filter_map(|o| o.rid).collect()
            } else {
                Vec::new()
            };
            expand(i, e, from_day, to_day, &hidden, &mut out);
        }
        out.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
        out
    }

    pub fn event_index(&self, uid: &str) -> Option<usize> {
        self.events.iter().position(|e| e.uid == uid && e.rid.is_none())
    }

    /// Insert or replace an event and flag it for upload.
    pub fn upsert(&mut self, mut ev: Event) {
        ev.dirty = self.cal(ev.cal).is_some_and(|c| c.kind == Kind::CalDav);
        if let Some(i) = self.events.iter().position(|e| e.uid == ev.uid && e.rid == ev.rid) {
            // Keep server identity of the existing copy.
            if ev.href.is_empty() {
                ev.href = self.events[i].href.clone();
                ev.etag = self.events[i].etag.clone();
            }
            self.events[i] = ev;
        } else {
            self.events.push(ev);
        }
        self.changed = true;
    }

    /// Replace one instance of a series by an override and flag the resource for upload.
    pub fn upsert_override(&mut self, ov: Event) {
        self.upsert(ov);
    }

    /// Delete a single instance of a series.
    pub fn exclude(&mut self, uid: &str, day: i64) {
        if let Some(m) = exclude_occurrence(&mut self.events, uid, day) {
            let caldav = self.cal(self.events[m].cal).is_some_and(|c| c.kind == Kind::CalDav);
            self.events[m].dirty = caldav;
            self.changed = true;
        }
    }

    pub fn delete_event(&mut self, idx: usize) {
        if idx >= self.events.len() {
            return;
        }
        let uid = self.events[idx].uid.clone();
        let remote = self.events[idx].href.is_empty() == false;
        if remote {
            // Keep a tombstone so the next sync removes it on the server.
            for e in self.events.iter_mut().filter(|e| e.uid == uid) {
                e.deleted = true;
                e.dirty = true;
            }
        } else {
            self.events.retain(|e| e.uid != uid);
        }
        self.changed = true;
    }

    // ── Persistence ──────────────────────────────────────────────────────

    pub fn load(path: String) -> Data {
        let mut d = Data {
            calendars: Vec::new(),
            events: Vec::new(),
            next_cal: 1,
            zone: if matches!(anyos_std::i18n::lang(), "de" | "gsw" | "fr" | "it") { 1 } else { 0 },
            uid_counter: 0,
            path,
            changed: false,
        };
        let text = anyos_std::fs::read_to_string(&d.path).unwrap_or_default();
        if let Ok(root) = Value::parse(&text) {
            d.next_cal = root["next_cal"].as_i64().unwrap_or(1).max(1) as u32;
            d.zone = root["zone"].as_i64().map(|z| z as usize).unwrap_or(d.zone).min(ZONES.len() - 1);
            if let Some(arr) = root["calendars"].as_array() {
                for c in arr {
                    let id = c["id"].as_i64().unwrap_or(0) as u32;
                    let legacy: String = c["pass"].as_str().unwrap_or("").into();
                    let mut pass = crate::secrets::load(id).unwrap_or_default();
                    let mut legacy_plain = false;
                    if pass.is_empty() && !legacy.is_empty() {
                        // Migrate a plaintext password from an older version.
                        pass = legacy;
                        if crate::secrets::store(id, &pass) {
                            d.changed = true;
                        } else {
                            legacy_plain = true;
                        }
                    }
                    d.calendars.push(Calendar {
                        id,
                        name: c["name"].as_str().unwrap_or("").into(),
                        color: c["color"].as_i64().unwrap_or(0xFF4285F4) as u32,
                        visible: c["visible"].as_bool().unwrap_or(true),
                        kind: match c["kind"].as_str().unwrap_or("local") {
                            "caldav" => Kind::CalDav,
                            "ics" => Kind::Ics,
                            "microsoft" => Kind::Microsoft,
                            _ => Kind::Local,
                        },
                        url: c["url"].as_str().unwrap_or("").into(),
                        user: c["user"].as_str().unwrap_or("").into(),
                        pass,
                        oauth: c["oauth"].as_bool().unwrap_or(false),
                        legacy_plain,
                        readonly: c["kind"].as_str() == Some("microsoft") || c["readonly"].as_bool().unwrap_or(false),
                        ctag: c["ctag"].as_str().unwrap_or("").into(),
                        last_sync: c["last_sync"].as_i64().unwrap_or(0),
                    });
                }
            }
            if let Some(arr) = root["events"].as_array() {
                for e in arr {
                    let mut ev = Event::new(
                        e["uid"].as_str().unwrap_or("").into(),
                        e["cal"].as_i64().unwrap_or(0) as u32,
                        e["start"].as_i64().unwrap_or(0),
                        e["end"].as_i64().unwrap_or(0),
                        e["allday"].as_bool().unwrap_or(false),
                    );
                    ev.title = e["title"].as_str().unwrap_or("").into();
                    ev.location = e["loc"].as_str().unwrap_or("").into();
                    ev.notes = e["notes"].as_str().unwrap_or("").into();
                    ev.reminder = e["rem"].as_i64().unwrap_or(-1) as i32;
                    ev.href = e["href"].as_str().unwrap_or("").into();
                    ev.etag = e["etag"].as_str().unwrap_or("").into();
                    ev.dirty = e["dirty"].as_bool().unwrap_or(false);
                    ev.deleted = e["deleted"].as_bool().unwrap_or(false);
                    ev.rid = e["rid"].as_i64();
                    ev.tzid = e["tzid"].as_str().unwrap_or("").into();
                    if let Some(x) = e["ex"].as_array() {
                        ev.exdates = x.iter().filter_map(|v| v.as_i64()).collect();
                    }
                    if let Some(x) = e["extra"].as_array() {
                        ev.extra = x.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                    }
                    let r = &e["rule"];
                    ev.rule = Rule {
                        freq: match r["f"].as_i64().unwrap_or(0) {
                            1 => Freq::Daily,
                            2 => Freq::Weekly,
                            3 => Freq::Monthly,
                            4 => Freq::Yearly,
                            _ => Freq::None,
                        },
                        interval: r["i"].as_i64().unwrap_or(1).max(1) as u32,
                        count: r["c"].as_i64().unwrap_or(0) as u32,
                        until: r["u"].as_i64().unwrap_or(i64::MAX),
                        byday: r["d"].as_i64().unwrap_or(0) as u8,
                        raw: r["raw"].as_str().unwrap_or("").into(),
                    };
                    if !ev.uid.is_empty() {
                        d.events.push(ev);
                    }
                }
            }
        }
        if d.calendars.is_empty() {
            d.add_calendar(Calendar::local(0, "Personal", PALETTE[0]));
            d.changed = true;
        }
        d
    }

    pub fn save(&mut self) {
        let mut root = Value::new_object();
        root.set("next_cal", (self.next_cal as i64).into());
        root.set("zone", (self.zone as i64).into());
        let mut cals = Value::new_array();
        for c in &self.calendars {
            let mut o = Value::new_object();
            o.set("id", (c.id as i64).into());
            o.set("name", c.name.as_str().into());
            o.set("color", (c.color as i64).into());
            o.set("visible", c.visible.into());
            o.set("kind", match c.kind { Kind::Local => "local", Kind::CalDav => "caldav", Kind::Ics => "ics", Kind::Microsoft => "microsoft" }.into());
            o.set("url", c.url.as_str().into());
            o.set("user", c.user.as_str().into());
            if c.legacy_plain {
                // Only until the keyring accepts it (see `load`).
                o.set("pass", c.pass.as_str().into());
            }
            if c.oauth {
                o.set("oauth", true.into());
            }
            o.set("readonly", c.readonly.into());
            o.set("ctag", c.ctag.as_str().into());
            o.set("last_sync", c.last_sync.into());
            cals.push(o);
        }
        root.set("calendars", cals);
        let mut evs = Value::new_array();
        for e in &self.events {
            // Subscribed feeds are re-downloaded; do not persist them.
            if self.cal(e.cal).is_some_and(|c| c.kind == Kind::Ics) {
                continue;
            }
            let mut o = Value::new_object();
            o.set("uid", e.uid.as_str().into());
            o.set("cal", (e.cal as i64).into());
            o.set("title", e.title.as_str().into());
            o.set("loc", e.location.as_str().into());
            o.set("notes", e.notes.as_str().into());
            o.set("start", e.start.into());
            o.set("end", e.end.into());
            o.set("allday", e.all_day.into());
            o.set("rem", (e.reminder as i64).into());
            o.set("href", e.href.as_str().into());
            o.set("etag", e.etag.as_str().into());
            o.set("dirty", e.dirty.into());
            o.set("deleted", e.deleted.into());
            if let Some(r) = e.rid {
                o.set("rid", r.into());
            }
            if !e.tzid.is_empty() {
                o.set("tzid", e.tzid.as_str().into());
            }
            if !e.exdates.is_empty() {
                let mut a = Value::new_array();
                for d in &e.exdates {
                    a.push((*d).into());
                }
                o.set("ex", a);
            }
            if !e.extra.is_empty() {
                let mut a = Value::new_array();
                for l in &e.extra {
                    a.push(l.as_str().into());
                }
                o.set("extra", a);
            }
            if !e.rule.is_none() {
                let mut r = Value::new_object();
                r.set("f", match e.rule.freq { Freq::Daily => 1i64, Freq::Weekly => 2, Freq::Monthly => 3, Freq::Yearly => 4, Freq::None => 0 }.into());
                r.set("i", (e.rule.interval as i64).into());
                r.set("c", (e.rule.count as i64).into());
                r.set("u", e.rule.until.into());
                r.set("d", (e.rule.byday as i64).into());
                if !e.rule.raw.is_empty() {
                    r.set("raw", e.rule.raw.as_str().into());
                }
                o.set("rule", r);
            }
            evs.push(o);
        }
        root.set("events", evs);
        let tmp = format!("{}.tmp", self.path);
        let json = root.to_json_string();
        if anyos_std::fs::write_bytes(&tmp, json.as_bytes()).is_ok() {
            let _ = anyos_std::fs::unlink(&self.path);
            let _ = anyos_std::fs::rename(&tmp, &self.path);
        }
        self.changed = false;
    }
}

pub fn data_path() -> String {
    let mut buf = [0u8; 256];
    let n = anyos_std::env::get("HOME", &mut buf);
    let home = if n == u32::MAX || n == 0 { "/tmp" } else { core::str::from_utf8(&buf[..n as usize]).unwrap_or("/tmp") };
    let dir = format!("{}/.calendar", home);
    let _ = anyos_std::fs::mkdir(&dir);
    format!("{}/calendar.json", dir)
}
