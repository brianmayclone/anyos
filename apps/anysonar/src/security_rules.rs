//! Evidence-only security summaries. No probing or protocol inference.
use alloc::vec::Vec;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finding { pub title: &'static str, pub remedy: &'static str, pub weight: u8 }
pub fn findings(port: u16, udp: bool, service: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if udp { return out; }
    if service == "SMBv1" { out.push(Finding { title: "SMBv1 erkannt", remedy: "SMBv1 am Server deaktivieren und SMB2/3 verwenden.", weight: 15 }); }
    match port {
        23 => out.push(Finding { title: "Telnet erreichbar", remedy: "Telnet deaktivieren oder auf ein isoliertes Netz begrenzen. SSH verwenden.", weight: 15 }),
        21 => out.push(Finding { title: "FTP erreichbar", remedy: "TLS-Konfiguration prüfen oder SFTP verwenden. Verschlüsselung wurde nicht geprüft.", weight: 3 }),
        6379|27017|3306|5432|1433 => out.push(Finding { title: "Datenbank erreichbar", remedy: "Zugriff auf benötigte Clients begrenzen und Anmeldung prüfen. Authentifizierung ist ungeprüft.", weight: 3 }),
        3389|5900..=5909 => out.push(Finding { title: "Fernzugriff erreichbar", remedy: "Zugriff auf vertrauenswürdige Clients begrenzen und Updates prüfen.", weight: 3 }),
        _ => {}
    }
    out
}
pub fn score(weights: impl Iterator<Item=u8>) -> u8 { 100u8.saturating_sub(weights.fold(0u8, |a,b| a.saturating_add(b))) }
