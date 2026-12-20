//! Tests for OS fingerprinting (`net::osfp`): header parsing, the rules that
//! keep a user from probing outside the local subnet, the rate limit, the
//! passive table and the validation of probe replies.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::net::checksum::internet_checksum;
use crate::net::ipv4;
use crate::net::osfp;
use crate::net::types::Ipv4Addr;
use alloc::vec::Vec;

pub static SUITE: TestSuite = TestSuite {
    name: "net::osfp",
    cases: &[
        TestCase { name: "variants_are_well_formed", run: test_variants },
        TestCase { name: "scan_rate_is_separate", run: test_scan_rate },
        TestCase { name: "observe_extracts_header_features", run: test_observe },
        TestCase { name: "observe_truncates_long_options", run: test_observe_long },
        TestCase { name: "observe_rejects_bad_data_offset", run: test_observe_bad_offset },
        TestCase { name: "user_rate_limit_is_per_uid", run: test_rate_limit },
        TestCase { name: "root_rate_limit_is_higher_not_unlimited", run: test_root_rate },
        TestCase { name: "user_may_only_probe_own_subnet", run: test_target_user },
        TestCase { name: "root_may_probe_remote_but_not_broadcast", run: test_target_root },
        TestCase { name: "unconfigured_stack_denies_users", run: test_target_unconfigured },
        TestCase { name: "passive_collection_needs_enable_and_dedups", run: test_passive },
        TestCase { name: "passive_read_respects_buffer_size", run: test_passive_capacity },
        TestCase { name: "probe_reply_must_match_secret_and_peer", run: test_reply_validation },
        TestCase { name: "probe_accepts_rst_for_closed_port", run: test_reply_rst },
    ],
};

const OWN: Ipv4Addr = Ipv4Addr([192, 0, 2, 10]);
const MASK: Ipv4Addr = Ipv4Addr([255, 255, 255, 0]);

fn tcp_segment(sport: u16, dport: u16, seq: u32, ack: u32, flags: u8, window: u16, opts: &[u8]) -> Vec<u8> {
    let len = 20 + opts.len();
    let mut t = alloc::vec![0u8; len];
    t[0..2].copy_from_slice(&sport.to_be_bytes());
    t[2..4].copy_from_slice(&dport.to_be_bytes());
    t[4..8].copy_from_slice(&seq.to_be_bytes());
    t[8..12].copy_from_slice(&ack.to_be_bytes());
    t[12] = ((len / 4) as u8) << 4;
    t[13] = flags;
    t[14..16].copy_from_slice(&window.to_be_bytes());
    t[20..].copy_from_slice(opts);
    t
}

fn ip_packet(src: [u8; 4], dst: [u8; 4], ttl: u8, df: bool, id: u16, tcp: &[u8]) -> Vec<u8> {
    let total = 20 + tcp.len();
    let mut p = alloc::vec![0u8; total];
    p[0] = 0x45;
    p[2..4].copy_from_slice(&(total as u16).to_be_bytes());
    p[4..6].copy_from_slice(&id.to_be_bytes());
    p[6] = if df { 0x40 } else { 0 };
    p[8] = ttl;
    p[9] = ipv4::PROTO_TCP;
    p[12..16].copy_from_slice(&src);
    p[16..20].copy_from_slice(&dst);
    let c = internet_checksum(&p[..20]);
    p[10..12].copy_from_slice(&c.to_be_bytes());
    p[20..].copy_from_slice(tcp);
    p
}

const SYN: u8 = 0x02;
const ACK: u8 = 0x10;
const RST: u8 = 0x04;
const MSS_SACK: [u8; 8] = [2, 4, 5, 0xB4, 4, 2, 1, 1];

fn test_variants(ctx: &mut TestContext) {
    for v in 0..4u8 {
        match osfp::variant(v) {
            Some((window, opts)) => {
                ctx.expect_true(window > 0, "variant has a window");
                ctx.expect_true(opts.len() % 4 == 0 && opts.len() <= 40, "options padded and within 40 bytes");
            }
            None => ctx.expect_true(false, "variants 0..=3 exist"),
        }
    }
    ctx.expect_true(osfp::variant(4).is_none(), "variant 4 does not exist");
    ctx.expect_true(osfp::variant(255).is_none(), "variant 255 does not exist");
}

