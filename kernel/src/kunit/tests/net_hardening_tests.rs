//! Tests for the privilege and rate rules of the network syscalls that
//! anySonar relies on (roadmap phase S): which `SYS_NET_CONFIG` commands are
//! root only, who may bind service ports, the per-user budgets of the
//! traceroute probe and ARP sweep, and that a traceroute answer can only be
//! claimed by the probe that sent the request.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::net::icmp::kunit_hooks as trace;
use crate::net::osfp::{self, CLASS_ARP, CLASS_TRACE};
use crate::net::types::Ipv4Addr;
use crate::syscall;
use crate::syscall::handlers::net::{
    bind_allowed, desktop_user_allowed, net_config_needs_desktop_user, net_config_needs_root, wifi_choice_allowed,
};
use crate::task::capabilities::{required_cap, CAP_NETWORK};

pub static SUITE: TestSuite = TestSuite {
    name: "net::hardening",
    cases: &[
        TestCase { name: "config_changes_need_root", run: test_config_root },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "silent_adapters_are_asked", run: crate::net::worker::test },
        TestCase { name: "nic_switch_is_for_root_or_desktop_user", run: test_nic_switch },
        TestCase { name: "desktop_user_is_the_session_owner_only", run: test_desktop_user },
        TestCase { name: "visit_chooses_only_the_wireless_network", run: test_wifi_choice },
        TestCase { name: "read_only_commands_stay_open", run: test_config_open },
        TestCase { name: "trace_and_passive_need_root", run: test_trace_root },
        TestCase { name: "unknown_commands_are_not_root_gated", run: test_unknown_cmd },
        TestCase { name: "service_ports_need_root", run: test_ports },
        TestCase { name: "wifi_needs_network_capability", run: test_wifi_cap },
        TestCase { name: "rate_buckets_are_per_class_and_user", run: test_rate_classes },
        TestCase { name: "rate_take_grants_partial_and_never_more_than_limit", run: test_rate_partial },
        TestCase { name: "root_budget_is_higher_not_unlimited", run: test_rate_root },
        TestCase { name: "trace_answer_needs_matching_id_and_seq", run: test_trace_match },
        TestCase { name: "trace_answer_for_other_owner_is_not_visible", run: test_trace_owner },
        TestCase { name: "trace_echo_reply_must_come_from_target", run: test_trace_reply_src },
        TestCase { name: "trace_unsolicited_answers_are_dropped", run: test_trace_unsolicited },
        TestCase { name: "trace_icmp_matches_protocol_and_quoted_target", run: test_trace_icmp_transport },
        TestCase { name: "trace_udp_probe_answers_match", run: test_trace_udp },
        TestCase { name: "udp_broadcast_is_heard_locally", run: test_local_broadcast },
        TestCase { name: "udp_ports_belong_to_a_user", run: test_udp_owner },
        TestCase { name: "trace_tcp_probe_answers_match", run: test_trace_tcp },
        TestCase { name: "tcp_connect_status_ignores_recycled_slot", run: test_tcp_slot_identity },
        TestCase { name: "tcp_segments_fit_peer_and_path", run: test_tcp_segment_size },
        TestCase { name: "tcp_sack_repeats_only_gaps", run: test_tcp_sack },
        TestCase { name: "tcp_bursts_for_the_adapter", run: test_tcp_bursts },
        TestCase { name: "tcp_unreachable_ends_connect", run: test_tcp_unreachable },
        TestCase { name: "tcp_connect_without_answer_ends", run: test_tcp_connect_expiry },
        TestCase { name: "tcp_rest_arrives_after_close", run: test_tcp_left_connections },
        TestCase { name: "tcp_newer_times_are_not_old", run: test_tcp_times_ahead },
        TestCase { name: "dns_waits_for_the_reply_to_its_query", run: test_dns_reply },
    ],
};

fn test_config_root(ctx: &mut TestContext) {
    for cmd in [1u32, 6, 8, 11, 13, 35, 36, 40] {
        ctx.expect_true(net_config_needs_root(cmd), "state-changing command needs root");
    }
}

