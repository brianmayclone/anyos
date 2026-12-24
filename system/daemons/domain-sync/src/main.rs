// SPDX-License-Identifier: MIT
//! Boot and periodic refresh of machine-scoped interactive logon rights.
#![no_std]
#![no_main]
use anyos_std::{fs, process, sys, users};
use libsvc::ServiceLifecycle;
anyos_std::entry!(main);

#[path = "../../../compositor/settings/src/domain.rs"]
mod domain;
#[path = "../../../compositor/settings/src/gpo.rs"]
mod gpo;
#[path = "../../../compositor/settings/src/locator.rs"]
mod locator;
mod schedule;
#[path = "../../../compositor/settings/src/sysvol.rs"]
mod sysvol;

fn publish(service: &mut Option<ServiceLifecycle>, status: &str, changed: Option<u32>) {
    if let Some(s) = service.as_mut() {
        let _ = s.set_health(status);
        if let Some(n) = changed {
            let mut now = [0; 8];
            sys::time(&mut now);
            let stamp = alloc::format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                u16::from_le_bytes([now[0], now[1]]),
                now[2],
                now[3],
                now[4],
                now[5],
                now[6]
            );
            let _ = s.set_detail("last_success", &stamp);
            let _ = s.set_detail("profiles_changed", &alloc::format!("{n}"));
        }
    }
}

fn main() {
    if process::getuid() != 0 {
        process::exit(1);
    }
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let once = process::args(&mut args).trim() == "--once";
    let mut service = ServiceLifecycle::connect("domain-sync").ok();
    if !once {
        if let Some(s) = service.as_mut() {
            let _ = s.notify_starting();
            let _ = s.notify_ready();
        }
    }
    let mut failures = 0;
    loop {
        let machine = binding();
        // Do not log LDAP, IO or credential-bearing transport error details.
        let (status, changed) = match domain::sync_rights() {
            Ok(None) => ("unconfigured", None),
            // An unassigned right is not an explicit empty assignment.
            Ok(Some((_, _, _, _, rights)))
                if rights.is_empty() && machine.is_some() && binding() == machine =>
            {
                ("current", Some(0))
            }
            Ok(Some((dns, netbios, dc, pin, rights)))
                if machine.is_some() && binding() == machine =>
            {
                match users::sync_directory_rights(&dns, &netbios, &dc, &pin, &rights) {
                    u32::MAX => ("update-failed", None),
                    n => ("current", Some(n)),
                }
            }
            _ => ("refresh-failed", None),
        };
        publish(&mut service, status, changed);
        let failed = changed.is_none() && status != "unconfigured";
        if once {
            anyos_std::println!("domain-sync: {}", status);
            process::exit(if failed { 1 } else { 0 });
        }
        let mut random = [0; 2];
        sys::random(&mut random);
        let seconds = schedule::delay(
            &mut failures,
            failed,
            changed.is_some(),
            u16::from_le_bytes(random),
        );
        let mut remaining = seconds;
        while remaining != 0 {
            let slice = remaining.min(30);
            process::sleep(slice * 1000);
            if binding() != machine {
                break;
            }
            remaining -= slice;
        }
    }
}

fn binding() -> Option<(u32, u32)> {
    let mut st = [0; 7];
    (fs::lstat("/System/users/directory/machine.conf", &mut st) == 0
        && st[3] == 0
        && st[5] & 0xee == 0)
        .then_some((st[1], st[6]))
}