fn test_observe(ctx: &mut TestContext) {
    let tcp = tcp_segment(443, 41500, 7, 1001, SYN | ACK, 29200, &MSS_SACK);
    let raw = ip_packet([192, 0, 2, 5], [192, 0, 2, 10], 63, true, 0x1234, &tcp);
    let pkt = ipv4::parse(&raw).unwrap();
    let obs = osfp::observe(&pkt).unwrap();
    ctx.expect_eq(obs.ip, Ipv4Addr([192, 0, 2, 5]), "source address");
    ctx.expect_eq(obs.ttl, 63, "ttl");
    ctx.expect_eq(obs.ip_flags & 1, 1, "DF bit");
    ctx.expect_eq(obs.ip_id, 0x1234, "ip id");
    ctx.expect_eq(obs.window, 29200, "window");
    ctx.expect_eq(obs.port, 443, "source port");
    ctx.expect_eq(obs.tcp_flags, SYN | ACK, "flags");
    ctx.expect_eq(obs.ack, 1001, "ack");
    ctx.expect_eq(obs.opt_len, 8, "option length");
    ctx.expect_eq(&obs.opts[..8], &MSS_SACK[..], "option bytes in wire order");
    let mut wire = [0u8; osfp::OBS_SIZE];
    obs.write_to(&mut wire);
    ctx.expect_eq(wire[4], 63, "wire ttl");
    ctx.expect_eq(u16::from_le_bytes([wire[8], wire[9]]), 29200, "wire window");
    ctx.expect_eq(wire[15], 8, "wire option length");
    ctx.expect_eq(&wire[28..36], &MSS_SACK[..], "wire options");
}

fn test_observe_long(ctx: &mut TestContext) {
    let opts = [1u8; 40];
    let tcp = tcp_segment(80, 1234, 0, 0, SYN, 1000, &opts);
    let raw = ip_packet([192, 0, 2, 6], [192, 0, 2, 10], 64, false, 1, &tcp);
    let pkt = ipv4::parse(&raw).unwrap();
    let obs = osfp::observe(&pkt).unwrap();
    ctx.expect_eq(obs.opt_len, 40, "true option length is kept");
    ctx.expect_eq(obs.ip_flags & 2, 2, "truncation is flagged");
    ctx.expect_eq(obs.ip_flags & 1, 0, "DF clear");
}

fn test_observe_bad_offset(ctx: &mut TestContext) {
    let mut tcp = tcp_segment(80, 1234, 0, 0, SYN, 1000, &[]);
    tcp[12] = 3 << 4; // 12 bytes: shorter than the fixed header
    let raw = ip_packet([192, 0, 2, 6], [192, 0, 2, 10], 64, true, 1, &tcp);
    ctx.expect_none(osfp::observe(&ipv4::parse(&raw).unwrap()).map(|_| ()), "offset below 20 rejected");
    tcp[12] = 15 << 4; // 60 bytes but the segment has 20
    let raw = ip_packet([192, 0, 2, 6], [192, 0, 2, 10], 64, true, 1, &tcp);
    ctx.expect_none(osfp::observe(&ipv4::parse(&raw).unwrap()).map(|_| ()), "offset past the segment rejected");
}

fn test_rate_limit(ctx: &mut TestContext) {
    let mut ok = 0;
    for _ in 0..20 {
        if osfp::rate_allows(40_002) {
            ok += 1;
        }
    }
    ctx.expect_eq(ok, 8, "a user gets 8 probes per second");
    ctx.expect_true(osfp::rate_allows(40_003), "another user is unaffected");
}

fn test_scan_rate(ctx: &mut TestContext) {
    let mut ok = 0;
    for _ in 0..400 {
        if osfp::rate_allows_class(40_010, true) {
            ok += 1;
        }
    }
    ctx.expect_eq(ok, 200, "a user gets 200 scan probes per second");
    ctx.expect_true(osfp::rate_allows(40_010), "fingerprint bucket is untouched by scanning");
}

