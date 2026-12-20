//! Pure port history model: which ports were checked on which host and
//! when a port was open. No I/O and no OS calls, so it is unit-testable on
//! the host (see tests/anysonar_port_log.rs).
//!
//! Design rules:
//! * A port that was open even once is remembered forever (until the user
//!   clears the history), even if later scans find it closed.
//! * Closed/filtered ports are only kept as compact ranges ("checked"), so
//!   a full 1-65535 scan of many hosts stays small.
//! * The per-port event list only records state *changes* and is bounded.
use alloc::{string::String, vec::Vec};

pub const MAX_HOSTS: usize = 2048;
pub const MAX_EVENTS: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Open,
    Closed,
    Filtered,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Closed => "closed",
            State::Filtered => "filtered",
        }
    }
    pub fn from_name(s: &str) -> Option<State> {
        match s {
            "open" => Some(State::Open),
            "closed" => Some(State::Closed),
            "filtered" => Some(State::Filtered),
            _ => None,
        }
    }
}

/// Sorted, merged, inclusive port ranges.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct PortSet {
    ranges: Vec<(u16, u16)>,
}

impl PortSet {
    pub const fn new() -> Self {
        PortSet { ranges: Vec::new() }
    }
    pub fn contains(&self, port: u16) -> bool {
        match self.ranges.binary_search_by(|&(a, b)| {
            if port < a {
                core::cmp::Ordering::Greater
            } else if port > b {
                core::cmp::Ordering::Less
            } else {
                core::cmp::Ordering::Equal
            }
        }) {
            Ok(_) => true,
            Err(_) => false,
        }
    }
    pub fn insert(&mut self, port: u16) {
        let i = self
            .ranges
            .partition_point(|&(_, b)| (b as u32) + 1 < port as u32);
        if i < self.ranges.len() && self.ranges[i].0 as u32 <= port as u32 + 1 {
            let r = &mut self.ranges[i];
            r.0 = r.0.min(port);
            r.1 = r.1.max(port);
            // Merge with following ranges that now touch.
            while i + 1 < self.ranges.len()
                && self.ranges[i + 1].0 as u32 <= self.ranges[i].1 as u32 + 1
            {
                let next = self.ranges.remove(i + 1);
                self.ranges[i].1 = self.ranges[i].1.max(next.1);
            }
        } else {
            self.ranges.insert(i, (port, port));
        }
    }
    /// Add every port of `other`.
    pub fn merge(&mut self, other: &PortSet) {
        for &(a, b) in &other.ranges {
            for p in a..=b {
                self.insert(p);
            }
        }
    }
    /// Compact text such as "22,80,1000-1024".
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (i, &(a, b)) in self.ranges.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_u32(&mut out, a as u32);
            if b != a {
                out.push('-');
                push_u32(&mut out, b as u32);
            }
        }
        out
    }
    /// Inverse of `to_text`; invalid parts are ignored.
    pub fn from_text(s: &str) -> PortSet {
        let mut set = PortSet::new();
        for part in s.split(',').filter(|p| !p.is_empty()) {
            let (a, b) = match part.split_once('-') {
                Some((a, b)) => (a.parse::<u16>().ok(), b.parse::<u16>().ok()),
                None => {
                    let p = part.parse::<u16>().ok();
                    (p, p)
                }
            };
            if let (Some(a), Some(b)) = (a, b) {
                if a != 0 && a <= b {
                    // Bounded by 65535 ports; ranges are merged on insert.
                    for p in a..=b {
                        set.insert(p);
                    }
                }
            }
        }
        set
    }
}

fn push_u32(out: &mut String, mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    if n == 0 {
        out.push('0');
        return;
    }
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub at: String,
    pub state: State,
}

/// A port that was seen open at least once.
#[derive(Clone, Debug)]
pub struct PortLog {
    pub port: u16,
    pub udp: bool,
    pub first_open: String,
    pub last_open: String,
    pub open_count: u32,
    pub last_state: State,
    pub last_checked: String,
    pub service: String,
    pub banner: String,
    /// State changes, oldest first, at most `MAX_EVENTS`.
    pub events: Vec<Event>,
}

#[derive(Clone, Debug, Default)]
pub struct HostLog<A = [u8; 4]> {
    pub ip: A,
    pub first_scan: String,
    pub last_scan: String,
    pub scans: u32,
    pub tcp_checked: PortSet,
    pub udp_checked: PortSet,
    pub ports: Vec<PortLog>,
}

