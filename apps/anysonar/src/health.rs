use crate::{
    dns,
    health_rules::{self, Diagnosis, Evidence, Run},
    scan, store,
    util::{self, Lock},
};
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};
#[derive(Clone)]
pub struct Step {
    pub state: u8,
    pub detail: String,
}
#[derive(Clone)]
pub struct State {
    pub families: [crate::dual_health::Family;2],
    pub steps: Vec<Step>,
    pub steps6: Vec<Step>,
    pub diagnosis: Option<Diagnosis>,
    /// Ping series: [0] gateway, [1] and [2] the two external targets.
    pub series: Vec<Vec<u32>>,
    pub series6: Vec<Vec<u32>>,
    pub status: String,
    pub external: bool,
    /// Also compare with a public resolver although internet tests are off.
    pub compare_dns: bool,
    pub public_tested: bool,
    /// Background run: only report changes, never disturb with a toast otherwise.
    pub quiet: bool,
    /// Comparison with the previous check / usual latency of this network.
    pub notes: Vec<String>,
}
pub static ST: Lock<State> = Lock::new(State {
    families:[crate::dual_health::Family::empty(),crate::dual_health::Family::empty()],
    steps: Vec::new(),
    steps6: Vec::new(),
    diagnosis: None,
    series: Vec::new(),
    series6: Vec::new(),
    status: String::new(),
    external: false,
    compare_dns: false,
    public_tested: false,
    quiet: false,
    notes: Vec::new(),
});
/// Finished checks of the current network, oldest first.
pub static RUNS: Lock<Vec<Run>> = Lock::new(Vec::new());
pub static LOADED: AtomicBool = AtomicBool::new(false);
/// Set by a quiet run when the verdict changed; the UI shows it once.
pub static NOTICE: Lock<Option<String>> = Lock::new(None);

fn history_key(cfg: &util::NetCfg) -> String {
    // Preserve existing IPv4 subnet histories; IPv6-only networks had a shared
    // 0.0.0.0/0 key before and must use individual network identities now.
    if cfg.ip != [0;4] && cfg.mask != [0;4] { util::own_subnet() }
    else { store::network_key(cfg) }
}
pub fn load_runs() {
    *RUNS.lock() = store::runs(&history_key(&util::net_cfg()));
    LOADED.store(true, Ordering::Release);
}
pub fn take_notice() -> Option<String> {
    NOTICE.lock().take()
}
pub static RUN: AtomicBool = AtomicBool::new(false);

