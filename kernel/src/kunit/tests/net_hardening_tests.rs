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
    bind_allowed, desktop_user_allowed, net_config_needs_desktop_user, net_config_needs_root,
};
use crate::task::capabilities::{required_cap, CAP_NETWORK};

pub static SUITE: TestSuite = TestSuite {
    name: "net::hardening",
    cases: &[
        TestCase { name: "config_changes_need_root", run: test_config_root },
        TestCase { name: "nic_switch_is_for_root_or_desktop_user", run: test_nic_switch },
        TestCase { name: "desktop_user_is_the_session_owner_only", run: test_desktop_user },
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
    ],
};

fn test_config_root(ctx: &mut TestContext) {
    for cmd in [1u32, 6, 8, 11, 13] {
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
