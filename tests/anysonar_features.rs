//! Network-free tests of the production wire parsers, diagnosis and WoL logic.
//! rustc --edition=2021 --test tests/anysonar_features.rs -o /tmp/anysonar-features
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/health_rules.rs"]
mod rules;
#[path = "../apps/anysonar/src/discovery_wire.rs"]
mod wire;
#[path = "../apps/anysonar/src/wol.rs"]
mod wol;
fn name(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for l in s.split('.') {
        v.push(l.len() as u8);
        v.extend_from_slice(l.as_bytes());
    }
    v.push(0);
    v
}
fn rr(owner: &str, ty: u16, data: &[u8]) -> Vec<u8> {
    let mut v = name(owner);
    v.extend_from_slice(&ty.to_be_bytes());
    v.extend_from_slice(&[0, 1, 0, 0, 0, 120]);
    v.extend_from_slice(&(data.len() as u16).to_be_bytes());
    v.extend_from_slice(data);
    v
}
fn response(records: Vec<Vec<u8>>) -> Vec<u8> {
    let mut v = vec![0, 0, 0x84, 0, 0, 0];
    v.extend_from_slice(&(records.len() as u16).to_be_bytes());
    v.extend_from_slice(&[0, 0, 0, 0]);
    for r in records {
        v.extend(r);
    }
    v
}
#[test]
fn mdns_combines_ptr_srv_txt_and_address() {
    let instance = "Office._ipp._tcp.local";
    let mut srv = vec![0, 0, 0, 0, 2, 119];
    srv.extend(name("printer.local"));
    let txt = b"model=Laser 123";
    let mut rd = vec![txt.len() as u8];
    rd.extend_from_slice(txt);
    let p = response(vec![
        rr("_ipp._tcp.local", 12, &name(instance)),
        rr(instance, 33, &srv),
        rr(instance, 16, &rd),
        rr("printer.local", 1, &[192, 168, 1, 8]),
    ]);
    let m = wire::mdns(&p).unwrap();
    assert_eq!(m.services.len(), 1);
    assert_eq!(m.services[0].port, 631);
    assert_eq!(m.services[0].target, "printer.local");
    assert_eq!(m.services[0].model, "Laser 123");
    assert_eq!(m.addresses[0].1, core::net::IpAddr::from([192,168,1,8]));
    for cut in 0..p.len() {
        assert!(wire::mdns(&p[..cut]).is_none(), "accepted truncated packet at {cut}");
    }
}
#[test]
fn mdns_rejects_compression_loops_and_bad_txt() {
    let mut p = response(vec![]);
    p[7] = 1;
    p.extend_from_slice(&[0xc0, 12]);
    assert!(wire::mdns(&p).is_none());
    let p = response(vec![rr("device._ipp._tcp.local", 16, &[255, 1, 2])]);
    assert!(wire::mdns(&p).is_none());
    let p = response(vec![rr("device.local", 1, &[1, 2, 3])]);
    assert!(wire::mdns(&p).unwrap().addresses.is_empty());
}
#[test]
fn service_enumeration_produces_followup_queries() {
    let p = response(vec![rr("_services._dns-sd._udp.local", 12, &name("_smb._tcp.local"))]);
    assert_eq!(wire::mdns(&p).unwrap().queries, [("_smb._tcp.local".into(), 12)]);
}
#[test]
fn ssdp_and_xml_descriptors() {
    let p=b"HTTP/1.1 200 OK\r\nlOcAtIoN: http://192.168.1.8:8000/root.xml\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
    let r = wire::ssdp(p).unwrap();
    assert!(r.service.contains("MediaRenderer"));
    assert_eq!(
        wire::http_location(&r.location),
        Some(("192.168.1.8".into(), 8000, "/root.xml".into()))
    );
    assert_eq!(
        wire::xml_field(
            "<root><friendlyName>TV &amp; Audio</friendlyName></root>",
            "friendlyName"
        ),
        "TV & Audio"
    );
    assert!(wire::ssdp(b"NOTIFY * HTTP/1.1\r\nLOCATION: http://host/\r\n").is_none());
}
#[test]
fn descriptor_urls_reject_credentials_and_header_injection() {
    for url in [
        "http://user:pass@host/x",
        "http://host/\r\nHost: evil",
        "https://host/",
        "http:///x",
        "http://host:0/x",
        "http://host:99999/x",
    ] {
        assert!(wire::http_location(url).is_none(), "accepted {url:?}");
    }
}
#[test]
fn magic_packet_and_subnet_broadcast() {
    let mac = [0, 0x11, 0x22, 0x33, 0x44, 0x55];
    let p = wol::packet(mac).unwrap();
    assert_eq!(&p[..6], &[255; 6]);
    assert_eq!(p.len(), 102);
    for chunk in p[6..].chunks(6) {
        assert_eq!(chunk, mac);
    }
    assert!(wol::packet([0; 6]).is_none());
    assert!(wol::packet([255; 6]).is_none());
    assert!(wol::packet([1, 2, 3, 4, 5, 6]).is_none());
    assert_eq!(
        wol::broadcast([192, 168, 8, 5], [255, 255, 252, 0]),
        Some([192, 168, 11, 255])
    );
    assert!(wol::broadcast([10, 0, 0, 1], [255, 255, 255, 255]).is_none());
    assert!(wol::broadcast([10, 0, 0, 1], [255, 0, 255, 0]).is_none());
}
#[test]
fn diagnosis_covers_common_failures_and_filtered_gateway() {
    use rules::{Diagnosis as D, Evidence as E};
    assert_eq!(rules::diagnose(E::default()), D::Link);
    let mut e = E {
        link: true,
        ..E::default()
    };
    assert_eq!(rules::diagnose(e), D::Address);
    e.address = true;
    assert_eq!(rules::diagnose(e), D::Gateway);
    e.gateway = true;
    assert_eq!(rules::diagnose(e), D::Dns);
    e.dns = true;
    assert_eq!(rules::diagnose(e), D::LocalOnly);
    e.external = true;
    assert_eq!(rules::diagnose(e), D::Upstream);
    e.tcp = true;
    assert_eq!(rules::diagnose(e), D::Uncertain);
    e.http_ok = true;
    e.gateway = false;
    assert_eq!(rules::diagnose(e), D::Healthy);
    e.portal = true;
    assert_eq!(rules::diagnose(e), D::Portal);
    e.portal = false;
    e.dns = false;
    assert_eq!(rules::diagnose(e), D::Dns);
    for d in [
        D::Link,
        D::Address,
        D::Gateway,
        D::Dns,
        D::LocalOnly,
        D::Upstream,
        D::Uncertain,
        D::Healthy,
        D::Portal,
    ] {
        assert!(!d.title().is_empty());
        assert!(!d.help().is_empty());
    }
}
#[test]
fn public_dns_comparison_and_usage_reasons() {
    use rules::{Diagnosis as D, Evidence as E};
    let mut e = E {
        link: true,
        address: true,
        gateway: true,
        external: true,
        tcp: true,
        public_tested: true,
        ..E::default()
    };
    assert_eq!(rules::diagnose(e), D::Dns);
    e.public_dns = true;
    assert_eq!(rules::diagnose(e), D::DnsServer);
    e.portal = true;
    assert_eq!(rules::diagnose(e), D::Portal);
    assert!(!D::DnsServer.title().is_empty() && !D::DnsServer.help().is_empty());

    assert_eq!(rules::reason(20_000, 5_000, 0, 2), None);
    assert_eq!(rules::reason(20_000, 20_000, 0, 1), None);
    assert_eq!(
        rules::reason(20_000, 40_000, 0, 1),
        Some("High jitter – video calls could stutter")
    );
    assert!(rules::reason(20_000, 0, 30, 0).unwrap().starts_with("Packet loss"));
    assert!(rules::reason(200_000, 0, 0, 0).unwrap().starts_with("High latency"));
    // Worst series wins; unmeasured series are ignored.
    let good = Some((10_000, 2_000, 0));
    let bad = Some((10_000, 2_000, 60));
    assert_eq!(rules::assess(&[None, None], 0), None);
    assert_eq!(rules::assess(&[good, None], 0).unwrap().0, 0);
    let (g, why) = rules::assess(&[good, bad], 0).unwrap();
    assert_eq!(g, 1);
    assert!(why.is_some());
    assert_eq!(rules::USAGES.len(), 3);
}
#[test]
fn provider_hop_verdicts_runs_and_redaction() {
    use rules::{Diagnosis as D, Evidence as E, Run};
    let mut e = E {
        link: true,
        address: true,
        gateway: true,
        dns: true,
        external: true,
        ..E::default()
    };
    assert_eq!(rules::diagnose(e), D::Upstream);
    e.provider_tested = true;
    assert_eq!(rules::diagnose(e), D::Modem);
    e.provider_hop = true;
    assert_eq!(rules::diagnose(e), D::Upstream);
    for d in [D::Link, D::Address, D::Gateway, D::Dns, D::DnsServer, D::Portal, D::Upstream, D::Modem, D::Healthy, D::LocalOnly, D::Uncertain] {
        assert_eq!(D::from_code(d.code()), Some(d));
        assert!(!d.verdict().is_empty() && d.level() <= 2);
    }
    assert_eq!(D::Healthy.level(), 0);
    assert_eq!(D::Modem.level(), 2);
    assert_eq!(D::from_code("nope"), None);

    let run = |diag, avg| Run { at: "t".into(), net: "n".into(), diag, avg, loss: 0 };
    assert_eq!(rules::baseline(&[run(D::Healthy, 10_000), run(D::Healthy, 12_000)]), None);
    let runs = vec![run(D::Healthy, 30_000), run(D::Healthy, 10_000), run(D::Link, 0), run(D::Healthy, 12_000)];
    assert_eq!(rules::baseline(&runs), Some(12_000));
    assert!(rules::latency_note(60_000, Some(12_000)).unwrap().contains("5×"));
    assert!(rules::latency_note(15_000, Some(12_000)).is_none());
    assert!(rules::latency_note(60_000, None).is_none());
    assert!(rules::change_note(runs.get(2), D::Healthy).unwrap().contains("No network"));
    assert!(rules::change_note(runs.get(1), D::Healthy).is_none());
    assert!(rules::change_note(None, D::Healthy).is_none());
    assert_eq!(rules::since(&runs), Some((1, 0)));
    assert_eq!(rules::since(&runs[..2]), Some((2, 0)));
    assert_eq!(rules::since(&[]), None);

    assert_eq!(rules::redact_text("IPv4 192.168.1.20 /24 · Gateway 192.168.1.1"), "IPv4 192.168.1.x /24 · Gateway 192.168.1.x");
    assert_eq!(rules::redact_text("10.0.2.15/24 und 1.1.1.1, 172.16.5.4, 172.32.0.1"), "10.0.2.x/24 und 1.1.1.1, 172.16.5.x, 172.32.0.1");
    assert_eq!(rules::redact_text("Version 1.2.3, 300.1.1.1 · äöü"), "Version 1.2.3, 300.1.1.1 · äöü");
}
#[test]
fn quality_counts_loss_and_does_not_bridge_missing_samples() {
    assert!(rules::quality(&[u32::MAX, u32::MAX]).is_none());
    assert!(rules::quality(&[]).is_none());
    assert_eq!(
        rules::quality(&[10_000, 20_000, u32::MAX, 50_000]),
        Some((26_666, 625, 250))
    );
    assert_eq!(rules::grade(20_000, 5_000, 0, 2), 0);
    assert_eq!(rules::grade(20_000, 5_000, 5, 2), 1);
    assert_eq!(rules::grade(500_000, 50_000, 150, 0), 2);
}
#[test]
fn malformed_packets_never_panic() {
    let mut seed = 12345u32;
    for len in 0..1024 {
        let mut p = vec![0; len];
        for b in &mut p {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (seed >> 24) as u8;
        }
        let _ = wire::mdns(&p);
        let _ = wire::ssdp(&p);
    }
}