impl<A: Copy + Eq> HostLog<A> {
    fn new(ip: A, now: &str) -> HostLog<A> {
        HostLog {
            ip,
            first_scan: String::from(now),
            last_scan: String::from(now),
            scans: 0,
            tcp_checked: PortSet::new(),
            udp_checked: PortSet::new(),
            ports: Vec::new(),
        }
    }
    fn set(&self, udp: bool) -> &PortSet {
        if udp {
            &self.udp_checked
        } else {
            &self.tcp_checked
        }
    }
    fn set_mut(&mut self, udp: bool) -> &mut PortSet {
        if udp {
            &mut self.udp_checked
        } else {
            &mut self.tcp_checked
        }
    }
    pub fn find(&self, port: u16, udp: bool) -> Option<&PortLog> {
        self.ports.iter().find(|p| p.port == port && p.udp == udp)
    }
}

#[derive(Default, Clone)]
pub struct Log<A = [u8; 4]> {
    pub hosts: Vec<HostLog<A>>,
}

impl<A: Copy + Eq> Log<A> {
    pub const fn new() -> Log<A> {
        Log { hosts: Vec::new() }
    }

    pub fn host(&self, ip: A) -> Option<&HostLog<A>> {
        self.hosts.iter().find(|h| h.ip == ip)
    }

    fn host_mut(&mut self, ip: A, now: &str) -> Option<&mut HostLog<A>> {
        if let Some(i) = self.hosts.iter().position(|h| h.ip == ip) {
            return Some(&mut self.hosts[i]);
        }
        if self.hosts.len() >= MAX_HOSTS {
            // Evict the least interesting host: no open ports first, then oldest.
            let victim = self
                .hosts
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (!a.ports.is_empty(), a.last_scan.as_str())
                        .cmp(&(!b.ports.is_empty(), b.last_scan.as_str()))
                })
                .map(|(i, _)| i)?;
            if !self.hosts[victim].ports.is_empty() {
                return None; // Full of hosts with findings: never drop those silently.
            }
            self.hosts.remove(victim);
        }
        self.hosts.push(HostLog::new(ip, now));
        self.hosts.last_mut()
    }

    /// Note that a scan run starts on this host.
    pub fn begin_scan(&mut self, ip: A, now: &str) {
        if let Some(h) = self.host_mut(ip, now) {
            h.scans += 1;
            h.last_scan = String::from(now);
        }
    }

    /// Has this port been probed on this host before (any outcome)?
    pub fn checked(&self, ip: A, port: u16, udp: bool) -> bool {
        self.host(ip)
            .map(|h| h.set(udp).contains(port))
            .unwrap_or(false)
    }

    /// Record one probe result. Returns true when something worth saving
    /// immediately changed: a port seen open for the first time, or a state
    /// change of a port that was open before.
    pub fn record(
        &mut self,
        ip: A,
        port: u16,
        udp: bool,
        state: State,
        now: &str,
        service: &str,
        banner: &str,
    ) -> bool {
        let Some(h) = self.host_mut(ip, now) else {
            return false;
        };
        h.set_mut(udp).insert(port);
        h.last_scan = String::from(now);
        if let Some(p) = h.ports.iter_mut().find(|p| p.port == port && p.udp == udp) {
            p.last_checked = String::from(now);
            let changed = p.last_state != state;
            if changed {
                push_event(&mut p.events, now, state);
                p.last_state = state;
            }
            if state == State::Open {
                p.open_count += 1;
                p.last_open = String::from(now);
                if !service.is_empty() {
                    p.service = String::from(service);
                }
                if !banner.is_empty() {
                    p.banner = String::from(banner);
                }
            }
            return changed;
        }
        if state != State::Open {
            return false; // Closed/filtered ports stay as compact ranges only.
        }
        let mut events = Vec::new();
        push_event(&mut events, now, State::Open);
        h.ports.push(PortLog {
            port,
            udp,
            first_open: String::from(now),
            last_open: String::from(now),
            open_count: 1,
            last_state: State::Open,
            last_checked: String::from(now),
            service: String::from(service),
            banner: String::from(banner),
            events,
        });
        true
    }

    /// Attach service/banner found after the open port was already recorded.
    pub fn set_info(&mut self, ip: A, port: u16, udp: bool, service: &str, banner: &str) {
        if let Some(h) = self.hosts.iter_mut().find(|h| h.ip == ip) {
            if let Some(p) = h.ports.iter_mut().find(|p| p.port == port && p.udp == udp) {
                if !service.is_empty() {
                    p.service = String::from(service);
                }
                if !banner.is_empty() {
                    p.banner = String::from(banner);
                }
            }
        }
    }

    /// Ports of `ports` that should still be probed on `ip` when only
    /// unchecked ports are wanted.
    pub fn unchecked(&self, ip: A, ports: &[u16], udp: bool) -> Vec<u16> {
        ports
            .iter()
            .copied()
            .filter(|&p| !self.checked(ip, p, udp))
            .collect()
    }

    pub fn open_ever(&self) -> usize {
        self.hosts.iter().map(|h| h.ports.len()).sum()
    }

    pub fn clear(&mut self) {
        self.hosts.clear();
    }

    /// Merge a log from another machine (import). Never loses a finding and is
    /// idempotent: importing the same file twice changes nothing. Counters take
    /// the larger value instead of the sum for that reason. Returns the number
    /// of hosts that could not be taken over because the log is full of hosts
    /// with findings.
    pub fn merge(&mut self, other: &Log<A>) -> usize {
        let mut skipped = 0;
        for oh in &other.hosts {
            if self.host(oh.ip).is_none() && self.host_mut(oh.ip, &oh.first_scan).is_none() {
                skipped += 1;
                continue;
            }
            let Some(h) = self.hosts.iter_mut().find(|h| h.ip == oh.ip) else {
                continue;
            };
            h.first_scan = earlier(&h.first_scan, &oh.first_scan);
            h.last_scan = later(&h.last_scan, &oh.last_scan);
            h.scans = h.scans.max(oh.scans);
            h.tcp_checked.merge(&oh.tcp_checked);
            h.udp_checked.merge(&oh.udp_checked);
            for op in &oh.ports {
                match h
                    .ports
                    .iter_mut()
                    .find(|p| p.port == op.port && p.udp == op.udp)
                {
                    None => h.ports.push(op.clone()),
                    Some(p) => merge_port(p, op),
                }
            }
            h.ports.sort_by_key(|p| (p.udp, p.port));
        }
        skipped
    }
}