fn test_root_rate(ctx: &mut TestContext) {
    let mut ok = 0;
    for _ in 0..100 {
        if osfp::rate_allows(0) {
            ok += 1;
        }
    }
    ctx.expect_eq(ok, 32, "root gets 32 probes per second, not unlimited");
}

fn test_target_user(ctx: &mut TestContext) {
    let t = |d: [u8; 4]| osfp::target_allowed(OWN, MASK, Ipv4Addr(d), 1000);
    ctx.expect_true(t([192, 0, 2, 20]), "host on the own subnet");
    ctx.expect_false(t([198, 51, 100, 1]), "host outside the subnet");
    ctx.expect_false(t([192, 0, 2, 10]), "the host itself");
    ctx.expect_false(t([192, 0, 2, 255]), "subnet broadcast");
    ctx.expect_false(t([255, 255, 255, 255]), "limited broadcast");
    ctx.expect_false(t([224, 0, 0, 1]), "multicast");
    ctx.expect_false(t([127, 0, 0, 1]), "loopback");
    ctx.expect_false(t([0, 0, 0, 0]), "unspecified");
}

fn test_target_root(ctx: &mut TestContext) {
    let t = |d: [u8; 4]| osfp::target_allowed(OWN, MASK, Ipv4Addr(d), 0);
    ctx.expect_true(t([198, 51, 100, 1]), "root may reach beyond the subnet");
    ctx.expect_true(t([192, 0, 2, 20]), "root on the own subnet");
    ctx.expect_false(t([192, 0, 2, 255]), "subnet broadcast stays denied");
    ctx.expect_false(t([255, 255, 255, 255]), "limited broadcast stays denied");
    ctx.expect_false(t([239, 255, 255, 250]), "multicast stays denied");
    ctx.expect_false(t([127, 0, 0, 1]), "loopback stays denied");
    ctx.expect_false(t([192, 0, 2, 10]), "the host itself stays denied");
}

fn test_target_unconfigured(ctx: &mut TestContext) {
    let none = Ipv4Addr([0, 0, 0, 0]);
    ctx.expect_false(osfp::target_allowed(none, none, Ipv4Addr([192, 0, 2, 20]), 1000), "no subnet: no user probe");
    ctx.expect_true(osfp::target_allowed(none, none, Ipv4Addr([192, 0, 2, 20]), 0), "root still may");
}

fn syn_from(src: [u8; 4], flags: u8) -> Vec<u8> {
    let tcp = tcp_segment(5555, 22, 1, if flags & ACK != 0 { 2 } else { 0 }, flags, 64240, &MSS_SACK);
    ip_packet(src, [192, 0, 2, 10], 64, true, 9, &tcp)
}

fn test_passive(ctx: &mut TestContext) {
    let mut buf = [0u8; osfp::OBS_SIZE * 4];
    osfp::set_passive(false);
    let a = syn_from([192, 0, 2, 77], SYN);
    osfp::on_segment(OWN, &ipv4::parse(&a).unwrap());
    ctx.expect_eq(osfp::take_passive(&mut buf), 0, "nothing recorded while off");

    osfp::set_passive(true);
    osfp::on_segment(OWN, &ipv4::parse(&a).unwrap());
    osfp::on_segment(OWN, &ipv4::parse(&a).unwrap());
    let b = syn_from([192, 0, 2, 77], SYN | ACK);
    osfp::on_segment(OWN, &ipv4::parse(&b).unwrap());
    let own = syn_from([192, 0, 2, 10], SYN);
    osfp::on_segment(OWN, &ipv4::parse(&own).unwrap());
    let loopback = syn_from([127, 0, 0, 1], SYN);
    osfp::on_segment(OWN, &ipv4::parse(&loopback).unwrap());
    let rst = syn_from([192, 0, 2, 78], RST | ACK);
    osfp::on_segment(OWN, &ipv4::parse(&rst).unwrap());
    let data = syn_from([192, 0, 2, 79], ACK);
    osfp::on_segment(OWN, &ipv4::parse(&data).unwrap());

    ctx.expect_eq(osfp::take_passive(&mut buf), 2, "one SYN and one SYN-ACK per peer; own, loopback, RST, plain ACK ignored");
    ctx.expect_eq(&buf[..4], &[192u8, 0, 2, 77][..], "peer address");
    ctx.expect_eq(osfp::take_passive(&mut buf), 0, "reading clears");

    osfp::on_segment(OWN, &ipv4::parse(&a).unwrap());
    osfp::set_passive(false);
    ctx.expect_eq(osfp::take_passive(&mut buf), 0, "switching off forgets everything");
}

