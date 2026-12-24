//! Evidence-only security summaries. No probing or protocol inference.
use alloc::vec::Vec;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finding { pub title: &'static str, pub remedy: &'static str, pub weight: u8 }
pub fn findings(port: u16, udp: bool, service: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if udp { return out; }
    if service == "SMBv1" { out.push(Finding { title: "SMBv1 detected", remedy: "Turn SMBv1 off on the server and use SMB2/3.", weight: 15 }); }
    match port {
        23 => out.push(Finding { title: "Telnet reachable", remedy: "Turn Telnet off or limit it to an isolated network. Use SSH.", weight: 15 }),
        21 => out.push(Finding { title: "FTP reachable", remedy: "Check the TLS configuration or use SFTP. Encryption was not checked.", weight: 3 }),
        6379|27017|3306|5432|1433 => out.push(Finding { title: "Database reachable", remedy: "Limit access to the clients that need it and check the sign-in. Authentication is not checked.", weight: 3 }),
        3389|5900..=5909 => out.push(Finding { title: "Remote access reachable", remedy: "Limit access to trusted clients and check updates.", weight: 3 }),
        _ => {}
    }
    out
}
pub fn score(weights: impl Iterator<Item=u8>) -> u8 { 100u8.saturating_sub(weights.fold(0u8, |a,b| a.saturating_add(b))) }