/// Smaller non-empty stamp ("YYYY-MM-DD HH:MM:SS" sorts as text).
fn earlier(a: &str, b: &str) -> String {
    if a.is_empty() || (!b.is_empty() && b < a) {
        String::from(b)
    } else {
        String::from(a)
    }
}
fn later(a: &str, b: &str) -> String {
    if b > a {
        String::from(b)
    } else {
        String::from(a)
    }
}

fn merge_port(p: &mut PortLog, o: &PortLog) {
    let other_newer = o.last_checked > p.last_checked;
    p.first_open = earlier(&p.first_open, &o.first_open);
    if o.last_open > p.last_open {
        if !o.service.is_empty() {
            p.service = o.service.clone();
        }
        if !o.banner.is_empty() {
            p.banner = o.banner.clone();
        }
    } else {
        if p.service.is_empty() {
            p.service = o.service.clone();
        }
        if p.banner.is_empty() {
            p.banner = o.banner.clone();
        }
    }
    p.last_open = later(&p.last_open, &o.last_open);
    p.open_count = p.open_count.max(o.open_count);
    if other_newer {
        p.last_state = o.last_state;
        p.last_checked = o.last_checked.clone();
    }
    for e in &o.events {
        if !p.events.contains(e) {
            p.events.push(e.clone());
        }
    }
    // Stable sort keeps the order of equal stamps; keep the first observation.
    p.events.sort_by(|a, b| a.at.cmp(&b.at));
    while p.events.len() > MAX_EVENTS {
        p.events.remove(1);
    }
}

fn push_event(events: &mut Vec<Event>, now: &str, state: State) {
    if events.len() >= MAX_EVENTS {
        // Keep the very first observation, drop the oldest after it.
        events.remove(1.min(events.len() - 1));
    }
    events.push(Event {
        at: String::from(now),
        state,
    });
}

/// "YYYY-MM-DD HH:MM:SS" from the RTC bytes (year LE, month, day, h, m, s).
pub fn stamp(t: &[u8; 8]) -> String {
    let mut out = String::new();
    let year = u16::from_le_bytes([t[0], t[1]]) as u32;
    let parts = [
        (year, 4),
        (t[2] as u32, 2),
        (t[3] as u32, 2),
        (t[4] as u32, 2),
        (t[5] as u32, 2),
        (t[6] as u32, 2),
    ];
    for (i, (v, width)) in parts.iter().enumerate() {
        out.push_str(match i {
            1 | 2 => "-",
            3 => " ",
            4 | 5 => ":",
            _ => "",
        });
        let mut s = String::new();
        push_u32(&mut s, *v);
        for _ in s.len()..*width {
            out.push('0');
        }
        out.push_str(&s);
    }
    out
}
