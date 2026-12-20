//! Shareable diagnosis report. Private IPv4 addresses are masked (`a.b.c.x`);
//! no MAC addresses, own public IP or device names are included.
use crate::{
    health::State,
    health_rules::{self, redact_text, Run},
    util,
};
use anyos_std::{format, String};

pub fn build(s: &State, runs: &[Run]) -> String {
    const NAMES: [&str; 4] = ["Verbindung", "Router", "DNS", "Internet"];
    const MARK: [&str; 5] = ["nicht geprüft", "läuft", "OK", "Hinweis", "Fehler"];
    let mut out = String::from("# anySonar – Netzwerk-Gesundheitscheck\n\n");
    out.push_str(&format!("Zeitpunkt: {}\n\n", util::date_label()));
    // Network identity keys contain adapter and router identifiers. Keep them private.
    out.push_str("Netz: aktuelle Verbindung\n\n");
    match s.diagnosis {
        Some(d) => {
            out.push_str(&format!("## Ergebnis: {}\n\n{}\n\n{}\n\n", d.verdict(), d.title(), d.help()));
        }
        None => out.push_str("## Ergebnis\n\nKein abgeschlossener Check.\n\n"),
    }
    for n in &s.notes {
        out.push_str(&format!("- {}\n", redact_text(n)));
    }
    // Without addresses or countries: only whether traffic takes a detour.
    if crate::wan::verdict().suspicious() {
        out.push_str("- Die öffentliche IP gehört nicht zum Anschluss: vermutlich ist ein VPN oder Proxy aktiv (kann Latenz und Erreichbarkeit beeinflussen).\n");
    }
    out.push_str("\n## Adressfamilien\n\n");
    out.push_str(&format!("{}\n{}\n",s.families[0].detail("IPv4"),s.families[1].detail("IPv6")));
    for (family, steps) in [("IPv4", &s.steps), ("IPv6", &s.steps6)] {
        out.push_str(&format!("\n## {}-Detailschritte\n\n", family));
        for (i, st) in steps.iter().enumerate() {
            out.push_str(&format!(
                "{}. {} – {}: {}\n",
                i + 1,
                NAMES.get(i).copied().unwrap_or("?"),
                MARK.get(st.state as usize).copied().unwrap_or("?"),
                redact_text(&st.detail)
            ));
        }
    }
    out.push_str("\n## Qualität (Ping)\n\n");
    let mut any=false;
    for (family, series) in [("IPv4", &s.series), ("IPv6", &s.series6)] {
        let labels=["Router", "Externes Ziel 1", "Externes Ziel 2"];
        for (i, samples) in series.iter().enumerate() {
            if let Some((avg,jitter,loss))=health_rules::quality(samples) {
                any=true;
                out.push_str(&format!("- {} {}: Ø {} · Jitter {} · Verlust {}.{} %\n", family,labels.get(i).copied().unwrap_or("?"),util::fmt_us(avg),util::fmt_us(jitter),loss/10,loss%10));
            }
        }
    }
    if !any {
        out.push_str("Nicht bewertet (keine erfolgreichen Messungen).\n");
    }
    out.push_str("\nUpload und HD-/4K-Streaming wurden nicht gemessen (kein Speedtest).\n");
    if !runs.is_empty() {
        out.push_str("\n## Letzte Checks dieses Netzes\n\n");
        for r in runs.iter().rev().take(10) {
            out.push_str(&format!("- {} – {}\n", r.at, r.diag.verdict()));
        }
    }
    out
}