fn test_nic_switch(ctx: &mut TestContext) {
    ctx.expect_true(net_config_needs_desktop_user(2), "NIC off is for root or the desktop user");
    ctx.expect_true(net_config_needs_desktop_user(3), "NIC on is for root or the desktop user");
    ctx.expect_false(net_config_needs_root(2), "and not root only");
    ctx.expect_false(net_config_needs_desktop_user(1), "IP configuration is never delegated");
    ctx.expect_false(net_config_needs_desktop_user(8), "interface configuration is never delegated");
}

fn test_desktop_user(ctx: &mut TestContext) {
    let session = (7u32 << 16) | 1000;
    ctx.expect_true(desktop_user_allowed(1000, session), "owner of the active session");
    ctx.expect_false(desktop_user_allowed(1001, session), "another user");
    ctx.expect_false(desktop_user_allowed(1000, 0), "login screen: no desktop user");
    ctx.expect_true(desktop_user_allowed(0, 0), "root always");
    ctx.expect_true(desktop_user_allowed(0, session), "root with a session");
    ctx.expect_false(desktop_user_allowed(1000, 7 << 16), "session of uid 0 gives nothing to others");
}

fn test_wifi_choice(ctx: &mut TestContext) {
    let visit = crate::task::users::driver_visit::UID;
    let session = (7u32 << 16) | 1000;
    ctx.expect_true(wifi_choice_allowed(visit, 0, true), "a visit while nobody is signed in");
    ctx.expect_false(wifi_choice_allowed(visit, session, true), "a visit while somebody is signed in");
    ctx.expect_false(wifi_choice_allowed(visit, 0, false), "its account without a visit");
    ctx.expect_false(wifi_choice_allowed(1000, 0, false), "another account at the login screen");
    ctx.expect_false(wifi_choice_allowed(1001, session, false), "another account");
    ctx.expect_true(wifi_choice_allowed(1000, session, false), "owner of the active session");
    ctx.expect_true(wifi_choice_allowed(0, 0, false), "root always");
    // Adapters use the other rule, which knows nothing of visits.
    ctx.expect_true(net_config_needs_desktop_user(2) && net_config_needs_desktop_user(3) && net_config_needs_desktop_user(38), "adapters");
    ctx.expect_false(desktop_user_allowed(visit, 0), "a visit does not switch adapters");
    ctx.expect_false(desktop_user_allowed(visit, session), "nor with a session");
}

fn test_config_open(ctx: &mut TestContext) {
    for cmd in [0u32, 4, 5, 7, 9, 10, 12, 22, 23, 24, 25, 28] {
        ctx.expect_false(net_config_needs_root(cmd), "own-data command stays open (limited elsewhere)");
    }
}

fn test_trace_root(ctx: &mut TestContext) {
    for cmd in [14u32, 15, 16, 17, 26, 27] {
        ctx.expect_true(net_config_needs_root(cmd), "packet trace / passive data is root only");
    }
}

fn test_unknown_cmd(ctx: &mut TestContext) {
    // Unknown commands fall through to `u32::MAX` in the handler, which is
    // the deny-by-default answer; the root gate must not accept them either.
    ctx.expect_false(net_config_needs_root(99), "unknown command");
}

fn test_ports(ctx: &mut TestContext) {
    ctx.expect_false(bind_allowed(1000, 53), "user cannot take DNS");
    ctx.expect_false(bind_allowed(1000, 123), "user cannot take NTP");
    ctx.expect_false(bind_allowed(1000, 1023), "last privileged port");
    ctx.expect_true(bind_allowed(1000, 1024), "first unprivileged port");
    ctx.expect_true(bind_allowed(1000, 5353), "mDNS client port");
    ctx.expect_true(bind_allowed(0, 53), "root may serve DNS");
}

fn test_wifi_cap(ctx: &mut TestContext) {
    ctx.expect_eq(required_cap(syscall::SYS_WIFI), CAP_NETWORK, "SYS_WIFI is gated by the network capability");
    ctx.expect_eq(required_cap(syscall::SYS_NET_CONFIG), CAP_NETWORK, "SYS_NET_CONFIG too");
}

const HZ_WINDOW: u32 = u32::MAX; // never refills during a test