#[test]
fn compressed_dns_names_are_supported() {
    let mut p = vec![0, 0, 0x84, 0, 0, 1, 0, 2, 0, 0, 0, 0];
    p.extend(name("printer.local"));
    p.extend_from_slice(&[0, 1, 0, 1]);
    p.extend_from_slice(&[0xc0, 12, 0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 192, 168, 1, 8]);
    p.extend(rr("Office._ipp._tcp.local", 33, &[0, 0, 0, 0, 2, 119, 0xc0, 12]));
    let m = wire::mdns(&p).unwrap();
    assert_eq!(m.addresses[0].0, "printer.local");
    assert_eq!(m.services[0].target, "printer.local");
    assert_eq!(m.services[0].port, 631);
}
#[test]
fn configuration_rejects_apipa_and_bad_masks() {
    assert!(rules::valid_config(
        [192, 168, 1, 5],
        [255, 255, 255, 0],
        [192, 168, 1, 1]
    ));
    for (ip, mask, gw) in [
        ([169, 254, 1, 2], [255, 255, 0, 0], [169, 254, 1, 1]),
        ([192, 168, 1, 5], [255, 0, 255, 0], [192, 168, 1, 1]),
        ([192, 168, 1, 255], [255, 255, 255, 0], [192, 168, 1, 1]),
        ([192, 168, 1, 5], [255, 255, 255, 0], [0, 0, 0, 0]),
        ([224, 0, 0, 1], [255, 255, 255, 0], [224, 0, 0, 2]),
    ] {
        assert!(!rules::valid_config(ip, mask, gw));
    }
}

