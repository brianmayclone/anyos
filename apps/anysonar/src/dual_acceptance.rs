//! Native acceptance of the actual health and radar workers on an isolated VM.
use crate::{dual_health::Result as Check, health, scan, util};
use core::sync::atomic::Ordering;

pub fn run(ipv6_only: bool) {
    match check(ipv6_only) {
        Ok(()) => anyos_std::println!("SONAR_DUAL_ACCEPTANCE_OK"),
        Err(reason) => anyos_std::println!("SONAR_DUAL_ACCEPTANCE_FAIL {}", reason),
    }
}

fn check(ipv6_only: bool) -> Result<(), &'static str> {
    let start = util::now_ms();
    let cfg6 = loop {
        let cfg = util::net_cfg();
        let cfg6 = util::net_cfg6();
        if cfg.link && cfg6.global != [0; 16] && cfg6.gateway != [0; 16]
            && (cfg.ip == [0; 4]) == ipv6_only
        {
            break cfg6;
        }
        if util::now_ms().wrapping_sub(start) > 30_000 {
            return Err("expected network configuration not received");
        }
        util::sleep(200);
    };

    let cfg = util::net_cfg();
    anyos_std::println!("SONAR_DUAL_CFG IPv4={} mask={} gateway={} dns={} link={}",
        util::ip_str(&cfg.ip), util::ip_str(&cfg.mask), util::ip_str(&cfg.gw),
        util::ip_str(&cfg.dns), cfg.link);
    if !ipv6_only && !crate::health_rules::valid_config(cfg.ip, cfg.mask, cfg.gw) {
        return Err("dual stack IPv4 configuration");
    }
    let mut pool = util::Pool::new();
    health::start(&mut pool, false, false, true).map_err(|_| "health start")?;
    let start = util::now_ms();
    while pool.reap() {
        if util::now_ms().wrapping_sub(start) > 30_000 {
            health::stop();
            return Err("health timeout");
        }
        util::sleep(100);
    }
    {
        let state = health::ST.lock();
        anyos_std::println!("SONAR_DUAL_HEALTH {} | {}", state.families[0].detail("IPv4"), state.families[1].detail("IPv6"));
        let v6 = &state.families[1];
        if health::RUN.load(Ordering::Acquire)
            || state.diagnosis.is_none()
            || state.families[0].configured == ipv6_only
            || (!ipv6_only && state.families[0].address != Check::Passed)
            || !v6.configured
            || v6.address != Check::Passed
            || v6.router != Check::Passed
            || v6.internet != Check::NotTested
            || state.families[0].internet != Check::NotTested
            || state.public_tested
        {
            return Err("health evidence");
        }
    }

    health::start(&mut pool, false, false, true).map_err(|_| "cancel health start")?;
    util::sleep(100);
    health::stop();
    let start = util::now_ms();
    while pool.reap() {
        if util::now_ms().wrapping_sub(start) > 30_000 {
            return Err("cancel health timeout");
        }
        util::sleep(100);
    }
    {
        let state = health::ST.lock();
        if health::RUN.load(Ordering::Acquire) || state.diagnosis.is_some()
            || state.steps.iter().chain(state.steps6.iter()).any(|step| step.state == 1)
        {
            return Err("cancel health terminal state");
        }
    }
    anyos_std::println!("SONAR_DUAL_CANCELLATION_OK");

    if !scan::start(&mut pool) {
        return Err("radar start");
    }
    let start = util::now_ms();
    let result = loop {
        let state = scan::ST.lock();
        if state.phase == scan::Phase::Live {
            let own = state.devices.iter().filter(|d| d.is_self).collect::<alloc::vec::Vec<_>>();
            let gw = core::net::IpAddr::V6(cfg6.gateway.into());
            let gateway = state.devices.iter().find(|d| d.addresses.iter().any(|a| a.target.ip == gw));
            let valid = own.len() == 1
                && own[0].addresses.iter().any(|a| a.target.ip == core::net::IpAddr::V6(cfg6.global.into()))
                && own[0].addresses.iter().any(|a| a.target.ip == core::net::IpAddr::V6(cfg6.link_local.into()) && a.target.zone.is_some())
                && own[0].addresses.iter().any(|a| a.target.ip.is_ipv4()) != ipv6_only
                && gateway.map(|d| d.addresses.iter().any(|a| a.target.ip == gw && a.online)).unwrap_or(false)
                && (!ipv6_only || state.range_count == 0);
            anyos_std::println!("SONAR_DUAL_RADAR self={} devices={} gateway={}", own.len(), state.devices.len(), gateway.is_some());
            break if valid { Ok(()) } else { Err("radar inventory") };
        }
        if state.phase == scan::Phase::Error || util::now_ms().wrapping_sub(start) > 90_000 {
            break Err("radar timeout or error");
        }
        drop(state);
        util::sleep(100);
    };
    scan::stop();
    while pool.reap() {
        util::sleep(100);
    }
    result
}