fn test_rate_classes(ctx: &mut TestContext) {
    ctx.expect_eq(osfp::rate_take(41_000, CLASS_TRACE, 40, 40, 200, HZ_WINDOW), 40, "user drains the trace bucket");
    ctx.expect_eq(osfp::rate_take(41_000, CLASS_TRACE, 1, 40, 200, HZ_WINDOW), 0, "then is refused");
    ctx.expect_eq(osfp::rate_take(41_000, CLASS_ARP, 1, 768, 3072, HZ_WINDOW), 1, "ARP bucket is separate");
    ctx.expect_eq(osfp::rate_take(41_001, CLASS_TRACE, 1, 40, 200, HZ_WINDOW), 1, "another user is unaffected");
}

fn test_rate_partial(ctx: &mut TestContext) {
    ctx.expect_eq(osfp::rate_take(41_010, CLASS_ARP, 700, 768, 3072, HZ_WINDOW), 700, "first request fits");
    ctx.expect_eq(osfp::rate_take(41_010, CLASS_ARP, 256, 768, 3072, HZ_WINDOW), 68, "second is cut to what is left");
    ctx.expect_eq(osfp::rate_take(41_010, CLASS_ARP, 256, 768, 3072, HZ_WINDOW), 0, "then nothing");
    ctx.expect_eq(osfp::rate_take(41_011, CLASS_ARP, 5000, 768, 3072, HZ_WINDOW), 768, "a single request is capped at the limit");
}

fn test_rate_root(ctx: &mut TestContext) {
    let first = osfp::rate_take(0, CLASS_ARP, 5000, 768, 3072, HZ_WINDOW);
    ctx.expect_true(first > 768, "root gets more than a user");
    ctx.expect_true(first <= 3072, "but not unlimited");
}

const TARGET: Ipv4Addr = Ipv4Addr([192, 0, 2, 20]);
const HOP: Ipv4Addr = Ipv4Addr([192, 0, 2, 1]);

fn test_trace_match(ctx: &mut TestContext) {
    let id = trace::ID_BIT | 0x1111;
    trace::add_pending(id, 7, 1000, 5, TARGET);
    trace::answer(HOP, id, 6, None);
    ctx.expect_none(trace::take(id, 6), "wrong sequence is ignored");
    trace::answer(HOP, id ^ 1, 5, None);
    ctx.expect_none(trace::take(id ^ 1, 5), "wrong identifier is ignored");
    trace::answer(HOP, id, 5, None);
    ctx.expect_true(trace::take(id, 5) == Some(HOP), "matching id and seq is delivered");
    trace::remove(id);
}

fn test_trace_owner(ctx: &mut TestContext) {
    let a = trace::ID_BIT | 0x2222;
    let b = trace::ID_BIT | 0x3333;
    trace::add_pending(a, 1, 1000, 9, TARGET);
    trace::add_pending(b, 2, 1001, 9, TARGET); // same seq, other owner
    trace::answer(HOP, a, 9, None);
    ctx.expect_none(trace::take(b, 9), "the other owner cannot see or take it");
    ctx.expect_true(trace::take(a, 9) == Some(HOP), "the sender gets it");
    trace::remove(a);
    trace::remove(b);
}

fn test_trace_reply_src(ctx: &mut TestContext) {
    let id = trace::ID_BIT | 0x4444;
    trace::add_pending(id, 3, 1000, 1, TARGET);
    trace::answer(HOP, id, 1, Some(Ipv4Addr([192, 0, 2, 99])));
    ctx.expect_none(trace::take(id, 1), "reply from a different host is rejected");
    trace::answer(TARGET, id, 1, Some(TARGET));
    ctx.expect_true(trace::take(id, 1) == Some(TARGET), "reply from the target is accepted");
    trace::remove(id);
}