fn test_passive_capacity(ctx: &mut TestContext) {
    osfp::set_passive(true);
    for last in [81u8, 82] {
        let p = syn_from([192, 0, 2, last], SYN);
        osfp::on_segment(OWN, &ipv4::parse(&p).unwrap());
    }
    let mut one = [0u8; osfp::OBS_SIZE];
    ctx.expect_eq(osfp::take_passive(&mut one), 1, "a one-record buffer yields one");
    let mut rest = [0u8; osfp::OBS_SIZE * 4];
    ctx.expect_eq(osfp::take_passive(&mut rest), 1, "the other record is still there");
    ctx.expect_eq(osfp::take_passive(&mut [0u8; 3]), 0, "a buffer below one record yields none");
    osfp::set_passive(false);
}

fn reply(src: [u8; 4], from_port: u16, to_port: u16, ack: u32, flags: u8) -> Vec<u8> {
    let tcp = tcp_segment(from_port, to_port, 555, ack, flags, 8192, &MSS_SACK);
    ip_packet(src, [192, 0, 2, 10], 128, true, 77, &tcp)
}

fn test_reply_validation(ctx: &mut TestContext) {
    let sport = osfp::KUNIT_PORT_BASE + 500;
    let peer = [192, 0, 2, 30];
    osfp::kunit_add_pending(sport, Ipv4Addr(peer), 80, 1000);
    let feed = |raw: Vec<u8>| osfp::on_segment(OWN, &ipv4::parse(&raw).unwrap());

    feed(reply([192, 0, 2, 31], 80, sport, 1001, SYN | ACK));
    feed(reply(peer, 81, sport, 1001, SYN | ACK));
    feed(reply(peer, 80, sport, 1002, SYN | ACK));
    feed(reply(peer, 80, sport, 1001, SYN));
    feed(reply(peer, 80, sport, 1001, ACK));
    feed(reply(peer, 80, sport + 1, 1001, SYN | ACK));
    ctx.expect_none(osfp::kunit_take_reply(sport).map(|_| ()), "wrong peer, port, ack, flags or local port are all ignored");

    osfp::kunit_add_pending(sport, Ipv4Addr(peer), 80, 1000);
    feed(reply(peer, 80, sport, 1001, SYN | ACK));
    let obs = osfp::kunit_take_reply(sport);
    ctx.expect_true(obs.is_some(), "the matching SYN-ACK completes the probe");
    if let Some(o) = obs {
        ctx.expect_eq(o.ttl, 128, "ttl of the reply");
        ctx.expect_eq(o.window, 8192, "window of the reply");
        ctx.expect_eq(o.tcp_flags, SYN | ACK, "flags of the reply");
    }
}

fn test_reply_rst(ctx: &mut TestContext) {
    let sport = osfp::KUNIT_PORT_BASE + 501;
    let peer = [192, 0, 2, 40];
    osfp::kunit_add_pending(sport, Ipv4Addr(peer), 1, 4_000_000_000);
    let raw = reply(peer, 1, sport, 4_000_000_001u32, RST | ACK);
    osfp::on_segment(OWN, &ipv4::parse(&raw).unwrap());
    let obs = osfp::kunit_take_reply(sport);
    ctx.expect_true(obs.map(|o| o.tcp_flags & RST != 0).unwrap_or(false), "RST|ACK for the right sequence completes the probe");
}
