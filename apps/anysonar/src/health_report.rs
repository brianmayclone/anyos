//! Shareable diagnosis report. Private IPv4 addresses are masked (`a.b.c.x`);
//! no MAC addresses, own public IP or device names are included.
use crate::{
    health::State,
    health_rules::{self, redact_text, Run},
    util,
};
use anyos_std::{format, String};

pub fn build(s: &State, runs: &[Run]) -> String {
    const NAMES: [&str; 4] = ["Connection", "Router", "DNS", "Internet"];
    const MARK: [&str; 5] = ["not checked", "running", "OK", "Notice", "Error"];
    let mut out = String::from("# anySonar – Network health check\n\n");
    out.push_str(&tr!("Time: {}\n\n", util::date_label()));
    // Network identity keys contain adapter and router identifiers. Keep them private.
    out.push_str(crate::tr::t("Network: current connection\n\n"));
    match s.diagnosis {
        Some(d) => {
            out.push_str(&tr!("## Result: {}\n\n{}\n\n{}\n\n", d.verdict(), d.title(), d.help()));
        }
        None => out.push_str(crate::tr::t("## Result\n\nNo completed check.\n\n")),
    }
    for n in &s.notes {
        out.push_str(&format!("- {}\n", redact_text(crate::tr::t(n))));
    }
    // Without addresses or countries: only whether traffic takes a detour.
    if crate::wan::verdict().suspicious() {
        out.push_str(crate::tr::t("- The public IP does not belong to this connection: a VPN or proxy is probably active (it can affect latency and reachability).\n"));
    }
    out.push_str(crate::tr::t("\n## Address families\n\n"));
    out.push_str(&format!("{}\n{}\n",s.families[0].detail("IPv4"),s.families[1].detail("IPv6")));
    for (family, steps) in [("IPv4", &s.steps), ("IPv6", &s.steps6)] {
        out.push_str(&tr!("\n## {} detail steps\n\n", family));
        for (i, st) in steps.iter().enumerate() {
            out.push_str(&tr!("{}. {} – {}: {}\n",
                i + 1,
                NAMES.get(i).copied().unwrap_or("?"),
                MARK.get(st.state as usize).copied().unwrap_or("?"),
                redact_text(&st.detail)
            ));
        }
    }
    out.push_str(crate::tr::t("\n## Quality (ping)\n\n"));
    let mut any=false;
    for (family, series) in [("IPv4", &s.series), ("IPv6", &s.series6)] {
        let labels=["Router", "External target 1", "External target 2"];
        for (i, samples) in series.iter().enumerate() {
            if let Some((avg,jitter,loss))=health_rules::quality(samples) {
                any=true;
                out.push_str(&tr!("- {} {}: Ø {} · Jitter {} · Loss {}.{} %\n", family,labels.get(i).copied().unwrap_or("?"),util::fmt_us(avg),util::fmt_us(jitter),loss/10,loss%10));
            }
        }
    }
    if !any {
        out.push_str(crate::tr::t("Not rated (no successful measurements).\n"));
    }
    out.push_str(crate::tr::t("\nUpload and HD/4K streaming were not measured (no speed test).\n"));
    if !runs.is_empty() {
        out.push_str(crate::tr::t("\n## Latest checks of this network\n\n"));
        for r in runs.iter().rev().take(10) {
            out.push_str(&tr!("- {} – {}\n", r.at, r.diag.verdict()));
        }
    }
    out
}