fn test_trace_unsolicited(ctx: &mut TestContext) {
    let before = trace::hit_count();
    for i in 0..200u16 {
        trace::answer(HOP, trace::ID_BIT | (0x5000 + i), i, None);
    }
    ctx.expect_eq(trace::hit_count(), before, "answers without a pending probe are not stored");
    let uid = 41_900;
    for i in 0..trace::USER_INFLIGHT as u16 {
        trace::add_pending(trace::ID_BIT | (0x6000 + i), 50 + i as u32, uid, i, TARGET);
    }
    ctx.expect_eq(trace::pending_for(uid), trace::USER_INFLIGHT, "in-flight probes are tracked per user");
    for i in 0..trace::USER_INFLIGHT as u16 {
        trace::remove(trace::ID_BIT | (0x6000 + i));
    }
    ctx.expect_eq(trace::pending_for(uid), 0, "and released afterwards");
}

const OWN: Ipv4Addr = Ipv4Addr([10, 0, 0, 2]);

/// ICMP error from a router or the target that quotes our probe: IP header
/// plus the first 8 bytes of the UDP/TCP header.
fn icmp_error(kind: u8, code: u8, proto: u8, l4: &[u8]) -> alloc::vec::Vec<u8> {
    let mut v = alloc::vec![kind, code, 0, 0, 0, 0, 0, 0];
    v.extend_from_slice(&[0x45, 0, 0, 52, 0, 0, 0x40, 0, 1, proto, 0, 0]);
    v.extend_from_slice(&OWN.0);
    v.extend_from_slice(&TARGET.0);
    v.extend_from_slice(&l4[..8]);
    v
}

fn test_trace_icmp_transport(ctx: &mut TestContext) {
    use crate::net::ipv4::PROTO_ICMP;
    let id = trace::PORT_BASE + 7;
    let seq = 19u16;
    let mut echo = [0u8; 8];
    echo[4..6].copy_from_slice(&id.to_be_bytes());
    echo[6..8].copy_from_slice(&seq.to_be_bytes());

    // The source-port range overlaps the ICMP identifier range. An old
    // ICMP reply or quote must never satisfy a new UDP or TCP probe.
    for port in [None, Some(443)] {
        trace::add_pending_l4(id, 13, seq, TARGET, port, 33450, 0);
        echo[0] = 0;
        trace::feed(TARGET, PROTO_ICMP, &echo);
        ctx.expect_none(trace::take_kind(id, seq), "echo reply cannot satisfy an L4 probe");
        echo[0] = 8;
        trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_ICMP, &echo));
        ctx.expect_none(trace::take_kind(id, seq), "echo quote cannot satisfy an L4 probe");
        trace::remove(id);
    }

    trace::add_pending(id, 13, 1000, seq, TARGET);
    let mut quote = icmp_error(11, 0, PROTO_ICMP, &echo);
    quote[24..28].copy_from_slice(&HOP.0);
    trace::feed(HOP, PROTO_ICMP, &quote);
    ctx.expect_none(trace::take_kind(id, seq), "echo quote must name the probed target");
    trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_ICMP, &echo));
    ctx.expect_true(trace::take_kind(id, seq) == Some((HOP, 1)), "matching echo quote is accepted");
    trace::remove(id);
}

fn test_trace_udp(ctx: &mut TestContext) {
    use crate::net::ipv4::{PROTO_ICMP, PROTO_UDP};
    let id = trace::PORT_BASE + 5;
    trace::add_pending_l4(id, 11, 7, TARGET, None, 33450, 0);
    let probe = trace::packet(OWN, TARGET, None, id, 33450, 0);
    let other = trace::packet(OWN, TARGET, None, id, 33451, 0);
    trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_UDP, &other));
    ctx.expect_none(trace::take_kind(id, 7), "a quote with another destination port is ignored");
    trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_UDP, &probe));
    ctx.expect_true(trace::take_kind(id, 7) == Some((HOP, 1)), "time exceeded of a router is delivered");
    trace::feed(HOP, PROTO_ICMP, &icmp_error(3, 3, PROTO_UDP, &probe));
    ctx.expect_true(trace::take_kind(id, 7) == Some((HOP, 2)), "port unreachable from a router is no arrival");
    trace::feed(TARGET, PROTO_ICMP, &icmp_error(3, 3, PROTO_UDP, &probe));
    ctx.expect_true(trace::take_kind(id, 7) == Some((TARGET, 0)), "port unreachable from the target means reached");
    trace::remove(id);
    trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_UDP, &probe));
    ctx.expect_none(trace::take_kind(id, 7), "nothing is stored once the probe is gone");
}

