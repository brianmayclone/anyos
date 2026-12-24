//! Host tests of the OS fingerprint classifier (no network, no kernel).
//! rustc --edition=2021 --test tests/anysonar_osfp.rs -o /tmp/anysonar-osfp
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/osfp.rs"]
mod osfp;
use osfp::*;

const SYN_ONLY: u8 = SYN;
const SYN_ACK: u8 = SYN | ACK;

fn mss(v: u16) -> Vec<u8> { vec![2, 4, (v >> 8) as u8, v as u8] }
fn ws(v: u8) -> Vec<u8> { vec![3, 3, v] }
fn cat(parts: &[Vec<u8>]) -> Vec<u8> { parts.concat() }
const SACK: &[u8] = &[4, 2];
const TS: &[u8] = &[8, 10, 0, 0, 0, 1, 0, 0, 0, 0];
const NOP: &[u8] = &[1];

fn syn(ttl: u8, window: u16, flags: u8, opts: &[u8], offered: Option<u8>) -> Syn {
    Syn::new(ttl, 1, 0, window, flags, opts, opts.len() as u8, offered)
}

#[test]
fn parses_option_order_and_values() {
    let o = parse_options(&cat(&[mss(1460), NOP.to_vec(), ws(7), NOP.to_vec(), NOP.to_vec(), TS.to_vec(), SACK.to_vec(), vec![0]]));
    assert_eq!(o.layout, "MNWNNTSE");
    assert_eq!(o.mss, Some(1460));
    assert_eq!(o.wscale, Some(7));
    assert!(!o.malformed);
}

#[test]
fn malformed_options_are_flagged_not_trusted() {
    // Option claims 10 bytes but only 3 remain.
    let o = parse_options(&[8, 10, 1]);
    assert!(o.malformed);
    // Length below 2 would loop forever in a naive parser.
    assert!(parse_options(&[2, 0, 0, 0]).malformed);
    assert!(parse_options(&[2]).malformed);
    // EOL padding collapses to one letter.
    assert_eq!(parse_options(&[1, 0, 0, 0]).layout, "NE");
}

#[test]
fn start_ttl_rounds_up() {
    assert_eq!(initial_ttl(57), 64);
    assert_eq!(initial_ttl(118), 128);
    assert_eq!(initial_ttl(250), 255);
    assert_eq!(initial_ttl(20), 32);
}

#[test]
fn windows_10_client_syn() {
    let opts = cat(&[mss(1460), NOP.to_vec(), ws(8), NOP.to_vec(), NOP.to_vec(), SACK.to_vec()]);
    let g = guess(&[syn(128, 64240, SYN_ONLY, &opts, None)], &Hints::default()).unwrap();
    assert_eq!(g.family, Family::Windows);
    assert_eq!(g.label, "Windows 10 / 11");
    assert!(g.confidence >= 85, "{}", g.confidence);
}

#[test]
fn linux_syn_ack_to_active_probe() {
    let opts = cat(&[mss(1460), SACK.to_vec(), TS.to_vec(), NOP.to_vec(), ws(7)]);
    let g = guess(&[syn(64, 65160, SYN_ACK, &opts, Some(0))], &Hints::default()).unwrap();
    assert_eq!(g.family, Family::Linux);
    assert!(g.confidence >= 70);
}

#[test]
fn hops_do_not_change_the_family() {
    let opts = cat(&[mss(1460), NOP.to_vec(), ws(8), NOP.to_vec(), NOP.to_vec(), SACK.to_vec()]);
    let near = guess(&[syn(128, 64240, SYN_ACK, &opts, Some(0))], &Hints::default()).unwrap();
    let far = guess(&[syn(111, 64240, SYN_ACK, &opts, Some(0))], &Hints::default()).unwrap();
    assert_eq!(near.family, far.family);
}

