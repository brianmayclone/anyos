//! Host-only tests of anySonar's access check (public IP vs. own connection)
//! and the UPnP IGD helpers.
//! rustc --edition=2021 --test tests/anysonar_wan.rs -o /tmp/anysonar-wan && /tmp/anysonar-wan
extern crate alloc;
#[path = "../apps/anysonar/src/geo_db.rs"]
#[allow(dead_code)]
mod geo_db;
#[path = "../apps/anysonar/src/wan_rules.rs"]
#[allow(dead_code)]
mod wan_rules;
use core::net::IpAddr;
use wan_rules::*;

fn ip(s: &str) -> Option<IpAddr> {
    Some(s.parse().unwrap())
}
const DE: Cc = *b"DE";
const NL: Cc = *b"NL";

fn base() -> Inputs {
    Inputs { public: ip("93.184.216.34"), public_cc: Some(DE), ..Inputs::default() }
}

#[test]
fn unknown_without_public_ip_or_reference() {
    assert_eq!(evaluate(&Inputs::default()), Verdict::Unknown);
    assert_eq!(evaluate(&base()), Verdict::Unknown);
    let mut i = base();
    i.public_cc = None;
    i.home = Some(DE);
    assert_eq!(evaluate(&i), Verdict::Unknown);
}

#[test]
fn router_wan_address_decides_first() {
    let mut i = base();
    i.router = i.public;
    i.router_cc = Some(DE);
    i.home = Some(NL); // a stale remembered country must not win
    assert_eq!(evaluate(&i), Verdict::SameAddress);
    i.router = ip("84.1.2.3");
    assert_eq!(evaluate(&i), Verdict::OtherAddress(DE));
    assert!(evaluate(&i).suspicious());
    i.router_cc = Some(NL);
    assert_eq!(evaluate(&i), Verdict::CountryDiffers { reference: Ref::Router, public: DE, home: NL });
}

#[test]
fn router_behind_provider_nat_falls_back() {
    let mut i = base();
    i.router = ip("100.64.12.7");
    assert!(router_behind_nat(&i));
    assert_eq!(evaluate(&i), Verdict::Unknown);
    i.v6 = ip("2a02:8070::1");
    i.v6_cc = Some(NL);
    assert_eq!(evaluate(&i), Verdict::CountryDiffers { reference: Ref::Ipv6, public: DE, home: NL });
}

#[test]
fn ipv6_before_remembered_country() {
    let mut i = base();
    i.v6 = ip("2a02:8070::1");
    i.v6_cc = Some(DE);
    i.home = Some(NL);
    assert_eq!(evaluate(&i), Verdict::Match(Ref::Ipv6, DE));
    // A unique local address says nothing about the provider.
    i.v6 = ip("fd00::1");
    assert_eq!(evaluate(&i), Verdict::CountryDiffers { reference: Ref::Remembered, public: DE, home: NL });
    i.home = Some(DE);
    assert_eq!(evaluate(&i), Verdict::Match(Ref::Remembered, DE));
    assert!(!evaluate(&i).suspicious());
}

const DESC: &str = r#"<?xml version="1.0"?><root><device><deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>
<serviceList><service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3</controlURL></service></serviceList>
<deviceList><device><serviceList>
<service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><serviceId>x</serviceId><controlURL>/igdupnp/control/WANPPPConn1</controlURL></service>
<service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL> /igdupnp/control/WANIPConn1 </controlURL></service>
</serviceList></device></deviceList></device></root>"#;

#[test]
fn igd_description_picks_ip_connection() {
    let (ty, url) = wan_control(DESC).unwrap();
    assert_eq!(ty, "urn:schemas-upnp-org:service:WANIPConnection:1");
    assert_eq!(url, "/igdupnp/control/WANIPConn1");
    let ppp_only = DESC.replace("WANIPConnection", "Other");
    assert_eq!(wan_control(&ppp_only).unwrap().1, "/igdupnp/control/WANPPPConn1");
    assert!(wan_control("<root></root>").is_none());
    assert!(wan_control("<service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/a b</controlURL></service>").is_none());
}

#[test]
fn soap_answer() {
    let body = soap_body("urn:schemas-upnp-org:service:WANIPConnection:1");
    assert!(body.contains("<u:GetExternalIPAddress xmlns:u=\"urn:schemas-upnp-org:service:WANIPConnection:1\">"));
    let ok = "<s:Envelope><s:Body><u:GetExternalIPAddressResponse><NewExternalIPAddress>84.1.2.3</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>";
    assert_eq!(external_ip(ok), ip("84.1.2.3"));
    let prefixed = "<m:NewExternalIPAddress> 84.1.2.3 </m:NewExternalIPAddress>";
    assert_eq!(external_ip(prefixed), ip("84.1.2.3"));
    assert_eq!(external_ip("<NewExternalIPAddress></NewExternalIPAddress>"), None);
    assert_eq!(external_ip("<NewExternalIPAddress>0.0.0.0</NewExternalIPAddress>"), None);
}