fn test_local_broadcast(ctx: &mut TestContext) {
    use crate::net::{types::Ipv4Addr, udp};
    const FROM: u16 = 47_811;
    const TO: u16 = 47_812;
    if !udp::bind(FROM) {
        udp::init(); // the tests run before the network starts
        udp::bind(FROM);
    }
    ctx.expect_true(udp::bind(TO), "a free port");
    ctx.expect_false(udp::send(Ipv4Addr::BROADCAST, FROM, TO, b"who is there"), "needs SO_BROADCAST");
    udp::set_opt(FROM, udp::SO_BROADCAST, 1);
    ctx.expect_true(udp::send(Ipv4Addr::BROADCAST, FROM, TO, b"who is there"), "a broadcast is sent");
    let heard = udp::recv(TO);
    ctx.expect_true(
        heard.is_some_and(|d| d.src_port == FROM && d.data == b"who is there"),
        "a program on this computer hears it",
    );
    ctx.expect_true(udp::recv(TO).is_none(), "and hears it once");
    udp::unbind(FROM);
    udp::unbind(TO);
}

fn test_udp_owner(ctx: &mut TestContext) {
    use crate::net::udp::{self, kunit_hooks::give};
    use crate::syscall::handlers::net::{sys_udp_set_opt, sys_udp_unbind};
    const PORT: u16 = 47_813;
    const FROM: u16 = 47_814;
    let here = Ipv4Addr([127, 0, 0, 1]);
    let me = crate::task::scheduler::current_thread_uid();
    let tid = crate::task::scheduler::current_tid();
    if !udp::bind(PORT) {
        udp::init(); // the tests run before the network starts
        udp::bind(PORT);
    }
    ctx.expect_true(udp::open_to_current(PORT), "one's own port");
    give(PORT, tid + 1, me);
    ctx.expect_true(udp::settings_for_current(PORT) == Some((me, 0)), "a port of another thread of the same user");
    ctx.expect_true(sys_udp_set_opt(PORT as u32, udp::SO_BROADCAST, 1) == 0, "with its options");

    give(PORT, tid + 1, me + 1);
    udp::send(here, FROM, PORT, b"private");
    ctx.expect_true(!udp::open_to_current(PORT), "no sending from the port of another user");
    ctx.expect_true(sys_udp_set_opt(PORT as u32, udp::SO_BROADCAST, 0) == u32::MAX, "nor changing it");
    ctx.expect_true(sys_udp_unbind(PORT as u32) == u32::MAX, "nor taking it away");
    ctx.expect_true(udp::recv_as(PORT, Some(me)).is_none(), "nor reading, also if it changed hands while waiting");
    ctx.expect_true(udp::recv_as(PORT, Some(me + 1)).is_some_and(|d| d.data == b"private"), "it is still there for its user");

    give(PORT, tid + 1, me);
    ctx.expect_true(sys_udp_unbind(PORT as u32) == 0, "the same user gives it back");
    ctx.expect_true(udp::open_to_current(PORT), "a number that nobody has bound");
}