#[test]
fn macos_and_iphone() {
    let opts = cat(&[mss(1460), NOP.to_vec(), ws(6), NOP.to_vec(), NOP.to_vec(), TS.to_vec(), SACK.to_vec(), vec![0]]);
    let s = syn(64, 65535, SYN_ONLY, &opts, None);
    assert_eq!(guess(&[s.clone()], &Hints::default()).unwrap().family, Family::Apple);
    let phone = guess(&[s], &Hints { ports: &[62078], ..Hints::default() }).unwrap();
    assert_eq!(phone.label, "iOS / iPadOS");
}

#[test]
fn bare_syn_ack_is_not_judged_by_options() {
    // Probe variant 3 offers no options, so a lone MSS says nothing: it
    // must not turn a Windows machine into an embedded device.
    let reply = syn(128, 8192, SYN_ACK, &mss(1460), Some(3));
    assert!(!reply.rich);
    let g = guess(&[reply], &Hints::default()).unwrap();
    assert_eq!(g.family, Family::Windows);
    assert!(g.confidence < 60, "ttl alone must stay unsure: {}", g.confidence);
}

#[test]
fn passive_syn_ack_to_our_own_connect_is_weak_evidence() {
    let reply = syn(64, 65535, SYN_ACK, &mss(1460), None);
    assert!(!reply.rich);
}

#[test]
fn constrained_stack_with_mss_only() {
    let g = guess(&[syn(255, 5744, SYN_ONLY, &mss(536), None)], &Hints::default()).unwrap();
    assert!(matches!(g.family, Family::Embedded | Family::Network));
}

#[test]
fn unknown_layout_falls_back_to_ttl_with_low_confidence() {
    let odd = cat(&[TS.to_vec(), ws(3)]);
    // TTL 128 mostly means Windows, but alone it stays unsure.
    let g = guess(&[syn(128, 1000, SYN_ONLY, &odd, None)], &Hints::default()).unwrap();
    assert_eq!(g.family, Family::Windows);
    assert_eq!(certainty(g.confidence), "unsure");
    // TTL 64 fits Linux, macOS and BSD alike: shown, but with a low percentage and both names.
    let g = guess(&[syn(64, 1000, SYN_ONLY, &odd, None)], &Hints::default()).unwrap();
    assert!(g.confidence < 25, "{}", g.confidence);
    assert!(g.label.contains(" or "), "{}", g.label);
}

#[test]
fn banners_and_ports_raise_but_do_not_override() {
    let opts = cat(&[mss(1460), SACK.to_vec(), TS.to_vec(), NOP.to_vec(), ws(7)]);
    let s = syn(64, 29200, SYN_ONLY, &opts, None);
    let plain = guess(&[s.clone()], &Hints::default()).unwrap();
    let hinted = guess(&[s.clone()], &Hints { text: "SSH-2.0-OpenSSH_9.2 Debian", ..Hints::default() }).unwrap();
    assert_eq!(hinted.family, Family::Linux);
    assert!(hinted.confidence >= plain.confidence);
    // Samba port on a Linux fingerprint stays Linux.
    let samba = guess(&[s], &Hints { ports: &[445, 139], ..Hints::default() }).unwrap();
    assert_eq!(samba.family, Family::Linux);
}

#[test]
fn hints_alone_are_capped() {
    let g = guess(&[], &Hints { text: "Microsoft-IIS/10.0", ports: &[135, 3389], ..Hints::default() }).unwrap();
    assert_eq!(g.family, Family::Windows);
    assert!(g.confidence <= 40);
    assert!(g.basis.contains("evidence only"));
}

#[test]
fn nothing_known_gives_no_guess() {
    assert!(guess(&[], &Hints::default()).is_none());
}

#[test]
fn confidence_never_reaches_certainty() {
    let opts = cat(&[mss(1460), NOP.to_vec(), ws(8), NOP.to_vec(), NOP.to_vec(), SACK.to_vec()]);
    let a = syn(128, 64240, SYN_ACK, &opts, Some(0));
    let b = syn(128, 64240, SYN_ACK, &opts, Some(1));
    let g = guess(&[a, b], &Hints { text: "Microsoft-IIS windows", ports: &[135, 445, 3389], ..Hints::default() }).unwrap();
    assert!(g.confidence <= 95);
}
