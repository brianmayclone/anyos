//! Exercise the production health worker on the dedicated reference network.
use crate::{dual_health::Result as Check, health, health_rules::Diagnosis, util};
use core::sync::atomic::Ordering;

pub fn run(case: &str, ipv4_only: bool, ipv6_only: bool) {
    match check(case, ipv4_only, ipv6_only) {
        Ok(()) => anyos_std::println!("SONAR_HEALTH_REFERENCE_OK {}", case),
        Err(reason) => anyos_std::println!("SONAR_HEALTH_REFERENCE_FAIL {} {}", case, reason),
    }
}

fn check(case: &str, ipv4_only: bool, ipv6_only: bool) -> Result<(), &'static str> {
    if ipv4_only && ipv6_only { return Err("conflicting family modes"); }
    if !matches!(case, "happy" | "nxdomain" | "transport-fail" | "portal" | "split" | "http-fail" | "http-timeout" | "tcp-fail" | "upstream-fail" | "cancel" | "local") {
        return Err("unknown case");
    }
    if case == "split" && (ipv4_only || ipv6_only) { return Err("split needs dual stack"); }
    let started = util::now_ms();
    loop {
        let cfg4 = util::net_cfg();
        let cfg6 = util::net_cfg6();
        if cfg4.link && (cfg4.ip == [0;4]) == ipv6_only
            && (cfg6.global == [0;16]) == ipv4_only
            && (ipv6_only || cfg4.ip == [10,72,0,10])
            && (ipv4_only || cfg6.global == "fd72::10".parse::<core::net::Ipv6Addr>().unwrap().octets()) {
            break;
        }
        if util::now_ms().wrapping_sub(started) > 30_000 {
            return Err("reference interface configuration");
        }
        util::sleep(100);
    }

    let mut pool = util::Pool::new();
    health::start_reference(&mut pool, case != "local").map_err(|_| "reference health start")?;
    if case == "cancel" {
        // Cancel an actual running worker and require its terminal UI state.
        util::sleep(100);
        health::stop();
    }
    let started = util::now_ms();
    while pool.reap() {
        if util::now_ms().wrapping_sub(started) > 60_000 {
            health::stop();
            return Err("health timeout");
        }
        util::sleep(100);
    }

    let state = health::ST.lock();
    anyos_std::println!("SONAR_HEALTH_REFERENCE_EVIDENCE {:?} | {} | {}",
        state.diagnosis, state.families[0].detail("IPv4"), state.families[1].detail("IPv6"));
    if health::RUN.load(Ordering::Acquire)
        || state.steps.iter().chain(state.steps6.iter()).any(|step| step.state == 1) {
        return Err("unfinished health state");
    }
    if case == "cancel" {
        return if state.diagnosis.is_none() { Ok(()) } else { Err("cancelled run persisted a verdict") };
    }

    let active = [!ipv6_only, !ipv4_only];
    for (i, family) in state.families.iter().enumerate() {
        if !active[i] {
            // A solely link-local IPv6 address is valid even on an IPv4-only
            // network, but cannot supply external transport evidence.
            if family.internet != Check::NotTested || family.dns_transport != Check::NotConfigured {
                return Err("inactive family attempted external transport");
            }
            continue;
        }
        if !family.configured || family.address != Check::Passed || family.router != Check::Passed {
            return Err("reference link/router evidence");
        }
        let dns_bad = case == "nxdomain" || case == "transport-fail" || (case == "split" && i == 0);
        let expected_dns = if dns_bad { Check::Failed } else { Check::Passed };
        let expected_transport = if case == "transport-fail" { Check::Failed } else { Check::Passed };
        if family.a != expected_dns || family.aaaa != expected_dns
            || family.dns_transport != expected_transport {
            return Err("DNS evidence");
        }
        let expected_internet = match case {
            "local" => Check::NotTested,
            "upstream-fail" => Check::Failed,
            _ => Check::Passed,
        };
        if family.internet != expected_internet {
            return Err("Internet evidence");
        }
        let steps = if i == 0 { &state.steps } else { &state.steps6 };
        match case {
            "happy" if steps[3].state != 2 => return Err("HTTP/TCP success evidence"),
            "http-fail" | "http-timeout" | "tcp-fail" | "portal" | "upstream-fail" if steps[3].state != 3 => return Err("HTTP/TCP warning evidence"),
            "local" if steps[3].state != 0 => return Err("disabled external evidence"),
            _ => {}
        }
    }
    if state.public_tested != (case != "local") {
        return Err("public comparison evidence");
    }
    let expected = match case {
        "happy" | "tcp-fail" => Diagnosis::Healthy,
        "nxdomain" | "transport-fail" => Diagnosis::DnsServer,
        "split" => Diagnosis::Partial,
        "portal" => Diagnosis::Portal,
        "http-fail" | "http-timeout" => Diagnosis::Uncertain,
        "upstream-fail" => Diagnosis::Upstream,
        "local" => Diagnosis::LocalOnly,
        _ => return Err("unknown final case"),
    };
    if state.diagnosis != Some(expected) { return Err("combined diagnosis"); }
    Ok(())
}