fn test_trace_tcp(ctx: &mut TestContext) {
    use crate::net::ipv4::{PROTO_ICMP, PROTO_TCP};
    let id = trace::PORT_BASE + 6;
    let isn = 0x1234_5678;
    trace::add_pending_l4(id, 12, 8, TARGET, Some(443), 0, isn);
    let probe = trace::packet(OWN, TARGET, Some(443), id, 0, isn);
    let guessed = trace::packet(OWN, TARGET, Some(443), id, 0, isn ^ 1);
    trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_TCP, &guessed));
    ctx.expect_none(trace::take_kind(id, 8), "a quote with another sequence number is ignored");
    trace::feed(HOP, PROTO_ICMP, &icmp_error(11, 0, PROTO_TCP, &probe));
    ctx.expect_true(trace::take_kind(id, 8) == Some((HOP, 1)), "time exceeded of a router is delivered");
    trace::feed(TARGET, PROTO_ICMP, &icmp_error(3, 3, PROTO_TCP, &probe));
    ctx.expect_true(trace::take_kind(id, 8) == Some((TARGET, 2)), "TCP port unreachable is an error, not proof of arrival");
    let reply = |from_port: u16, ack: u32, flags: u8| {
        let mut t = [0u8; 20];
        t[0..2].copy_from_slice(&from_port.to_be_bytes());
        t[2..4].copy_from_slice(&id.to_be_bytes());
        t[8..12].copy_from_slice(&ack.to_be_bytes());
        t[12] = 5 << 4;
        t[13] = flags;
        t
    };
    trace::feed(TARGET, PROTO_TCP, &reply(443, isn.wrapping_add(2), 0x12));
    ctx.expect_none(trace::take_kind(id, 8), "a SYN-ACK with a wrong ack number is ignored");
    trace::feed(HOP, PROTO_TCP, &reply(443, isn.wrapping_add(1), 0x12));
    ctx.expect_none(trace::take_kind(id, 8), "a SYN-ACK from another host is ignored");
    trace::feed(TARGET, PROTO_TCP, &reply(80, isn.wrapping_add(1), 0x12));
    ctx.expect_none(trace::take_kind(id, 8), "a SYN-ACK from another port is ignored");
    trace::feed(TARGET, PROTO_TCP, &reply(443, isn.wrapping_add(1), 0x14));
    ctx.expect_true(trace::take_kind(id, 8) == Some((TARGET, 0)), "RST-ACK of the target means reached");
    trace::feed(TARGET, PROTO_TCP, &reply(443, isn.wrapping_add(1), 0x12));
    ctx.expect_true(trace::take_kind(id, 8) == Some((TARGET, 0)), "SYN-ACK of the target means reached too");
    trace::remove(id);
}

fn test_tcp_slot_identity(ctx: &mut TestContext) {
    use crate::net::tcp::connect::ConnectStatus;
    let Some((own, foreign, untouched, quick)) = crate::net::tcp::connect::kunit_slot_identity() else {
        ctx.skip("no free TCP slot");
        return;
    };
    ctx.expect_true(own == ConnectStatus::Established, "own connection is reported");
    ctx.expect_true(foreign == ConnectStatus::Failed, "a recycled slot counts as failed");
    ctx.expect_true(untouched, "the other connection is not removed");
    ctx.expect_true(quick == ConnectStatus::Established, "a peer that closed right after its data was connected");
}

fn test_tcp_segment_size(ctx: &mut TestContext) {
    let sizes = crate::net::tcp::stream::kunit_segment_sizes();
    ctx.expect_true(sizes == [536, 1460, 1388, 1388, 1260, 0], "segments fit the other side and the path");
    let sizes = crate::net::tcp::stream::kunit_segment_sizes_v6();
    ctx.expect_true(sizes == [1220, 1440, 1368, 1240], "the same over IPv6");
}

fn test_tcp_sack(ctx: &mut TestContext) {
    ctx.expect_true(crate::net::tcp::sack::kunit_report(), "the ranges behind gaps are reported, newest first");
    let repeats = crate::net::tcp::sack::kunit_repeats();
    let end = (u32::MAX, 0);
    // Gap 0..1000 and 3000..4500, then 6000..6500, then the timer starts over.
    let with = [(0, 1000), (3000, 1000), (4000, 500), (6000, 500), end];
    // Only the first segment is known to be missing, each answer shows one more.
    let without = [(0, 1000), (3000, 1000), end];
    let expected: alloc::vec::Vec<_> = with.into_iter().chain(without).collect();
    if repeats != expected {
        crate::serial_println!("  repeated: {:?}", repeats);
    }
    ctx.expect_true(repeats == expected, "exactly the missing segments are repeated");
}