#[test]
fn quality_smoothing_converges_and_thresholds_are_strict() {
    let samples: Vec<u32> = (0..256).map(|n| if n % 2 == 0 { 10_000 } else { 30_000 }).collect();
    let (_, jitter, loss) = rules::quality(&samples).unwrap();
    assert!((19_990..=20_000).contains(&jitter));
    assert_eq!(loss, 0);
    assert_eq!(rules::quality(&[42_000]), Some((42_000, 0, 0)));
    assert_eq!(rules::quality(&[u32::MAX, 42_000]), Some((42_000, 0, 500)));
    for (i, u) in rules::USAGES.iter().enumerate() {
        assert_eq!(rules::grade(u.max_avg - 1, 0, 0, i), 0);
        assert_ne!(rules::grade(u.max_avg, 0, 0, i), 0);
        assert_ne!(rules::grade(0, 0, u.max_loss, i), 0);
        assert!(rules::reason(u.max_avg, 0, 0, i).is_some());
    }
}
#[test]
fn gateway_must_be_a_usable_neighbor() {
    for gateway in [[192, 168, 2, 1], [192, 168, 1, 0], [192, 168, 1, 255], [192, 168, 1, 5]] {
        assert!(!rules::valid_config([192, 168, 1, 5], [255, 255, 255, 0], gateway));
    }
}

