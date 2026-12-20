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
    pub fn label(&self) -> &'static str {
        if !self.configured {
            "nicht konfiguriert"
        } else if self.address != Result::Failed
            && self.internet == Result::Passed
            && self.dns_transport == Result::Passed
        {
            "funktioniert"
        } else if self.address == Result::Failed
            || self.internet == Result::Failed
            || self.dns_transport == Result::Failed
        {
            "gestört"
        } else {
            "nur lokal / unvollständig geprüft"
        }
    }
    pub fn detail(&self, name: &str) -> String {
        format!("{}: {} · Konfiguration {} · Router {} · DNS-Transport {} · A {} · AAAA {} · Internet {}",name,self.label(),self.address.label(),self.router.label(),self.dns_transport.label(),self.a.label(),self.aaaa.label(),self.internet.label())
    }
}
pub fn summary(v4: &Family, v6: &Family) -> String {
    format!("IPv4 {} · IPv6 {}", v4.label(), v6.label())
}


pub fn overall_level(families:&[Family;2],fallback:u8)->u8{
    let working=families.iter().any(|f|f.label()=="funktioniert");
    let failed=families.iter().any(|f|f.configured&&f.label()=="gestört");
    if working{if failed{1}else{0}}else{fallback.max(if failed{2}else{0})}
}
