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
    pub diagnosis: Option<Diagnosis>,
    /// Ping series: [0] gateway, [1] and [2] the two external targets.
    pub series: Vec<Vec<u32>>,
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
    diagnosis: None,
    series: Vec::new(),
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

pub fn load_runs() {
    *RUNS.lock() = store::runs(&util::own_subnet());
    LOADED.store(true, Ordering::Release);
}
pub fn take_notice() -> Option<String> {
    NOTICE.lock().take()
}
pub static RUN: AtomicBool = AtomicBool::new(false);
pub fn start(pool: &mut util::Pool, external: bool, compare_dns: bool, quiet: bool) -> Result<(), String> {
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
        diagnosis: None,
        series: (0..3).map(|_| Vec::new()).collect(),
        status: "Prüfe Netzwerk…".into(),
        external,
        compare_dns,
        public_tested: false,
        quiet,
        notes: Vec::new(),
    };
    load_runs();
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
fn worker() {
    let cfg = util::net_cfg();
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
    if running() && cfg.gw != [0; 4] && cfg.link {
        step(1, 1, "Prüfe Router mit ARP und Ping…".into());
        anyos_std::net::arp_sweep(&cfg.gw, 1);
        // Take every sample even if the first echo is lost; ARP alone is enough.
        let mut rtt = u32::MAX;
        let mut arp = false;
        for seq in 0..PROBES {
            if !running() { break; }
            let sample = scan::ping_us(&cfg.gw, 53001 + seq, 500);
            rtt = rtt.min(sample);
            ST.lock().series[0].push(sample);
            arp |= anyos_std::net::arp_table_aged().iter()
                .any(|a| a.ip == cfg.gw && a.age_ms < 3000 && a.mac != [0; 6]);
            util::sleep_while(100, &RUN);
        }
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
        step(1, 3, "Kein Gateway oder kein Link".into());
    }
    if running() && cfg.link && cfg.ip != [0;4] {
        step(2, 1, "Frage den konfigurierten DNS-Server…".into());
        let t0 = util::now_ms();
        let answer = if cfg.dns != [0; 4] { dns::query(cfg.dns, "example.com", dns::T_A, 1200).ok() } else { None };
        dns_transport4=answer.is_some();
        let dns_ms = util::now_ms().wrapping_sub(t0);
        e.dns = answer
            .as_ref()
            .map(|a| a.rcode == 0 && a.records.iter().any(|r| r.rtype == dns::T_A && r.section == 0 && util::parse_ip(&r.data).is_some()))
            .unwrap_or(false);
        let a_set = |a: &dns::Answer| -> Vec<String> {
            a.records.iter().filter(|r| r.rtype == dns::T_A && r.section == 0 && util::parse_ip(&r.data).is_some()).map(|r| r.data.clone()).collect()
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
                dns::query(ip, "example.com", dns::T_A, 1200)
                    .ok()
                    .filter(|a| a.rcode == 0 && a.records.iter().any(|r| r.rtype == dns::T_A && r.section == 0 && util::parse_ip(&r.data).is_some()))
                    .map(|a| a_set(&a))
            };
            let mut worked = None;
            for ip in [[9, 9, 9, 9], [1, 1, 1, 1]] {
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
        step(2, if e.dns { 2 } else { 4 }, detail);
    } else {
        step(2, 3, "Kein DNS-Server oder kein Link".into());
    }
    if running() && external && cfg.link && cfg.ip != [0;4] {
        step(3, 1, "Prüfe externe IPs, TCP 443 und HTTP-Prüfantwort…".into());
        for (n, ip) in [[1, 1, 1, 1], [9, 9, 9, 9]].into_iter().enumerate() {
            if !running() {
                break;
            }
            let sock = anyos_std::net::tcp_connect(&ip, 443, 1500);
            if sock != u32::MAX {
                e.tcp = true;
                anyos_std::net::tcp_close(sock);
            }
            for seq in 0..PROBES {
                if !running() {
                    break;
                }
                let rtt = scan::ping_us(&ip, 53100 + n as u16 * 16 + seq, 600);
                ST.lock().series[1 + n].push(rtt);
                util::sleep_while(100, &RUN);
            }
        }
        // Router vs provider: does a hop behind the router answer a TTL-2 probe?
        if running() && cfg.gw != [0; 4] {
            let hop = anyos_std::net::trace_probe(&[1, 1, 1, 1], 2, 53200, 1000);
            e.provider_tested = running();
            e.provider_hop = hop.map(|h| h.from != cfg.gw && h.from != [0; 4]).unwrap_or(false);
        }
        if running() && cfg.dns != [0; 4] {
            // Keep this stage bounded and cancellable between DNS and HTTP.
            let probe_ip = dns::query(cfg.dns, "connectivitycheck.gstatic.com", dns::T_A, 1200)
                .ok().filter(|a| a.rcode == 0).and_then(|a| a.records.iter()
                    .filter(|r| r.rtype == dns::T_A && r.section == 0)
                    .find_map(|r| util::parse_ip(&r.data)));
            if let Some(ip) = probe_ip.filter(|_| running()) {
                if let Some((code, body)) = util::http_get(
                    ip,
                    80,
                    "connectivitycheck.gstatic.com",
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
        let mut v4=Family::empty();v4.configured=cfg.ip!=[0;4];
        if v4.configured {
            v4.address=if e.address&&e.link{Check::Passed}else{Check::Failed};
            v4.router=if e.gateway {Check::Passed}else{Check::Failed};
            v4.dns_transport=if cfg.dns==[0;4]{Check::NotConfigured}else if dns_transport4{Check::Passed}else{Check::Failed};
            v4.a=if e.dns{Check::Passed}else{Check::Failed};
            if external {v4.internet=if e.tcp||e.http_ok{Check::Passed}else{Check::Failed};}
            if cfg.dns!=[0;4] && running() {v4.aaaa=record_answer(core::net::IpAddr::from(cfg.dns),dns::T_AAAA);}
        }
        let v6=check_ipv6(external);
        if !running(){let mut st=ST.lock();st.status=String::from("Gesundheitscheck abgebrochen");return;}
        let mut diagnosis=health_rules::diagnose(e);
        if !v4.configured && v6.configured {
            diagnosis=if v6.address==Check::Failed{Diagnosis::Address}
                else if v6.internet==Check::Passed && v6.dns_transport==Check::Passed{Diagnosis::Healthy}
                else if v6.dns_transport==Check::Failed{Diagnosis::Dns}
                else if v6.internet==Check::Failed{Diagnosis::Upstream}
                else{Diagnosis::LocalOnly};
        }
        let family_summary=crate::dual_health::summary(&v4,&v6);
        ST.lock().families=[v4,v6];
        let quality = {
            let st = ST.lock();
            st.series
                .iter()
                .rev()
                .find_map(|s| health_rules::quality(s))
        };
        let (avg, loss) = quality.map(|(a, _, l)| (a, l)).unwrap_or((0, 0));
        let net = util::own_subnet();
        let prev = RUNS.lock().last().cloned();
        let base = health_rules::baseline(&RUNS.lock());
        let mut notes = alloc::vec![family_summary];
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
            util::own_subnet(),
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
    } else {
        let mut st = ST.lock();
        st.status = "Gesundheitscheck abgebrochen".into();
        for s in &mut st.steps {
            if s.state <= 1 {
                s.state = 0;
                s.detail = "Abgebrochen".into();
            }
        }
    }
    RUN.store(false, Ordering::Release);
}


fn record_answer(server:core::net::IpAddr,kind:u16)->crate::dual_health::Result{
    use crate::dual_health::Result;
    if !running(){return Result::NotTested;}
    let answer=dns::query_ip(server,"example.com",kind,1200);
    if answer.ok().filter(|a|a.rcode==0).map(|a|a.records.iter().any(|r|r.section==0 && r.rtype==kind && crate::address::Target::parse(&r.data).ok().map(|t|match (kind,t.ip){(dns::T_A,core::net::IpAddr::V4(_))|(dns::T_AAAA,core::net::IpAddr::V6(_))=>true,_=>false}).unwrap_or(false))).unwrap_or(false){Result::Passed}else{Result::Failed}
}
fn check_ipv6(external:bool)->crate::dual_health::Family{
    use crate::dual_health::{Family,Result};
    let cfg=util::net_cfg6();let mut result=Family::empty();
    result.configured=cfg.global!=[0;16]||cfg.link_local!=[0;16];
    if !result.configured||!running(){return result;}
    result.address=if util::net_cfg().link && (cfg.global==[0;16]||(cfg.prefix>0&&cfg.prefix<=128)){Result::Passed}else{Result::Failed};
    if result.address==Result::Failed{return result;}
    result.router=if cfg.gateway==[0;16]{Result::NotConfigured}else if util::ping_ip(core::net::IpAddr::V6(cfg.gateway.into()),54001,800)!=u32::MAX{Result::Passed}else{Result::Failed};
    if cfg.dns!=[0;16]&&running(){
        let server=core::net::IpAddr::V6(cfg.dns.into());
        let a=dns::query_ip(server,"example.com",dns::T_A,1200);
        let aaaa=if running(){dns::query_ip(server,"example.com",dns::T_AAAA,1200).ok()}else{None};
        result.dns_transport=if a.is_ok()||aaaa.is_some(){Result::Passed}else{Result::Failed};
        result.a=if a.as_ref().ok().filter(|a|a.rcode==0).map(|a|a.records.iter().any(|r|r.section==0&&r.rtype==dns::T_A&&util::parse_ip(&r.data).is_some())).unwrap_or(false){Result::Passed}else{Result::Failed};
        result.aaaa=if aaaa.as_ref().filter(|a|a.rcode==0).map(|a|a.records.iter().any(|r|r.section==0&&r.rtype==dns::T_AAAA&&crate::address::Target::parse(&r.data).ok().map(|t|t.ip.is_ipv6()).unwrap_or(false))).unwrap_or(false){Result::Passed}else{Result::Failed};
    }
    if external&&running(){
        let ip="2606:4700:4700::1111".parse().unwrap();let sock=util::connect_ip(ip,443,1500);
        result.internet=if sock!=u32::MAX{anyos_std::net::tcp_close(sock);Result::Passed}else{Result::Failed};
    }
    result
}