#[test]
fn apipa_has_a_specific_dhcp_diagnosis() {
    use rules::{Diagnosis as D, Evidence as E};
    let e = E { link: true, apipa: true, ..E::default() };
    assert_eq!(rules::diagnose(e), D::Apipa);
    assert!(D::Apipa.help().contains("DHCP"));
    assert_eq!(D::from_code(D::Apipa.code()), Some(D::Apipa));
}

#[test]
fn mdns_ipv6_aaaa_and_descriptor_authorities(){
    let ip="2001:db8::8".parse::<std::net::Ipv6Addr>().unwrap();
    let packet=response(vec![rr("printer.local",28,&ip.octets())]);
    let parsed=wire::mdns(&packet).unwrap();assert_eq!(parsed.addresses[0].1,core::net::IpAddr::V6(ip));
    assert_eq!(wire::http_location("http://[2001:db8::8]:8080/device.xml"),Some(("2001:db8::8".into(),8080,"/device.xml".into())));
    assert_eq!(wire::http_location("http://[fe80::8%25eth0]/device.xml"),Some(("fe80::8%eth0".into(),80,"/device.xml".into())));
    for url in ["http://[::1", "http://[not-an-ip]/x", "http://[::1]evil/x"]{assert!(wire::http_location(url).is_none());}
}
