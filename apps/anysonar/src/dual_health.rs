//! Family-specific evidence: record type and DNS transport are independent.
use alloc::{format, string::String};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Result {
    NotConfigured,
    NotTested,
    Passed,
    Failed,
}
impl Result {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotConfigured => "nicht konfiguriert",
            Self::NotTested => "nicht geprüft",
            Self::Passed => "OK",
            Self::Failed => "gestört",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Family {
    pub configured: bool,
    pub address: Result,
    pub router: Result,
    pub dns_transport: Result,
    pub a: Result,
    pub aaaa: Result,
    pub internet: Result,
}
impl Family {
    pub const fn empty() -> Self {
        Self {
            configured: false,
            address: Result::NotConfigured,
            router: Result::NotConfigured,
            dns_transport: Result::NotConfigured,
            a: Result::NotTested,
            aaaa: Result::NotTested,
            internet: Result::NotTested,
        }
    }
    pub fn configured(has_router: bool, has_dns: bool) -> Self {
        let mut f = Self::empty();
        f.configured = true;
        f.address = Result::NotTested;
        if has_router { f.router = Result::NotTested; }
        if has_dns { f.dns_transport = Result::NotTested; }
        f
    }
    pub fn dns_usable(&self) -> bool {
        self.dns_transport == Result::Passed && self.a == Result::Passed && self.aaaa == Result::Passed
    }
    pub fn working(&self) -> bool {
        self.configured && self.address == Result::Passed && self.internet == Result::Passed && self.dns_usable()
    }
    pub fn failed(&self) -> bool {
        self.configured && (self.address == Result::Failed || self.internet == Result::Failed
            || self.dns_transport == Result::Failed || self.a == Result::Failed || self.aaaa == Result::Failed
            || (self.router == Result::Failed && self.internet != Result::Passed))
    }
    pub fn label(&self) -> &'static str {
        if !self.configured { "nicht konfiguriert" }
        else if self.working() { "funktioniert" }
        else if self.failed() { "gestört" }
        else if self.internet == Result::Passed { "Internet erreichbar / DNS offen" }
        else { "nur lokal / unvollständig geprüft" }
    }
    pub fn detail(&self, name: &str) -> String {
        format!("{}: {} · Konfiguration {} · Router {} · DNS-Transport {} · A {} · AAAA {} · Internet {}",name,self.label(),self.address.label(),self.router.label(),self.dns_transport.label(),self.a.label(),self.aaaa.label(),self.internet.label())
    }
}
pub fn summary(v4: &Family, v6: &Family) -> String {
    format!("IPv4 {} · IPv6 {}", v4.label(), v6.label())
}


pub fn overall_level(families: &[Family; 2], fallback: u8) -> u8 {
    let reachable = families.iter().any(|f| f.address == Result::Passed && f.internet == Result::Passed);
    let dns = families.iter().any(Family::dns_usable);
    let failed = families.iter().any(Family::failed);
    if reachable && dns {
        if failed || fallback != 0 { 1 } else { 0 }
    } else {
        fallback.max(if failed { 2 } else { 0 })
    }
}

/// Combined diagnosis when an IPv6 configuration is present. Keep the detailed
/// legacy IPv4 diagnosis when neither family can supply stronger evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome { Healthy, Partial, Portal, Uncertain, LocalOnly, Link, Address, Gateway, Dns, Upstream }
pub fn diagnose(families: &[Family; 2], link: bool, external: bool, portal: bool, http_ok: bool) -> Option<Outcome> {
    let [v4, v6] = families;
    if !link { return Some(Outcome::Link); }
    if portal { return Some(Outcome::Portal); }
    let reachable = families.iter().any(|f| f.address == Result::Passed && f.internet == Result::Passed);
    let dns = families.iter().any(Family::dns_usable);
    let failed = families.iter().any(Family::failed);
    if reachable && dns {
        return Some(if failed { Outcome::Partial } else if http_ok { Outcome::Healthy } else { Outcome::Uncertain });
    }
    if reachable { return Some(Outcome::Dns); }
    if v6.configured && !v4.configured {
        return Some(if v6.address == Result::Failed { Outcome::Address }
            else if v6.router == Result::Failed { Outcome::Gateway }
            else if v6.dns_transport == Result::Failed || v6.a == Result::Failed || v6.aaaa == Result::Failed { Outcome::Dns }
            else if v6.internet == Result::Failed { Outcome::Upstream }
            else { Outcome::LocalOnly });
    }
    if !external && v4.configured && v6.configured {
        // Local tests may establish a working path via either family. A DNS
        // failure on one transport must not hide success on the other one.
        let local_ok = families.iter().any(|f| f.address == Result::Passed && !f.failed()
            && (f.router == Result::Passed || f.dns_usable()));
        if local_ok {
            return Some(if failed { Outcome::Partial } else { Outcome::LocalOnly });
        }
    }
    if !external && v6.address == Result::Passed && !v6.failed() && v4.address != Result::Passed {
        return Some(if failed { Outcome::Partial } else { Outcome::LocalOnly });
    }
    None
}
