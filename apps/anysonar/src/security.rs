//! Current-network evidence, decisions and passive gateway watcher.
use crate::{
    security_model::{Acceptance, Evidence, History, Model},
    util::{self, Lock, Pool},
};
use anyos_std::{format, json::Value, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
static MODEL: Lock<Model> = Lock::new(Model {
    evidence: Vec::new(),
    accepted: Vec::new(),
    history: Vec::new(),
});
static DIRTY: AtomicBool = AtomicBool::new(false);
static RUN: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU32 = AtomicU32::new(0);
static WATCH: AtomicBool = AtomicBool::new(true);
static OWN: Lock<Vec<String>> = Lock::new(Vec::new());
static ROUTERS: Lock<Vec<(String, [u8; 6])>> = Lock::new(Vec::new());
static NET: Lock<(String, u32)> = Lock::new((String::new(), 0));
static LAST: Lock<Vec<(String, String, String, u32)>> = Lock::new(Vec::new());
static ACTIONS: Lock<Vec<(String, String, String)>> = Lock::new(Vec::new());
static STATUS: Lock<String> = Lock::new(String::new());
/// Stable across a gateway MAC change, unlike the inventory's router identity.
pub fn network() -> String {
    let now = util::now_ms();
    let mut cache = NET.lock();
    if !cache.0.is_empty() && now.wrapping_sub(cache.1) < 2000 {
        return cache.0.clone();
    }
    let c = util::net_cfg();
    let c6 = util::net_cfg6();
    let value = format!(
        "{}|{}|{}/{}|{}|{}/{}",
        util::active_link(),
        util::mac_str(&c.mac),
        core::net::Ipv4Addr::from(util::u32_ip(util::ip_u32(&c.ip) & util::ip_u32(&c.mask))),
        util::prefix_len(&c.mask),
        core::net::Ipv4Addr::from(c.gw),
        format!(
            "{}@{}",
            core::net::Ipv6Addr::from(c6.gateway),
            core::net::Ipv6Addr::from(
                (u128::from_be_bytes(c6.global)
                    & if c6.prefix == 0 {
                        0
                    } else {
                        u128::MAX << 128 - c6.prefix.min(128)
                    })
                .to_be_bytes()
            )
        ),
        c6.prefix
    );
    let wifi=anyos_std::net::wifi_status();
    let mut value=value;
    if wifi.connected {value.push_str("|ssid:");for byte in &wifi.ssid[..wifi.ssid_len.min(wifi.ssid.len())]{value.push_str(&format!("{:02x}",byte));}}
    cache.0 = value.clone();
    cache.1 = now;
    value
}
pub fn init() {
    let v = crate::store::section("security");
    let mut m = MODEL.lock();
    for x in v["accepted"].as_array().into_iter().flatten().take(512) {
        if let (Some(n), Some(s), Some(c), Some(r)) = (
            x["network"].as_str(),
            x["subject"].as_str(),
            x["code"].as_str(),
            x["reason"].as_str(),
        ) {
            if n.len() <= 512 && s.len() <= 160 && c.len() <= 100 {
                m.accept(n, s, c, r);
            }
        }
    }
    for x in v["history"].as_array().into_iter().flatten().take(120) {
        if let (Some(n), Some(at), Some(score)) =
            (x["network"].as_str(), x["at"].as_str(), x["score"].as_u64())
        {
            if n.len() <= 512 && at.len() < 64 && score <= 100 {
                m.history.push(History {
                    network: n.into(),
                    at: at.into(),
                    score: score as u8,
                    checks: x["checks"].as_u64().unwrap_or(0).min(512) as u32,
                    findings: x["findings"].as_u64().unwrap_or(0).min(512) as u32,
                });
            }
        }
    }
    for x in v["evidence"].as_array().into_iter().flatten().take(512) {
        let text = |k: &str, max: usize| {
            x[k].as_str()
                .unwrap_or("")
                .chars()
                .take(max)
                .collect::<String>()
        };
        let e = Evidence {
            network: text("network", 512),
            subject: text("subject", 160),
            code: text("code", 100),
            title: text("title", 200),
            remedy: text("remedy", 500),
            weight: x["weight"].as_u64().unwrap_or(0).min(25) as u8,
            at: text("at", 64),
            active: x["active"].as_bool().unwrap_or(false),
            current: false,
        };
        m.observe(e);
    }
    for x in v["routers"].as_array().into_iter().flatten().take(32) {
        if let (Some(n), Some(mac)) = (x["network"].as_str(), x["mac"].as_array()) {
            if n.len() <= 512 && mac.len() == 6 {
                let mut m = [0u8; 6];
                for (i, b) in mac.iter().enumerate() {
                    m[i] = b.as_u64().unwrap_or(0).min(255) as u8;
                }
                ROUTERS.lock().push((n.into(), m));
            }
        }
    }
    WATCH.store(v["watch"].as_bool().unwrap_or(true), Ordering::Release);
    for n in v["owned"]
        .as_array()
        .into_iter()
        .flatten()
        .take(32)
        .filter_map(|v| v.as_str())
    {
        if n.len() <= 512 {
            OWN.lock().push(n.into());
        }
    }
}
fn expire() {
    let now = util::now_ms();
    let times = LAST.lock();
    let mut m = MODEL.lock();
    for e in &mut m.evidence {
        if let Some((_, _, _, at)) = times
            .iter()
            .find(|(n, s, c, _)| n == &e.network && s == &e.subject && c == &e.code)
        {
            if now.wrapping_sub(*at) > 300_000 {
                e.current = false;
            }
        } else {
            e.current = false;
        }
    }
}
pub fn snapshot() -> (Vec<Evidence>, Vec<Acceptance>, Vec<History>, Option<u8>) {
    expire();
    let n = network();
    let m = MODEL.lock();
    *ACTIONS.lock() = m
        .evidence
        .iter()
        .filter(|e| e.network == n && e.active)
        .map(|e| (e.network.clone(), e.subject.clone(), e.code.clone()))
        .collect();
    (
        m.evidence
            .iter()
            .filter(|e| e.network == n)
            .cloned()
            .collect(),
        m.accepted
            .iter()
            .filter(|e| e.network == n)
            .cloned()
            .collect(),
        m.history
            .iter()
            .filter(|e| e.network == n)
            .cloned()
            .collect(),
        m.score(&n),
    )
}
pub fn observe(subject: &str, code: &str, title: &str, remedy: &str, weight: u8, active: bool) {
    let e = Evidence {
        network: network(),
        subject: subject.chars().take(160).collect(),
        code: code.chars().take(100).collect(),
        title: title.chars().take(200).collect(),
        remedy: remedy.chars().take(500).collect(),
        weight: weight.min(25),
        at: util::date_label(),
        active,
        current: true,
    };
    {
        let mut times = LAST.lock();
        if let Some(t) = times
            .iter_mut()
            .find(|(n, s, c, _)| n == &e.network && s == &e.subject && c == &e.code)
        {
            t.3 = util::now_ms();
        } else {
            if times.len() >= 512 {
                times.remove(0);
            }
            times.push((
                e.network.clone(),
                e.subject.clone(),
                e.code.clone(),
                util::now_ms(),
            ));
        }
    }
    MODEL.lock().observe(e);
    DIRTY.store(true, Ordering::Release);
}
pub fn port(
    ip: crate::address::PortAddress,
    port: u16,
    udp: bool,
    state: crate::port_log::State,
    service: &str,
) {
    if !util::is_local_ip(ip.ip) || state == crate::port_log::State::Filtered {
        return;
    }
    let subject = format!(
        "{} · {} {}",
        ip.display(),
        if udp { "UDP" } else { "TCP" },
        port
    );
    let n = network();
    for e in &mut MODEL.lock().evidence {
        if e.network == n && e.subject == subject {
            e.current = false;
        }
    }
    let known = crate::security_rules::findings(port, udp, service);
    let active = state == crate::port_log::State::Open;
    for f in known {
        observe(&subject, f.title, f.title, f.remedy, f.weight, active);
    }
    // A successful check is recorded even when no advisory applies.
    observe(
        &subject,
        "port-check",
        "Port geprüft",
        "Erreichbarkeit ist kein Nachweis einer sicheren Konfiguration.",
        0,
        false,
    );
    if !active {
        let n = network();
        for e in &mut MODEL.lock().evidence {
            if e.network == n && e.subject == subject {
                e.active = false;
                e.current = true;
            }
        }
    }
}
pub fn accept(index: usize, reason: &str) -> bool {
    let Some((n, subject, code)) = ACTIONS.lock().get(index).cloned() else {
        return false;
    };
    if n != network() {
        return false;
    }
    let mut m = MODEL.lock();
    let Some(e) = m
        .evidence
        .iter()
        .find(|e| e.network == n && e.subject == subject && e.code == code && e.active)
        .cloned()
    else {
        return false;
    };
    let ok = if m.reason(&e).is_some() {
        m.revoke(&e.network, &e.subject, &e.code);
        true
    } else {
        m.accept(&e.network, &e.subject, &e.code, reason)
    };
    if ok {
        m.checkpoint(&n, &util::date_label());
        DIRTY.store(true, Ordering::Release);
    }
    ok
}
pub fn owned() -> bool {
    OWN.lock().contains(&network())
}
pub fn toggle_owned() {
    let n = network();
    let mut o = OWN.lock();
    if o.contains(&n) {
        o.retain(|v| v != &n);
    } else if o.len() < 32 {
        o.push(n);
    }
    DIRTY.store(true, Ordering::Release);
}
pub fn watch() -> bool {
    WATCH.load(Ordering::Acquire)
}
pub fn toggle_watch() {
    WATCH.fetch_xor(true, Ordering::AcqRel);
    DIRTY.store(true, Ordering::Release);
}
pub fn busy() -> bool {
    RUN.load(Ordering::Acquire)
}
pub fn status() -> String {
    STATUS.lock().clone()
}
pub fn tick(pool: &mut Pool) {
    let now = util::now_ms();
    if !watch()
        || (now.wrapping_sub(NEXT.load(Ordering::Acquire)) as i32) < 0
        || RUN.load(Ordering::Acquire)
    {
        return;
    }
    NEXT.store(now.wrapping_add(5000), Ordering::Release);
    RUN.store(true, Ordering::Release);
    if !pool.spawn(passive, "sonar-security") {
        RUN.store(false, Ordering::Release);
    }
}
fn passive() {
    let cfg = util::net_cfg();
    let n = network();
    let arp = anyos_std::net::arp_table_aged();
    if let Some(gw) = arp
        .iter()
        .find(|e| e.ip == cfg.gw && e.age_ms < 30_000 && e.mac != [0; 6] && e.mac[0] & 1 == 0)
    {
        let mut routers = ROUTERS.lock();
        let changed = if let Some((_, mac)) = routers.iter_mut().find(|(key, _)| key == &n) {
            *mac != gw.mac
        } else {
            if routers.len() >= 32 {
                routers.remove(0);
            }
            routers.push((n.clone(), gw.mac));
            false
        };
        drop(routers);
        {let mut m=MODEL.lock();for e in &mut m.evidence {if e.network==n&&e.code=="gateway-mac"{e.current=false;}}}
        observe(&format!("Gateway {}",util::mac_str(&gw.mac)),"gateway-mac","Router-Adresse hat sich geändert","Gateway-MAC vergleichen. Bei unerwarteter Änderung Verbindung trennen und Router prüfen. Auch Routertausch oder Redundanz kann dies auslösen.",25,changed);
    }
    let wifi = anyos_std::net::wifi_status();
    if wifi.connected {
        if let Some(bss) = anyos_std::net::wifi_scan_results(64)
            .iter()
            .find(|b| b.bssid == wifi.bssid)
        {
            use anyos_std::net::WifiSecurity;
            let weight = match bss.security {
                WifiSecurity::Open => 15,
                WifiSecurity::WpaPersonal => 15,
                _ => 0,
            };
            observe("WLAN","wifi-security",if weight>0{"WLAN ohne zeitgemäßen Schutz"}else{"WLAN-Schutz erkannt"},"Im Router WPA2-AES oder WPA3 konfigurieren. PMF und WPS sind mit der vorhandenen Scan-API nicht geprüft.",weight,weight>0);
        }
    }
    MODEL.lock().checkpoint(&n, &util::date_label());
    *STATUS.lock() = "Passiver Check abgeschlossen".into();
    RUN.store(false, Ordering::Release);
    persist();
}
pub fn persist() {
    if !DIRTY.swap(false, Ordering::AcqRel) {
        return;
    }
    let m = MODEL.lock();
    let mut v = Value::new_object();
    v.set("version", 1i64.into());
    let mut a = Value::new_array();
    for x in &m.accepted {
        let mut o = Value::new_object();
        for (k, t) in [
            ("network", &x.network),
            ("subject", &x.subject),
            ("code", &x.code),
            ("reason", &x.reason),
        ] {
            o.set(k, t.as_str().into());
        }
        a.push(o);
    }
    v.set("accepted", a);
    let mut a = Value::new_array();
    for x in &m.history {
        let mut o = Value::new_object();
        o.set("network", x.network.as_str().into());
        o.set("at", x.at.as_str().into());
        o.set("score", (x.score as i64).into());
        o.set("checks", (x.checks as i64).into());
        o.set("findings", (x.findings as i64).into());
        a.push(o);
    }
    v.set("history", a);
    let mut a = Value::new_array();
    for x in &m.evidence {
        let mut o = Value::new_object();
        for (k, t) in [
            ("network", &x.network),
            ("subject", &x.subject),
            ("code", &x.code),
            ("title", &x.title),
            ("remedy", &x.remedy),
            ("at", &x.at),
        ] {
            o.set(k, t.as_str().into());
        }
        o.set("weight", (x.weight as i64).into());
        o.set("active", x.active.into());
        a.push(o);
    }
    v.set("evidence", a);
    drop(m);
    let mut routers = Value::new_array();
    for (n, mac) in ROUTERS.lock().iter() {
        let mut o = Value::new_object();
        o.set("network", n.as_str().into());
        let mut a = Value::new_array();
        for b in mac {
            a.push((*b as i64).into());
        }
        o.set("mac", a);
        routers.push(o);
    }
    v.set("routers", routers);
    v.set("watch", watch().into());
    let mut a = Value::new_array();
    for n in OWN.lock().iter() {
        a.push(n.as_str().into());
    }
    v.set("owned", a);
    crate::store::set_section("security", v);
}
pub fn report(redact: bool) -> String {
    let (rows, accepted, history, score) = snapshot();
    let mut out=format!("anySonar Sicherheitsübersicht\n{}\nBefundwert {:?}, ausschließlich erneut geprüfte Bereiche.\n",util::date_label(),score);
    out.push_str("Nicht geprüft: Bluetooth, USB, Paketmitschnitt, WPS/PMF, DHCP-Angebote. ARP-Cache erlaubt keine Aussage über alle empfangenen Frames. DNS-Unterschiede sind kein Angriffsbeweis.\n");
    for e in rows.iter().filter(|e| e.active) {
        let subject = &e.subject;
        let reason = accepted
            .iter()
            .find(|a| a.subject == e.subject && a.code == e.code)
            .map(|a| a.reason.as_str())
            .unwrap_or("");
        if redact {
            out.push_str(&crate::security_model::redacted_line(e, !reason.is_empty()));
            continue;
        }
        out.push_str(&format!(
            "{} · {} · {} · {}\n{}\n",
            subject,
            e.title,
            e.at,
            if e.current { "aktuell" } else { "historisch" },
            e.remedy
        ));
        if !reason.is_empty() {
            out.push_str(if redact {
                "Akzeptiert (Begründung geschwärzt)\n"
            } else {
                reason
            });
            out.push('\n');
        }
    }
    out.push_str("\nVerlauf\n");
    for h in history.iter().rev().take(20) {
        if redact {
            out.push_str(&format!("{} / 100 · {} Prüfungen\n", h.score, h.checks));
        } else {
            out.push_str(&format!(
                "{} · {} / 100 · {} Prüfungen\n",
                h.at, h.score, h.checks
            ));
        }
    }
    out
}