/// Normal probes and the fixed, on-link native acceptance fixture.
#[derive(Clone, Copy)]
struct ProbePlan {
    reference: bool,
    lookup: &'static str,
    compare_lookup: &'static str,
    portal: &'static str,
    targets4: [[u8; 4]; 2],
    targets6: [&'static str; 2],
    compare4: [[u8; 4]; 2],
    compare6: &'static str,
}
const NORMAL: ProbePlan = ProbePlan {
    reference: false,
    lookup: "example.com",
    compare_lookup: "example.com",
    portal: "connectivitycheck.gstatic.com",
    targets4: [[1, 1, 1, 1], [9, 9, 9, 9]],
    targets6: ["2606:4700:4700::1111", "2620:fe::fe"],
    compare4: [[9, 9, 9, 9], [1, 1, 1, 1]],
    compare6: "2606:4700:4700::1111",
};
const REFERENCE: ProbePlan = ProbePlan {
    reference: true,
    lookup: "health.test",
    compare_lookup: "compare.health.test",
    portal: "portal.health.test",
    targets4: [[10, 72, 0, 1]; 2],
    targets6: ["fd72::1"; 2],
    compare4: [[10, 72, 0, 1]; 2],
    compare6: "fd72::1",
};
static PLAN: Lock<ProbePlan> = Lock::new(NORMAL);

impl ProbePlan {
    // Only the fixed fixture addresses may be reached from a test DNS answer.
    fn allows_portal(self, ip: core::net::IpAddr) -> bool {
        !self.reference || (util::is_local_ip(ip) && match ip {
            core::net::IpAddr::V4(ip) => ip.octets() == self.targets4[0],
            core::net::IpAddr::V6(ip) => ip == self.targets6[0].parse::<core::net::Ipv6Addr>().unwrap(),
        })
    }
}

pub(crate) fn start_reference(pool: &mut util::Pool, external: bool) -> Result<(), String> {
    let cfg4 = util::net_cfg();
    let cfg6 = util::net_cfg6();
    if !reference_config(&cfg4, &cfg6) {
        return Err("Referenznetz ist nicht entsprechend konfiguriert".into());
    }
    start_with_plan(pool, external, false, true, REFERENCE)
}

fn reference_config(cfg4: &util::NetCfg, cfg6: &util::NetCfg6) -> bool {
    let fixture6 = REFERENCE.targets6[0].parse::<core::net::Ipv6Addr>().unwrap();
    let v4_ok = (cfg4.ip == [0;4] && cfg4.gw == [0;4] && cfg4.dns == [0;4]) || (
        cfg4.ip == [10,72,0,10] && cfg4.mask == [255,255,255,0] &&
        cfg4.dns == REFERENCE.targets4[0] && cfg4.gw == REFERENCE.targets4[0]
        && util::is_local(&REFERENCE.targets4[0])
    );
    let v6_ok = (cfg6.global == [0;16] && cfg6.gateway == [0;16] && cfg6.dns == [0;16]) || (
        cfg6.global == "fd72::10".parse::<core::net::Ipv6Addr>().unwrap().octets() && cfg6.prefix == 64 &&
        cfg6.dns == fixture6.octets() && cfg6.gateway == fixture6.octets()
        && util::is_local_ip(fixture6.into())
    );
    cfg4.link && v4_ok && v6_ok && (cfg4.ip != [0;4] || cfg6.global != [0;16])
}

pub fn start(pool: &mut util::Pool, external: bool, compare_dns: bool, quiet: bool) -> Result<(), String> {
    start_with_plan(pool, external, compare_dns, quiet, NORMAL)
}

fn start_with_plan(pool: &mut util::Pool, external: bool, compare_dns: bool, quiet: bool, plan: ProbePlan) -> Result<(), String> {
    if pool.busy() || RUN.load(Ordering::Acquire) {
        return Err("Gesundheitscheck läuft bereits".into());
    }
    *ST.lock() = State {
        families:[crate::dual_health::Family::empty(),crate::dual_health::Family::empty()],
        steps: (0..4)
            .map(|_| Step {
                state: 0,
                detail: "Noch nicht geprüft".into(),
            })
            .collect(),
        steps6: (0..4).map(|_| Step { state: 0, detail: "Noch nicht geprüft".into() }).collect(),
        diagnosis: None,
        series: (0..3).map(|_| Vec::new()).collect(),
        series6: (0..3).map(|_| Vec::new()).collect(),
        status: "Prüfe Netzwerk…".into(),
        external,
        compare_dns,
        public_tested: false,
        quiet,
        notes: Vec::new(),
    };
    load_runs();
    *PLAN.lock() = plan;
    RUN.store(true, Ordering::Release);
    if !pool.spawn(worker, "sonar-health") {
        RUN.store(false, Ordering::Release);
        return Err("Konnte Gesundheitscheck nicht starten".into());
    }
    Ok(())
}
pub fn stop() {
    RUN.store(false, Ordering::Release);
}
const PROBES: u16 = 6;
fn running() -> bool {
    RUN.load(Ordering::Relaxed)
}
fn step(i: usize, state: u8, detail: String) {
    if let Some(s) = ST.lock().steps.get_mut(i) {
        *s = Step { state, detail };
    }
}
fn step6(i: usize, state: u8, detail: String) {
    if let Some(s) = ST.lock().steps6.get_mut(i) { *s = Step { state, detail }; }
}
fn worker() {
    run_check();
    let mut st = ST.lock();
    if st.diagnosis.is_none() {
        st.status = "Gesundheitscheck abgebrochen".into();
        for s in &mut st.steps { if s.state <= 1 { s.state = 0; s.detail = "Abgebrochen".into(); } }
        for s in &mut st.steps6 { if s.state <= 1 { s.state = 0; s.detail = "Abgebrochen".into(); } }
    }
    RUN.store(false, Ordering::Release);
}
fn run_check() {
    let cfg = util::net_cfg();
    let plan = *PLAN.lock();
    let cfg6 = util::net_cfg6();
    if plan.reference && !reference_config(&cfg, &cfg6) { return; }
    let probes = if plan.reference { 2 } else { PROBES };
    let (external, compare) = {
        let st = ST.lock();
        (st.external, st.compare_dns)
    };
    let mut e = Evidence {
        link: cfg.link,
        apipa: cfg.ip[..2] == [169, 254],
        external,
        ..Evidence::default()
    };
    let mut dns_transport4=false;
    let mask = util::ip_u32(&cfg.mask);
    e.address = health_rules::valid_config(cfg.ip, cfg.mask, cfg.gw);
    step(
        0,
        if cfg.ip == [0;4] {0} else if e.link && e.address { 2 } else { 4 },
        if cfg.ip == [0;4] { "IPv4 nicht konfiguriert".into() }
        else if !cfg.link {
            "Kein aktiver Netzwerk-Link".into()
        } else if cfg.ip[..2] == [169, 254] {
            "Selbst zugewiesene Adresse (169.254): DHCP prüfen".into()
        } else {
            format!(
                "IPv4 {} /{} · Gateway {}",
                util::ip_str(&cfg.ip),
                mask.count_ones(),
                util::ip_str(&cfg.gw)
            )
        },
    );
    if running() && cfg.ip != [0;4] && cfg.gw != [0; 4] && cfg.link {
        step(1, 1, "Prüfe Router mit ARP und Ping…".into());
        anyos_std::net::arp_sweep(&cfg.gw, 1);
        // Take every sample even if the first echo is lost; ARP alone is enough.
        let mut rtt = u32::MAX;
        let mut arp = false;
        for seq in 0..probes {
            if !running() { break; }
            let sample = scan::ping_us(&cfg.gw, 53001 + seq, 500);
            rtt = rtt.min(sample);
            ST.lock().series[0].push(sample);
            arp |= anyos_std::net::arp_table_aged().iter()
                .any(|a| a.ip == cfg.gw && a.age_ms < 3000 && a.mac != [0; 6]);
            util::sleep_while(100, &RUN);
        }
        if !running() { return; }
        e.gateway = arp || rtt != u32::MAX;
        step(
            1,
            if e.gateway { 2 } else { 3 },
            if rtt != u32::MAX {
                format!("Router antwortet: {}", util::fmt_us(rtt))
            } else if arp {
                "Router antwortet auf ARP; Ping wird möglicherweise gefiltert".into()
            } else {
                "Weder frische ARP-Antwort noch Ping-Antwort".into()
            },
        );
    } else {
        step(1, 0, "Kein Gateway oder kein aktiver IPv4-Link".into());
    }
    if running() && cfg.link && cfg.ip != [0;4] {
        step(2, 1, "Frage den konfigurierten DNS-Server…".into());
        let t0 = util::now_ms();
        let answer = if cfg.dns != [0; 4] { dns::query(cfg.dns, plan.lookup, dns::T_A, 1200).ok() } else { None };
        dns_transport4=answer.is_some();
        let dns_ms = util::now_ms().wrapping_sub(t0);
        e.dns = answer
            .as_ref()
            .map(|a| !dns::answer_addresses(a,plan.lookup,dns::T_A).is_empty())
            .unwrap_or(false);
        let a_set = |a: &dns::Answer| -> Vec<String> {
            dns::answer_addresses(a,plan.lookup,dns::T_A).iter().map(|ip|format!("{}",ip)).collect()
        };
        let own_a: Vec<String> = answer.as_ref().map(|a| a_set(a)).unwrap_or_default();
        let mut detail = format!(
            "DNS {}: {}",
            util::ip_str(&cfg.dns),
            if e.dns {
                format!("Antwort gültig nach {} ms", dns_ms)
            } else {
                "keine gültige A-Antwort".into()
            }
        );
        if e.dns && dns_ms > 500 {
            detail.push_str(" (langsam)");
        }
        if (external || compare) && running() {
            // Some(addresses) when the resolver gave a valid A answer.
            let ask = |ip: [u8; 4]| -> Option<Vec<String>> {
                dns::query(ip, plan.compare_lookup, dns::T_A, 1200)
                    .ok()
                    .map(|a| dns::answer_addresses(&a, plan.compare_lookup, dns::T_A)
                        .iter().map(|ip| format!("{}", ip)).collect::<Vec<_>>())
                    .filter(|set| !set.is_empty())
            };
            let mut worked = None;
            for ip in plan.compare4 {
                if !running() {
                    break;
                }
                if let Some(set) = ask(ip) {
                    worked = Some((ip, set));
                    break;
                }
            }
            e.public_tested = running();
            e.public_dns = worked.is_some();
            ST.lock().public_tested = e.public_tested;
            detail.push_str(&match &worked {
                Some((ip, set)) if e.dns => {
                    let differs = !own_a.is_empty() && !own_a.iter().any(|a| set.contains(a));
                    format!(
                        " · Vergleich {} funktioniert ebenfalls{}",
                        util::ip_str(ip),
                        if differs {
                            "; die Adressen weichen ab (Umleitung oder CDN-Verteilung möglich)"
                        } else {
                            ""
                        }
                    )
                }
                Some((ip, _)) => format!(" · öffentlicher DNS {} funktioniert", util::ip_str(ip)),
                None if e.public_tested => " · auch öffentliche DNS-Server ohne Antwort".into(),
                None => String::new(),
            });
        }
        if !running() { return; }
        step(2, if cfg.dns == [0;4] {0} else if e.dns { 2 } else { 4 }, detail);
    } else {
        step(2, 0, "Kein DNS-Server oder kein aktiver IPv4-Link".into());
    }
    if running() && external && cfg.link && cfg.ip != [0;4] {
        step(3, 1, "Prüfe externe IPs, TCP 443 und HTTP-Prüfantwort…".into());
        for (n, ip) in plan.targets4.into_iter().enumerate() {
            if !running() {
                break;
            }
            let sock = anyos_std::net::tcp_connect(&ip, 443, 1500);
            if sock != u32::MAX {
                e.tcp = true;
                anyos_std::net::tcp_close(sock);
            }
            for seq in 0..probes {
                if !running() {
                    break;
                }
                let rtt = scan::ping_us(&ip, 53100 + n as u16 * 16 + seq, 600);
                ST.lock().series[1 + n].push(rtt);
                util::sleep_while(100, &RUN);
            }
        }
        // Router vs provider: does a hop behind the router answer a TTL-2 probe?
        if running() && cfg.gw != [0; 4] && !plan.reference {
            let hop = anyos_std::net::trace_probe(&plan.targets4[0], 2, 53200, 1000);
            e.provider_tested = running();
            e.provider_hop = hop.map(|h| h.from != cfg.gw && h.from != [0; 4]).unwrap_or(false);
        }
        if running() && cfg.dns != [0; 4] {
            // Keep this stage bounded and cancellable between DNS and HTTP.
            let probe_ip = dns::query(cfg.dns, plan.portal, dns::T_A, 1200)
                .ok().and_then(|a| dns::answer_addresses(&a,plan.portal,dns::T_A).into_iter().find_map(|ip| match ip {
                    core::net::IpAddr::V4(ip) => Some(ip.octets()), _ => None,
                }));
            if let Some(ip) = probe_ip.filter(|ip| running() && plan.allows_portal((*ip).into())) {
                if let Some((code, body)) = util::http_get(
                    ip,
                    80,
                    plan.portal,
                    "/generate_204",
                    8192,
                    2000,
                    &RUN,
                ) {
                    e.http_ok = code == 204 && body.trim().is_empty();
                    e.portal = (300..400).contains(&code) || (code == 200 && !body.trim().is_empty());
                }
            }
        }
        if !running() { return; }
        step(
            3,
            if e.tcp && e.http_ok { 2 } else { 3 },
            format!(
                "TCP 443: {} · HTTP-Prüfung: {}",
                if e.tcp { "erreichbar" } else { "keine Verbindung" },
                if e.http_ok {
                    "erwartete Antwort"
                } else if e.portal {
                    "Umleitung/fremde Seite"
                } else {
                    "keine eindeutige Antwort"
                }
            ) + &if e.provider_tested {
                format!(
                    " · Anbieter-Hop: {}",
                    if e.provider_hop { "antwortet" } else { "keine Antwort" }
                )
            } else {
                String::new()
            },
        );
    } else {
        step(3, 0, if !external { "Nicht geprüft – externe Tests ausgeschaltet" } else { "Nicht geprüft – kein Link oder abgebrochen" }.into());
    }
    if running() {
        use crate::dual_health::{Family,Result as Check};
        let mut v4 = if cfg.ip == [0;4] { Family::empty() } else { Family::configured(cfg.gw != [0;4], cfg.dns != [0;4]) };
        if v4.configured {
            v4.address=if e.address&&e.link{Check::Passed}else{Check::Failed};
            if cfg.link && cfg.gw != [0;4] { v4.router=if e.gateway {Check::Passed}else{Check::Failed}; }
            if cfg.link && cfg.dns != [0;4] {
                v4.a=if e.dns{Check::Passed}else{Check::Failed};
                let (received, answer) = record_answer(core::net::IpAddr::from(cfg.dns),plan.lookup,dns::T_AAAA);
                v4.aaaa=answer;
                v4.dns_transport=if dns_transport4 || received {Check::Passed}else{Check::Failed};
            }
            if external && cfg.link {v4.internet=if e.tcp||e.http_ok{Check::Passed}else{Check::Failed};}
        }
        if !running() { return; }
        ST.lock().families[0] = v4.clone();
        let (v6, portal6, http6, public6) = check_ipv6(external, compare, plan, &cfg, &cfg6, probes);
        if !running() { return; }
        let family_summary=crate::dual_health::summary(&v4,&v6);
        let families=[v4,v6];
        use crate::dual_health::Outcome;
        let diagnosis = match crate::dual_health::diagnose(&families,cfg.link,external,e.portal||portal6,e.http_ok||http6) {
            Some(Outcome::Healthy)=>Diagnosis::Healthy,
            Some(Outcome::Partial)=>Diagnosis::Partial,
            Some(Outcome::Portal)=>Diagnosis::Portal,
            Some(Outcome::Uncertain)=>Diagnosis::Uncertain,
            Some(Outcome::LocalOnly)=>Diagnosis::LocalOnly,
            Some(Outcome::Link)=>Diagnosis::Link,
            Some(Outcome::Address)=>Diagnosis::Address,
            Some(Outcome::Gateway)=>Diagnosis::Gateway,
            Some(Outcome::Dns)=>if (e.public_tested && e.public_dns && !e.dns) || public6 {Diagnosis::DnsServer}else{Diagnosis::Dns},
            Some(Outcome::Upstream)=>Diagnosis::Upstream,
            None=>health_rules::diagnose(e),
        };
        ST.lock().families=families;
        let quality = {
            let st = ST.lock();
            st.series.iter().skip(1).chain(st.series6.iter().skip(1))
                .chain(st.series.iter().take(1)).chain(st.series6.iter().take(1))
                .find_map(|s| health_rules::quality(s))
        };
        let (avg, loss) = quality.map(|(a, _, l)| (a, l)).unwrap_or((0, 0));
        let net = history_key(&cfg);
        *RUNS.lock() = store::runs(&net);
        let prev = RUNS.lock().last().cloned();
        let base = health_rules::baseline(&RUNS.lock());
        let mut notes = alloc::vec![family_summary.clone()];
        if let Some(n) = health_rules::change_note(prev.as_ref(), diagnosis) {
            notes.push(n);
        }
        if let Some(n) = health_rules::latency_note(avg, base) {
            notes.push(n);
        }
        let run = Run {
            at: util::date_label(),
            net,
            diag: diagnosis,
            avg,
            loss,
        };
        store::add_run(&run);
        RUNS.lock().push(run);
        {
            let mut r = RUNS.lock();
            let n = r.len();
            if n > 60 {
                r.drain(..n - 60);
            }
        }
        if ST.lock().quiet && prev.map(|p| p.diag.level() != diagnosis.level()).unwrap_or(false) {
            *NOTICE.lock() = Some(format!("Netzwerk: {}", diagnosis.verdict()));
        }
        ST.lock().notes = notes;
        let record = format!(
            "{} · {} · {}{}",
            util::date_label(),
            family_summary,
            diagnosis.title(),
            match quality {
                Some((avg, _, loss)) => format!(" · Ping {} · {}.{}% Verlust", util::fmt_us(avg), loss / 10, loss % 10),
                None => String::new(),
            }
        );
        {
            let mut st = ST.lock();
            st.diagnosis = Some(diagnosis);
            st.status = record.clone();
        }
        store::history(&record);
    }
}


fn record_answer(server: core::net::IpAddr, name: &str, kind:u16) -> (bool, crate::dual_health::Result) {
    use crate::dual_health::Result;
    if !running() { return (false, Result::NotTested); }
    let answer = dns::query_ip(server,name,kind,1200);
    if !running() { return (false, Result::NotTested); }
    let received = answer.is_ok();
    let valid = answer.ok().map(|a| !dns::answer_addresses(&a,name,kind).is_empty()).unwrap_or(false);
    (received, if valid {Result::Passed}else{Result::Failed})
}
fn check_ipv6(external:bool, compare:bool, plan: ProbePlan, cfg4: &util::NetCfg, initial6: &util::NetCfg6, probes: u16) -> (crate::dual_health::Family, bool, bool, bool) {
    use crate::dual_health::{Family,Result};
    let cfg=if plan.reference {*initial6} else {util::net_cfg6()};
    let link=util::net_cfg().link;
    let mut result=Family::configured(cfg.gateway!=[0;16],cfg.dns!=[0;16]);
    if cfg.global == [0;16] && cfg.link_local == [0;16] {
        for i in 0..4 { step6(i,0,"Nicht konfiguriert".into()); }
        return (Family::empty(),false,false,false);
    }
    if !running() { return (result,false,false,false); }
    let global=core::net::Ipv6Addr::from(cfg.global);
    let local=core::net::Ipv6Addr::from(cfg.link_local);
    let global_valid = !global.is_unspecified() && !global.is_multicast() && !global.is_loopback() && !global.is_unicast_link_local() && cfg.prefix>0 && cfg.prefix<=128;
    let valid=(global.is_unspecified() || global_valid) && (global_valid || local.is_unicast_link_local());
    result.address=if link && valid {Result::Passed}else{Result::Failed};
    step6(0,if result.address==Result::Passed {2}else{4},if !link {"Kein aktiver Netzwerk-Link".into()} else if !valid {"Ungültige IPv6-Konfiguration".into()} else if global_valid {"IPv6-Adresse und Präfix vorhanden".into()} else {"Nur Link-Local-Adresse vorhanden".into()});
    if result.address==Result::Failed {
        for i in 1..4 {step6(i,0,"Nicht geprüft – keine gültige Verbindung".into());}
        return (result,false,false,false);
    }
    if cfg.gateway!=[0;16] && running() {
        step6(1,1,"Prüfe IPv6-Router mit Ping…".into());
        let gateway=core::net::IpAddr::V6(cfg.gateway.into());
        let mut best=u32::MAX;
        for seq in 0..probes {
            if !running() { return (result,false,false,false); }
            let sample=util::ping_ip(gateway,54001+seq,500);
            ST.lock().series6[0].push(sample);
            best=best.min(sample);
            util::sleep_while(100,&RUN);
        }
        if !running() { return (result,false,false,false); }
        result.router=if best!=u32::MAX {Result::Passed}else{Result::Failed};
        step6(1,if best!=u32::MAX {2}else{3},if best!=u32::MAX {format!("Router antwortet: {}",util::fmt_us(best))}else{"Keine Ping-Antwort (Filter möglich)".into()});
    } else { step6(1,0,"Kein IPv6-Standardrouter".into()); }
    if !running() { return (result,false,false,false); }
    let mut detail=String::from("Kein IPv6-DNS-Server konfiguriert");
    if cfg.dns!=[0;16] {
        step6(2,1,"Frage IPv6-DNS-Server nach A und AAAA…".into());
        let server=core::net::IpAddr::V6(cfg.dns.into());
        let (a_received,a)=record_answer(server,plan.lookup,dns::T_A);
        let (aaaa_received,aaaa)=record_answer(server,plan.lookup,dns::T_AAAA);
        if !running() { return (result,false,false,false); }
        result.dns_transport=if a_received||aaaa_received{Result::Passed}else{Result::Failed};
        result.a=a; result.aaaa=aaaa;
        detail=format!("DNS-Transport {} · A {} · AAAA {}",result.dns_transport.label(),a.label(),aaaa.label());
    }
    let mut public_ok=false;
    if (external || compare) && global_valid && running() {
        step6(2,1,"Vergleiche IPv6-DNS mit öffentlichem Resolver…".into());
        let (_,answer)=record_answer(plan.compare6.parse().unwrap(),plan.compare_lookup,dns::T_AAAA);
        if !running() { return (result,false,false,false); }
        public_ok=answer==Result::Passed;
        ST.lock().public_tested=true;
        detail.push_str(&format!(" · öffentlicher DNS {}",answer.label()));
    }
    step6(2,if result.dns_usable(){2}else if result.dns_transport==Result::NotConfigured{0}else{4},detail);
    if !running() { return (result,false,false,false); }
    if !external || !global_valid {
        step6(3,0,if !external {"Externe Tests ausgeschaltet".into()}else{"Nur Link-Local: keine externe IPv6-Adresse".into()});
        return (result,false,false,public_ok);
    }
    step6(3,1,"Prüfe externe IPv6-Ziele und HTTP…".into());
    let mut tcp=false;
    for (n, ip) in plan.targets6.into_iter().enumerate() {
        if !running() { return (result,false,false,false); }
        let ip=ip.parse().unwrap();
        let sock=util::connect_ip(ip,443,1500);
        if sock!=u32::MAX {anyos_std::net::tcp_close(sock);tcp=true;}
        for seq in 0..probes {
            if !running() { return (result,false,false,false); }
            let sample=util::ping_ip(ip,54100+n as u16*16+seq,600);
            ST.lock().series6[n+1].push(sample);
            util::sleep_while(100,&RUN);
        }
    }
    if !running() { return (result,false,false,false); }
    let mut portal=false; let mut http_ok=false;
    let cfg4=if plan.reference {*cfg4} else {util::net_cfg()};
    let server=if cfg.dns!=[0;16] {Some(core::net::IpAddr::V6(cfg.dns.into()))} else if cfg4.dns!=[0;4] {Some(core::net::IpAddr::from(cfg4.dns))} else {None};
    if let Some(server)=server {
        let ip=dns::query_ip(server,plan.portal,dns::T_AAAA,1200).ok().and_then(|a|dns::answer_addresses(&a,plan.portal,dns::T_AAAA).into_iter().next());
        if let Some(ip)=ip.filter(|ip|running() && plan.allows_portal(*ip)) {
            if let Some((code,body))=util::http_get(ip,80,plan.portal,"/generate_204",8192,2000,&RUN) {
                http_ok=code==204&&body.trim().is_empty();
                portal=(300..400).contains(&code)||(code==200&&!body.trim().is_empty());
            }
        }
    }
    if !running() { return (result,false,false,false); }
    result.internet=if tcp||http_ok{Result::Passed}else{Result::Failed};
    step6(3,if http_ok&&tcp {2}else{3},format!("TCP 443 {} · HTTP {}",if tcp {"erreichbar"}else{"keine Verbindung"},if http_ok {"erwartete Antwort"}else if portal {"Umleitung/fremde Seite"}else{"keine eindeutige Antwort"}));
    (result,portal,http_ok,public_ok)
}