fn test_tcp_bursts(ctx: &mut TestContext) {
    let sizes = crate::net::tcp::stream::kunit_bursts();
    ctx.expect_true(sizes == [44 * 1460, 3 * 1460, 2 * 1460, 80], "bursts are full segments within the window");
    let data: alloc::vec::Vec<u8> = (0..5001u32).map(|i| (i * 7 + i / 251) as u8).collect();
    for v6 in [false, true] {
        let cut = crate::net::large::kunit_cut(v6, &data, 1440);
        ctx.expect_true(cut.as_deref() == Some(&[1440, 1440, 1440, 681][..]), "headers of a burst fit every segment");
    }
    // The fast sum against the plain one, for all lengths and places.
    let plain = |data: &[u8]| {
        let mut sum = 0u32;
        for pair in data.chunks(2) {
            sum += u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]) as u32;
        }
        while sum >> 16 != 0 { sum = (sum & 0xffff) + (sum >> 16); }
        sum as u16
    };
    let same = (0..70).all(|from| (0..150).all(|n| {
        let part = &data[from..from + n];
        crate::net::checksum::sum(part) == plain(part)
    })) && crate::net::checksum::sum(&[0xff; 4096]) == 0xffff;
    ctx.expect_true(same, "the sum is the same as word by word");
}

fn test_tcp_unreachable(ctx: &mut TestContext) {
    let [other, ours, closed, open] = crate::net::tcp::stream::kunit_unreachable();
    ctx.expect_false(other, "a report about another packet changes nothing");
    ctx.expect_true(ours && closed, "a report about our SYN ends the attempt");
    ctx.expect_false(open, "an open connection survives");
}

fn test_tcp_connect_expiry(ctx: &mut TestContext) {
    let [few, early, expired, open] = crate::net::tcp::stream::kunit_connect_expiry();
    ctx.expect_false(few || early, "the last repetition gets its full time");
    ctx.expect_true(expired, "then the attempt ends as timed out");
    ctx.expect_false(open, "an open connection is not affected");
}

fn test_tcp_left_connections(ctx: &mut TestContext) {
    use crate::net::tcp::stream::{kunit_closed_window, kunit_leave, kunit_left_expiry};
    let [rest, empty, unused, reset, ending] = kunit_leave();
    ctx.expect_true(rest && ending, "accepted bytes and the end are still delivered after close");
    ctx.expect_false(empty || unused || reset, "without a rest nothing stays behind");
    let [early, late, repeated, given_up] = kunit_left_expiry();
    ctx.expect_false(early || repeated, "the other side gets its full time");
    ctx.expect_true(late && given_up, "then the connection is given up");
    let [closed, open, silent] = kunit_closed_window();
    ctx.expect_true(closed < silent, "a full receiver that answers is not given up");
    ctx.expect_true(open == silent, "an open window changes nothing");
    let opens = crate::net::tcp::stream::kunit_window_opens();
    ctx.expect_true(opens == [(0, 1460), (1460, 1460), (1, 1460)], "only a refused probe is sent again when there is room");
}

fn test_tcp_times_ahead(ctx: &mut TestContext) {
    let (over, ages) = crate::net::tcp::stream::kunit_times_ahead();
    for [ahead, early, late] in over {
        ctx.expect_false(ahead, "a time stamp newer than the timer is not over");
        ctx.expect_true(!early && late, "it is over when its time has come");
    }
    ctx.expect_true(ages == [30 * 86_400_000, 10], "long pauses count, also when the ticks start again");
}

fn test_dns_reply(ctx: &mut TestContext) {
    use crate::net::dns::{classify, Reply};
    let reply = |id: u16, flags: [u8; 2]| {
        let mut data = [0u8; 12];
        data[..2].copy_from_slice(&id.to_be_bytes());
        data[2..4].copy_from_slice(&flags);
        data
    };
    ctx.expect_true(classify(&reply(0xAAB1, [0x81, 0x80]), 0xAAB1) == Reply::Final, "answer");
    ctx.expect_true(classify(&reply(0xAAB1, [0x81, 0x83]), 0xAAB1) == Reply::Final, "unknown name");
    ctx.expect_true(classify(&reply(0xAAB1, [0x81, 0x82]), 0xAAB1) == Reply::Busy, "server failure");
    ctx.expect_true(classify(&reply(0xAAB0, [0x81, 0x80]), 0xAAB1) == Reply::Other, "reply to another query");
    ctx.expect_true(classify(&reply(0xAAB1, [0x01, 0x00]), 0xAAB1) == Reply::Other, "a query");
    ctx.expect_true(classify(&[0xAA, 0xB1], 0xAAB1) == Reply::Other, "too short");
}
