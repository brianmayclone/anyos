//! Bounded evidence and per-network user decisions, independent of OS APIs.
use alloc::{string::String, vec::Vec};
pub const MAX_FINDINGS: usize = 512;
pub const MAX_HISTORY: usize = 120;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub network: String,
    pub subject: String,
    pub code: String,
    pub title: String,
    pub remedy: String,
    pub weight: u8,
    pub at: String,
    pub current: bool,
    pub active: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acceptance {
    pub network: String,
    pub subject: String,
    pub code: String,
    pub reason: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub network: String,
    pub at: String,
    pub score: u8,
    pub checks: u32,
    pub findings: u32,
}
#[derive(Default)]
pub struct Model {
    pub evidence: Vec<Evidence>,
    pub accepted: Vec<Acceptance>,
    pub history: Vec<History>,
}
impl Model {
    pub fn observe(&mut self, e: Evidence) {
        if let Some(old) = self
            .evidence
            .iter_mut()
            .find(|x| x.network == e.network && x.subject == e.subject && x.code == e.code)
        {
            *old = e;
            return;
        }
        if self.evidence.len() >= MAX_FINDINGS {
            let victim = self
                .evidence
                .iter()
                .position(|x| !x.active || !x.current || x.weight == 0);
            if let Some(i) = victim {
                self.evidence.remove(i);
            } else if e.active && e.current && e.weight > 0 {
                let (index, lowest) = self
                    .evidence
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.weight)
                    .unwrap();
                if e.weight <= lowest.weight {
                    return;
                }
                self.evidence.remove(index);
            } else {
                return;
            }
        }
        self.evidence.push(e);
    }
    pub fn accept(&mut self, network: &str, subject: &str, code: &str, reason: &str) -> bool {
        let reason = reason.trim();
        if reason.is_empty() || reason.len() > 240 {
            return false;
        }
        if let Some(a) = self
            .accepted
            .iter_mut()
            .find(|a| a.network == network && a.subject == subject && a.code == code)
        {
            a.reason = reason.into();
            return true;
        }
        if self.accepted.len() >= MAX_FINDINGS {
            return false;
        }
        self.accepted.push(Acceptance {
            network: network.into(),
            subject: subject.into(),
            code: code.into(),
            reason: reason.into(),
        });
        true
    }
    pub fn revoke(&mut self, network: &str, subject: &str, code: &str) {
        self.accepted
            .retain(|a| !(a.network == network && a.subject == subject && a.code == code));
    }
    pub fn reason(&self, e: &Evidence) -> Option<&str> {
        self.accepted
            .iter()
            .find(|a| a.network == e.network && a.subject == e.subject && a.code == e.code)
            .map(|a| a.reason.as_str())
    }
    pub fn score(&self, network: &str) -> Option<u8> {
        let mut checked = false;
        let mut penalty = 0u16;
        for e in &self.evidence {
            if e.network == network && e.current {
                checked = true;
                if e.active && self.reason(e).is_none() {
                    penalty = penalty.saturating_add(e.weight as u16);
                }
            }
        }
        if checked {
            Some(100u16.saturating_sub(penalty) as u8)
        } else {
            None
        }
    }
    pub fn checkpoint(&mut self, network: &str, at: &str) {
        let Some(score) = self.score(network) else {
            return;
        };
        let checks = self
            .evidence
            .iter()
            .filter(|e| e.network == network && e.current)
            .count() as u32;
        let findings = self
            .evidence
            .iter()
            .filter(|e| e.network == network && e.current && e.active && e.weight > 0)
            .count() as u32;
        let h = History {
            network: network.into(),
            at: at.into(),
            score,
            checks,
            findings,
        };
        if self.history.last() == Some(&h) {
            return;
        }
        if self.history.len() >= MAX_HISTORY {
            self.history.remove(0);
        }
        self.history.push(h);
    }
}

/// Redacted exports deliberately omit all persisted free text.
pub fn redacted_line(e: &Evidence, accepted: bool) -> String {
    let label=match e.code.as_str(){
        "Telnet erreichbar"=>"Telnet erreichbar. SSH verwenden oder Zugriff begrenzen.",
        "FTP erreichbar"=>"FTP erreichbar. Verschlüsselung prüfen oder SFTP verwenden.",
        "SMBv1 erkannt"=>"SMBv1 erkannt. SMB2/3 verwenden.",
        "Datenbank erreichbar"=>"Datenbank erreichbar. Clientzugriff und Anmeldung prüfen.",
        "Fernzugriff erreichbar"=>"Fernzugriff erreichbar. Zugriff und Updates prüfen.",
        "gateway-mac"=>"Gateway-MAC hat sich geändert. Router und Verbindung prüfen.",
        "wifi-security"=>"WLAN-Schutz prüfen. WPA2-AES oder WPA3 verwenden.",
        "certificate-validation"=>"Zertifikatsprüfung fehlgeschlagen. CA, Hostname und Systemzeit prüfen.",
        "dns-difference"=>"DNS-Resolver unterscheiden sich. Cache, CDN oder Filter sind mögliche Ursachen.",
        _=>"Gespeicherter Sicherheitsbefund. Details sind geschwärzt."
    };
    alloc::format!(
        "[Gerät geschwärzt] · {} · Gewicht {} · {} · {}\n",label,
        e.weight,
        if e.current { "aktuell" } else { "historisch" },
        if accepted { "akzeptiert" } else { "offen" }
    )
}
