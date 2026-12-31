// SPDX-License-Identifier: MIT
extern crate alloc;
#[path = "../../drivers/usb/cdc_ecm/layout.rs"]
mod cdc;
#[path = "../../drivers/usb/hid/held.rs"]
mod held;
#[path = "../../kernel/src/drivers/input/pointer.rs"]
mod pointer;

const CONTROL: &[u8] = &[9, 4, 0, 0, 1, 2, 2, 1, 0];
const UNION: &[u8] = &[5, 36, 6, 0, 3];
const INPUT: &[u8] = &[7, 5, 129, 2, 64, 0, 0];
const OUTPUT: &[u8] = &[7, 5, 2, 2, 64, 0, 0];
const DATA: &[u8] = &[9, 4, 1, 0, 2, 10, 0, 0, 0];
const OTHER: &[u8] = &[9, 4, 3, 1, 2, 10, 0, 0, 0];

#[test]
fn acm_uses_its_own_union_and_alternate() {
    let raw = [CONTROL, UNION, DATA, INPUT, OUTPUT, OTHER, INPUT, OUTPUT].concat();
    let f = cdc::serial(&raw, 0).unwrap();
    assert_eq!((f.data, f.alternate), (3, 1));
    assert!(cdc::select(&raw, 0).is_none());
    for end in 0..raw.len() {
        assert!(cdc::serial(&raw[..end], 0).is_none());
    }
    assert!(cdc::serial(&[CONTROL, UNION, UNION, OTHER, INPUT, OUTPUT].concat(), 0).is_none());
}

#[test]
fn acm_only_unambiguous_fallback_and_valid_endpoints() {
    let raw = [CONTROL, DATA, INPUT, OUTPUT].concat();
    assert_eq!(cdc::serial(&raw, 0).unwrap().data, 1);
    assert!(cdc::serial(&raw, 2).is_none());
    for ep in [
        &[7, 5, 0x80, 2, 64, 0, 0][..],
        &[7, 5, 0xa1, 2, 64, 0, 0],
        &[7, 5, 0x81, 2, 0, 0, 0],
        &[7, 5, 0x81, 2, 1, 4, 0],
    ] {
        assert!(cdc::serial(&[CONTROL, DATA, ep, OUTPUT].concat(), 0).is_none());
    }
}

#[test]
fn acm_advertises_optional_class_controls() {
    for bits in 0..=3 {
        let d = [CONTROL, &[4, 36, 2, bits], DATA, INPUT, OUTPUT].concat();
        assert_eq!(cdc::serial(&d, 0).unwrap().line_control, bits & 2 != 0);
    }
}

#[test]
fn rndis_does_not_bind_serial_even_with_union() {
    let mut rndis = CONTROL.to_vec();
    rndis[7] = 255;
    for class in [[2, 2, 255], [0xe0, 1, 3]] {
        rndis[5..8].copy_from_slice(&class);
        let raw = [&rndis[..], UNION, OTHER, INPUT, OUTPUT].concat();
        assert!(cdc::serial(&raw, 0).is_none());
        assert_eq!(cdc::rndis(&raw, 0).unwrap().data, 3);
        for end in 0..raw.len() {
            assert!(cdc::rndis(&raw[..end], 0).is_none());
        }
    }
    assert!(cdc::rndis(&[CONTROL, UNION, OTHER, INPUT, OUTPUT].concat(), 0).is_none());
}

fn ptp_descriptor() -> Vec<u8> {
    include_str!("precision.hex")
        .split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect()
}

fn contact(id: u8, x: u16, y: u16) -> [u8; 5] {
    let [a, b] = x.to_le_bytes();
    let [c, d] = y.to_le_bytes();
    [id << 2 | 3, a, b, c, d]
}

fn frame(first: [u8; 5], second: [u8; 5], count: u8, click: bool) -> Vec<u8> {
    [&[4][..], &first, &second, &[count | (click as u8) << 4]].concat()
}

#[test]
fn precision_preferred_over_emulated_mouse_and_configuration_is_bounded() {
    let desc = ptp_descriptor();
    let p = pointer::Pointer::parse(&desc).unwrap();
    assert_eq!(p.kind, pointer::Kind::Touchpad);
    assert_eq!(p.mode, Some((17, &[3][..])));
    assert_eq!(p.bytes(), 12);
    assert_eq!(
        pointer::Pointer::mouse(&desc).unwrap().kind,
        pointer::Kind::Mouse
    );
    let mut broken = desc.clone();
    broken.extend([0x85, 17, 0xB1, 2]);
    assert_eq!(
        pointer::Pointer::parse(&broken).unwrap().kind,
        pointer::Kind::Mouse
    );
    for end in 0..desc.len() {
        assert!(!pointer::Pointer::parse(&desc[..end]).is_some_and(|p| p.mode.is_some()));
    }
    let mut cmd = [0; 14];
    use pointer::precision::set_mode;
    assert_eq!(
        set_mode(0x20, 0x1234, (17, &[3]), &mut cmd),
        Some(&[32, 0, 63, 3, 17, 52, 18, 4, 0, 17, 3][..])
    );
    assert_eq!(
        set_mode(0x20, 0x1234, (3, &[3]), &mut cmd),
        Some(&[32, 0, 51, 3, 52, 18, 4, 0, 3, 3][..])
    );
    assert_eq!(
        set_mode(0x20, 0x1234, (3, &[3, 0]), &mut cmd),
        Some(&[32, 0, 51, 3, 52, 18, 5, 0, 3, 3, 0][..])
    );
    assert_eq!(set_mode(0x20, 0x1234, (17, &[3, 0]), &mut cmd).unwrap().len(), 12);
    assert!(set_mode(0x20, 0, (1, &[3]), &mut cmd).is_none());
    assert!(set_mode(0x20, 0x1234, (1, &[]), &mut cmd).is_none());
}

/// Descriptor of the I2C touchpad 04F3:313A, as recorded in the HID tests of
/// Linux. Its mode has two bytes, and every report holds one finger.
#[test]
fn elan_touchpad_with_a_mode_of_two_bytes() {
    let desc: Vec<u8> = include_str!("elan_touchpad.hex")
        .split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect();
    let mut p = pointer::Pointer::parse(&desc).unwrap();
    assert_eq!(p.kind, pointer::Kind::Touchpad);
    assert_eq!(p.mode, Some((3, &[3, 0][..])));
    // The same with two values of one byte
    let mut pairs = desc.clone();
    let mode = desc.windows(2).position(|w| w == [9, 0x52]).unwrap() + 6;
    assert_eq!(desc[mode..mode + 4], [0x75, 16, 0x95, 1]);
    pairs[mode..mode + 4].copy_from_slice(&[0x75, 8, 0x95, 2]);
    assert_eq!(pointer::Pointer::parse(&pairs).unwrap().mode, Some((3, &[3, 3][..])));

    let mut report = |id: u8, x: u16, y: u16, n: u8, down: bool| {
        let ([a, b], [c, d]) = (x.to_le_bytes(), y.to_le_bytes());
        // Confidence and tip, contact, position, time, number of fingers.
        // This model has separate buttons, which begin with number 2.
        let raw = [4, 3 | (down as u8) << 2 | id << 4, a, b, c, d, 0, 0, n, 0, 0, 0];
        p.decode(&raw, (3800, 1772))
    };
    assert_eq!(report(1, 100, 100, 1, false), Some((0, 0, 0, 0)));
    assert_eq!(report(1, 110, 105, 1, false).map(|m| (m.0 > 0, m.1 > 0, m.3)), Some((true, true, 0)));
    assert_eq!(report(1, 110, 105, 1, true), Some((0, 0, 0, 1)));
    // Two fingers arrive in two reports.
    assert_eq!(report(1, 110, 105, 2, false), None);
    assert_eq!(report(2, 900, 105, 0, false), Some((0, 0, 0, 0)));
}

#[test]
fn precision_click_drag_lift_palm_and_reordered_scroll() {
    let mut p = pointer::Pointer::parse(&ptp_descriptor()).unwrap();
    let mut report = |a, b, n, down| p.decode(&frame(a, b, n, down), (4096, 4096));
    let a = contact(2, 100, 200);
    let b = contact(3, 350, 400);
    assert_eq!(report(a, b, 1, true), Some((0, 0, 0, 1)));
    assert_eq!(
        report(contact(2, 110, 210), b, 1, true),
        Some((10, 10, 0, 1))
    );
    assert_eq!(report(a, b, 2, false), Some((0, 0, 0, 0)));
    assert_eq!(
        report(contact(3, 350, 528), contact(2, 100, 328), 2, false),
        Some((0, 0, 1, 0))
    );
    assert_eq!(report(b, a, 2, false), Some((0, 0, -1, 0)));
    let mut palm = a;
    palm[0] &= !2;
    assert_eq!(report(palm, b, 2, false), Some((0, 0, 0, 0)));
    assert_eq!(
        report(palm, contact(3, 340, 399), 2, false),
        Some((-10, -1, 0, 0))
    );
    assert_eq!(report(a, b, 0, false), Some((0, 0, 0, 0)));
    assert_eq!(report(b, a, 1, false), Some((0, 0, 0, 0)));
    assert_eq!(report(a, a, 2, false), Some((0, 0, 0, 0)));
    assert_eq!(report(a, b, 11, false), Some((0, 0, 0, 0)));
}

#[test]
fn confidence_loss_resets_the_origin_even_with_the_same_contact_id() {
    for palm in [false, true] {
        let mut p = pointer::Pointer::parse(&ptp_descriptor()).unwrap();
        let mut report = |a| p.decode(&frame(a, [0; 5], 1, false), (4096, 4096));
        let mut mid = contact(1, 1100, 1100);
        if palm {
            mid[0] &= !2;
        }
        let delta = if palm { 0 } else { 1000 };
        assert_eq!(report(contact(1, 100, 100)), Some((0, 0, 0, 0)));
        assert_eq!(report(mid), Some((delta, delta, 0, 0)));
        assert_eq!(report(contact(1, 2100, 2100)), Some((delta, delta, 0, 0)));
        assert_eq!(report(contact(1, 2105, 2106)), Some((5, 6, 0, 0)));
    }
}

#[test]
fn separate_buttons_switches_and_several_modes_as_in_linux() {
    let base = ptp_descriptor();
    let with = |feature: &[u8]| {
        // Behind the mode, before the end of the configuration
        pointer::Pointer::parse(&[&base[..base.len() - 1], feature, &[0xc0]].concat()).unwrap()
    };
    let on = |p: &pointer::Pointer| p.switches.iter().filter_map(|s| s.data()).collect::<Vec<_>>();
    // Fingers and buttons, one bit each, and the rest of the byte
    let both = [0x85, 5, 9, 0x57, 9, 0x58, 0x75, 1, 0x95, 2, 0x25, 1, 0xb1, 2, 0x95, 6, 0xb1, 3];
    let p = with(&both);
    assert_eq!((p.kind, p.mode), (pointer::Kind::Touchpad, Some((17, &[3][..]))));
    assert_eq!(on(&p), [(5, [3, 0, 0, 0], 1)]);
    // Unknown data in the same report: nothing is written.
    assert!(on(&with(&[&both[..], &[9, 0x60, 0xb1, 2]].concat())).is_empty());
    assert!(on(&with(&[&[0x85, 5, 9, 0x60, 0x75, 8, 0x95, 1, 0xb1, 2], &both[..]].concat())).is_empty());
    // A second mode in another report is ignored.
    assert_eq!(with(&[0x85, 6, 9, 0x52, 0x25, 10, 0xb1, 2]).mode, Some((17, &[3][..])));
    let mut cmd = [0; 14];
    assert_eq!(pointer::precision::set_mode(0x20, 0x1234, (17, &[1; 4]), &mut cmd).unwrap().len(), 14);

    // Mode and number of the device in one report
    let at = base.windows(2).position(|w| w == [9, 0x52]).unwrap();
    let mut numbered = base.clone();
    numbered.splice(at + 2..at + 2, [9, 0x53]);
    let count = at + 4 + numbered[at + 4..].windows(2).position(|w| w == [0x95, 1]).unwrap();
    numbered[count + 1] = 2;
    let size = numbered[at..].windows(2).position(|w| w[0] == 0x75).unwrap() + at;
    numbered[size + 1] = 8;
    assert_eq!(pointer::Pointer::parse(&numbered).unwrap().mode, Some((17, &[3, 0][..])));
}

#[test]
fn hybrid_contact_continuation_does_not_move_the_pointer() {
    let mut raw = ptp_descriptor();
    let start = raw.windows(4).position(|s| s == [9, 34, 161, 2]).unwrap();
    let next = start
        + 4
        + raw[start + 4..]
            .windows(4)
            .position(|s| s == [9, 34, 161, 2])
            .unwrap();
    raw.drain(start..next);
    let mut p = pointer::Pointer::parse(&raw).unwrap();
    let mut report = |id, y, n| {
        p.decode(
            &[&[4][..], &contact(id, 35, y), &[n]].concat(),
            (4096, 4096),
        )
    };
    assert_eq!(report(1, 500, 2), None);
    assert_eq!(report(2, 750, 0), Some((0, 0, 0, 0)));
    assert_eq!(report(2, 622, 2), None);
    assert_eq!(report(1, 372, 0), Some((0, 0, -1, 0)));
}

#[test]
fn precision_does_not_drag_across_an_idle_reset_or_three_finger_gesture() {
    let mut pad = pointer::Pointer::parse(&ptp_descriptor()).unwrap();
    let a = contact(1, 200, 320);
    let b = contact(2, 400, 0);
    let c = contact(3, 800, 0);
    let screen = (2048, 2048);
    assert_eq!(
        pad.decode(&frame(a, b, 1, true), screen),
        Some((0, 0, 0, 1))
    );
    assert_eq!(pad.decode(&frame(a, b, 3, false), screen), None);
    assert_eq!(
        pad.decode(&frame(c, b, 0, false), screen),
        Some((0, 0, 0, 0))
    );
    assert_eq!(
        pad.decode(&frame(contact(1, 3000, 3000), b, 1, false), screen),
        Some((0, 0, 0, 0))
    );
    assert_eq!(pad.decode(&frame(a, b, 3, true), screen), None);
    pad.reset_motion();
    assert_eq!(
        pad.decode(&frame(c, b, 0, false), screen),
        Some((0, 0, 0, 0))
    );
    assert_eq!(
        pad.decode(&frame(a, b, 1, false), screen),
        Some((0, 0, 0, 0))
    );
}

#[test]
fn malformed_global_stack_and_feature_data_do_not_switch_modes() {
    let mut data = ptp_descriptor();
    let at = data
        .windows(4)
        .position(|w| w == [0x75, 8, 0x95, 1])
        .unwrap();
    data[at + 3] = 3;
    assert_eq!(
        pointer::Pointer::parse(&data).unwrap().kind,
        pointer::Kind::Mouse
    );
    for invalid in [vec![0xb4], vec![0xa4; 5], vec![0xa4]] {
        assert!(pointer::Pointer::parse(&[invalid, ptp_descriptor()].concat()).is_none());
    }
}

#[test]
fn short_touchpad_report_breaks_contact_but_other_ids_do_not() {
    let mut pad = pointer::Pointer::parse(&ptp_descriptor()).unwrap();
    let screen = (4096, 4096);
    let at = |x| frame(contact(1, x, 500), [0; 5], 1, false);
    assert_eq!(pad.decode(&at(100), screen), Some((0, 0, 0, 0)));
    assert_eq!(pad.decode(&[3], screen), None);
    assert_eq!(pad.decode(&at(110), screen), Some((10, 0, 0, 0)));
    let lift = frame([0; 5], [0; 5], 0, false);
    assert_eq!(pad.decode(&lift[..lift.len() - 1], screen), None);
    assert_eq!(pad.decode(&at(3000), screen), Some((0, 0, 0, 0)));
    assert_eq!(pad.decode(&at(3007), screen), Some((7, 0, 0, 0)));
}

#[test]
fn interrupted_hybrid_frame_does_not_jump_when_contact_id_is_reused() {
    let mut pad = pointer::Pointer::parse(&ptp_descriptor()).unwrap();
    let mut report = |x, n| {
        pad.decode(
            &frame(contact(1, x, 500), contact(2, 200, 300), n, false),
            (4096, 4096),
        )
    };
    assert_eq!(report(100, 1), Some((0, 0, 0, 0)));
    assert_eq!(report(120, 3), None);
    // Loss of the continuation packet breaks contact continuity.
    assert_eq!(report(3000, 1), Some((0, 0, 0, 0)));
    assert_eq!(report(3007, 1), Some((7, 0, 0, 0)));
}

fn ranged_pad(min: i16, max: i16) -> Vec<u8> {
    let mut raw = ptp_descriptor();
    let [lo, hi] = min.to_le_bytes();
    let [a, b] = max.to_le_bytes();
    for _ in 0..2 {
        let i = raw
            .windows(3)
            .position(|w| w == [0x26, 0xff, 0x0f])
            .unwrap();
        raw.splice(i..i + 3, [0x16, lo, hi, 0x26, a, b]);
    }
    raw
}

#[test]
fn signed_touchpad_coordinates_cross_zero_without_a_pointer_jump() {
    let mut pad = pointer::Pointer::parse(&ranged_pad(-2048, 2047)).unwrap();
    let mut update = |x: i16| {
        pad.decode(
            &frame(contact(1, x as u16, 0), [0; 5], 1, true),
            (4096, 4096),
        )
    };
    assert_eq!(update(-2), Some((0, 0, 0, 1)));
    assert_eq!(update(3), Some((5, 0, 0, 1)));
    assert_eq!(update(-3), Some((-6, 0, 0, 1)));
}

#[test]
fn touchpad_calibration_clamps_at_both_ends_and_resets_on_resolution_change() {
    let mut pad = pointer::Pointer::parse(&ranged_pad(100, 1100)).unwrap();
    let mut update = |x, screen| pad.decode(&frame(contact(1, x, 500), [0; 5], 1, false), screen);
    assert_eq!(update(50, (1001, 1001)), Some((0, 0, 0, 0)));
    assert_eq!(update(105, (1001, 1001)), Some((5, 0, 0, 0)));
    assert_eq!(update(1200, (1001, 1001)), Some((995, 0, 0, 0)));
    assert_eq!(update(1100, (2001, 1501)), Some((0, 0, 0, 0)));
    assert_eq!(update(1095, (2001, 1501)), Some((-10, 0, 0, 0)));
    for raw in [ranged_pad(8, 8), ranged_pad(50, 40)] {
        assert_eq!(
            pointer::Pointer::parse(&raw).unwrap().kind,
            pointer::Kind::Mouse
        );
    }
}

#[path = "../../drivers/usb/cdc_ecm/ncm.rs"]
mod ncm;

#[test]
fn ncm_selects_only_the_paired_ntb_interface() {
    let control = &[9, 4, 0, 0, 1, 2, 13, 0, 0][..];
    let ethernet = &[13, 36, 15, 7, 0, 0, 0, 0, 234, 5, 0, 0, 0];
    let caps = &[6, 36, 26, 0, 1, 17];
    let alt = &[9, 4, 3, 1, 2, 10, 0, 1, 0];
    let raw = [
        control, UNION, ethernet, caps, DATA, INPUT, OUTPUT, alt, INPUT, OUTPUT,
    ]
    .concat();
    let f = cdc::ncm(&raw, 0).unwrap();
    assert_eq!(
        (f.data, f.alternate, f.mac_index, f.ncm_capabilities),
        (3, 1, 7, Some(17))
    );
    assert!(cdc::select(&raw, 0).is_none());
    assert!(cdc::serial(&raw, 0).is_none());
    for end in 0..raw.len() {
        assert!(cdc::ncm(&raw[..end], 0).is_none());
    }
    for bad in [
        [control, UNION, ethernet, alt, INPUT, OUTPUT].concat(),
        [control, UNION, ethernet, caps, OTHER, INPUT, OUTPUT].concat(),
        [control, ethernet, caps, alt, INPUT, OUTPUT].concat(),
    ] {
        assert!(cdc::ncm(&bad, 0).is_none());
    }
}

const PARAMS: [u8; 28] = [
    28, 0, 3, 0, 0, 64, 0, 0, 8, 0, 0, 0, 8, 0, 0, 0, 0, 32, 0, 0, 8, 0, 0, 0, 8, 0, 16, 0,
];

#[test]
fn ncm_validates_limits_and_alignment_before_activation() {
    for end in 0..PARAMS.len() {
        assert!(ncm::Transport::parameters(&PARAMS[..end]).is_none());
    }
    for (i, v) in [
        (0, 27),
        (2, 2),
        (5, 7),
        (8, 0),
        (10, 8),
        (12, 2),
        (17, 7),
        (20, 3),
        (22, 8),
        (24, 0),
    ] {
        let mut bad = PARAMS;
        bad[i] = v;
        assert!(ncm::Transport::parameters(&bad).is_none());
    }
}

#[test]
fn ncm_roundtrip_preserves_frames_and_pads_only_on_packet_boundary() {
    let mut t = ncm::Transport::parameters(&PARAMS).unwrap();
    assert_eq!((t.input, t.formats), (4096, 3));
    let mut buf = [0xff; 4096];
    for n in 14..=1514 {
        let frame = vec![n as u8; n];
        let size = t.encode(&frame, 64, &mut buf).unwrap();
        assert_eq!(&buf[6..8], &((n - 14) as u16).to_le_bytes());
        assert_eq!(&buf[10..12], &[16, 0]);
        assert_eq!(&buf[24..26], &[34, 0]);
        assert_eq!(size, 34 + n + usize::from((34 + n) % 64 == 0));
        assert_eq!(
            t.decode(&buf[..size], |bytes| assert_eq!(bytes, frame)),
            Some(1)
        );
    }
    assert!(t.encode(&[0; 1515], 64, &mut buf).is_none());
    assert!(t.encode(&[0; 60], 64, &mut buf[..80]).is_none());
}

#[test]
fn ncm_chains_are_atomic_on_cycles_overlap_and_invalid_lengths() {
    let mut t = ncm::Transport::parameters(&PARAMS).unwrap();
    let mut b = [0; 174];
    t.encode(&[1; 60], 64, &mut b).unwrap();
    b[8] = 174;
    b.copy_within(16..32, 96);
    b[22] = 96;
    b[104] = 114;
    b[114..].fill(2);
    let mut values = Vec::new();
    assert_eq!(t.decode(&b, |f| values.push(f[0])), Some(2));
    assert_eq!(values, [1, 2]);
    for (i, v) in [
        (0, 0),
        (4, 8),
        (8, 173),
        (10, 8),
        (19, b'1'),
        (20, 14),
        (22, 16),
        (24, 0),
        (26, 80),
        (30, 3),
        (102, 16),
        (104, 34),
        (104, 98),
        (104, 113),
        (106, 61),
        (106, 13),
        (108, 1),
    ] {
        let mut bad = b;
        bad[i] = v;
        assert_eq!(t.decode(&bad, |_| panic!("partial frame delivery")), None);
    }
    for n in 0..b.len() {
        assert_eq!(t.decode(&b[..n], |_| panic!("truncated block")), None);
    }
}

#[test]
fn ncm_limits_aggregation_and_preserves_input_order() {
    let t = ncm::Transport::parameters(&PARAMS).unwrap();
    for count in [1usize, 32, 33] {
        let header = 16 + 8 + (count + 1) * 4;
        let start = header.next_multiple_of(8) + 2;
        let len = start + count * 16;
        let mut b = vec![0; len];
        b[..4].copy_from_slice(b"NCMH");
        b[4] = 12;
        b[8..10].copy_from_slice(&(len as u16).to_le_bytes());
        b[10] = 16;
        b[16..20].copy_from_slice(b"NCM0");
        b[20] = (header - 16) as u8;
        for i in 0..count {
            let at = 24 + i * 4;
            let data = start + i * 16;
            b[at..at + 2].copy_from_slice(&(data as u16).to_le_bytes());
            b[at + 2] = 16;
            b[data] = i as u8;
        }
        let mut seen = Vec::new();
        let n = t.decode(&b, |f| seen.push(f[0]));
        if count <= 32 {
            assert_eq!(n, Some(count));
            assert_eq!(seen, (0..count as u8).collect::<Vec<_>>());
        } else {
            assert!(n.is_none() && seen.is_empty());
        }
    }
}

#[path = "../../drivers/usb/hid/keyboard.rs"]
mod keyboard;

#[test]
fn report_keyboard_rejects_truncation_wrong_ids_and_non_keyboards() {
    let descriptor = [
        5, 1, 9, 6, 0xa1, 1, 0x85, 3, 5, 7, 0x19, 224, 0x29, 231, 0x15, 0, 0x25, 1, 0x75, 1, 0x95,
        8, 0x81, 2, 0x95, 1, 0x75, 8, 0x81, 1, 0x95, 5, 0x75, 1, 5, 8, 0x19, 1, 0x29, 5, 0x91, 2,
        0x95, 1, 0x75, 3, 0x91, 1, 0x95, 6, 0x75, 8, 0x15, 0, 0x25, 101, 5, 7, 0x19, 0, 0x29, 101,
        0x81, 0, 0xc0,
    ];
    let k = keyboard::Report::parse(&descriptor, 9).unwrap();
    let data = [3, 2, 0, 4, 0, 0, 0, 0, 0];
    assert_eq!(k.input(&data), Some(&data[1..]));
    assert_eq!(k.input(&data[..8]), None);
    assert_eq!(k.input(&[4; 9]), None);
    assert!(keyboard::Report::parse(&descriptor, 8).is_none());
    for end in 0..descriptor.len() {
        assert!(keyboard::Report::parse(&descriptor[..end], 9).is_none());
    }
    let plain = [&descriptor[..6], &descriptor[8..]].concat();
    assert_eq!(
        keyboard::Report::parse(&plain, 8)
            .unwrap()
            .input(&data[1..]),
        Some(&data[1..])
    );
    for (offset, value) in [(3, 2), (7, 0), (9, 9), (11, 223), (19, 2), (23, 3)] {
        let mut bad = descriptor;
        bad[offset] = value;
        assert!(keyboard::Report::parse(&bad, 9).is_none());
    }
    let mut composite = descriptor.to_vec();
    composite.extend_from_slice(&[5, 12, 9, 1, 0xa1, 1, 0x85, 5, 0x81, 2, 0xc0]);
    assert_eq!(keyboard::Report::parse(&composite, 9), Some(k));
    composite[descriptor.len() + 7] = 3;
    assert!(keyboard::Report::parse(&composite, 9).is_none());
}

#[test]
fn report_keyboard_bitmap_validates_the_usage_range_and_full_packet() {
    let descriptor = [
        5, 1, 9, 6, 0xa1, 1, 0x85, 3, 5, 7, 0x19, 224, 0x29, 231, 0x15, 0, 0x25, 1, 0x75, 1, 0x95,
        8, 0x81, 2, 0x19, 0, 0x29, 111, 0x95, 112, 0x81, 2, 0xc0,
    ];
    let k = keyboard::Report::parse(&descriptor, 16).unwrap();
    assert!(k.is_bitmap());
    assert_eq!(k.input(&[3; 16]), Some(&[3; 15][..]));
    assert_eq!(k.input(&[3; 15]), None);
    assert_eq!(k.input(&[4; 16]), None);
    assert!(keyboard::Report::parse(&descriptor, 15).is_none());
    for (offset, value) in [(25, 1), (27, 113), (29, 0), (29, 111), (31, 0)] {
        let mut bad = descriptor;
        bad[offset] = value;
        assert!(keyboard::Report::parse(&bad, 16).is_none());
    }
    let mut overlap = descriptor;
    overlap[27] = 231;
    overlap[29] = 232;
    assert!(keyboard::Report::parse(&overlap, 32).is_none());
}

#[test]
fn report_keyboard_bitmap_disconnect_releases_only_its_own_keys() {
    let mut held = held::Held([0; 256]);
    let (mut a, mut b) = (held::Keyboard::default(), held::Keyboard::default());
    let mut events = Vec::new();
    held.update_bitmap(&mut a, &[2, 0xf0, 0xff], |k, d| events.push((k, d)));
    assert_eq!(events[0], (225, true));
    assert_eq!(events[1..], (4..16).map(|k| (k, true)).collect::<Vec<_>>());
    held.update(&mut b, &[2, 0, 4, 0, 0, 0, 0, 0], |_, _| panic!());
    held.update_bitmap(&mut a, &[2, 0xf0, 0xff], |_, _| panic!());
    held.update_bitmap(&mut a, &[0, 1, 0], |_, _| panic!());
    events.clear();
    held.update(&mut a, &[0; 8], |k, d| events.push((k, d)));
    assert_eq!(events, (5..16).map(|k| (k, false)).collect::<Vec<_>>());
    events.clear();
    held.update(&mut b, &[0; 8], |k, d| events.push((k, d)));
    assert_eq!(events, [(225, false), (4, false)]);
    assert_eq!(held.0, [0; 256]);
}

#[path = "../../drivers/usb/cdc_acm/rx.rs"]
mod serial_rx;

#[test]
fn acm_buffers_four_full_packets_and_resumes_after_partial_reads() {
    let mut ring = serial_rx::RxRingBuffer::new();
    for byte in 0..4 {
        assert!(ring.ready(1024));
        ring.complete(&[byte; 1024], Ok(1024));
    }
    assert!(!ring.ready(1));
    let mut out = [0; 4096];
    assert_eq!(ring.read_into(&mut out[..1023]), 1023);
    assert!(!ring.ready(1024));
    assert_eq!(ring.read_into(&mut out[..1]), 1);
    assert!(ring.ready(1024));
    ring.complete(&[4; 1024], Ok(1024));
    assert_eq!(ring.read_into(&mut out), 4096);
    for (i, chunk) in out.chunks_exact(1024).enumerate() {
        assert!(chunk.iter().all(|&b| b == i as u8 + 1));
    }
}

#[test]
fn acm_short_failed_and_invalid_transfers_do_not_expose_old_bytes() {
    let mut ring = serial_rx::RxRingBuffer::new();
    assert!(!ring.ready(0) && !ring.ready(1025));
    for status in [Err("stall"), Ok(0), Ok(65), Ok(usize::MAX), Ok(3)] {
        ring.complete(&[42; 64], status);
    }
    let mut out = [1; 8];
    assert_eq!(ring.read_into(&mut out), 3);
    assert_eq!(out, [42, 42, 42, 1, 1, 1, 1, 1]);
    assert_eq!(ring.read_into(&mut out), 0);
}

#[test]
fn acm_xhci_keeps_packet_alignment_and_serial_throughput() {
    for size in [8, 16, 32, 64, 512, 1024] {
        let bytes = serial_rx::transfer_size(size, true).unwrap();
        assert_eq!(bytes % size, 0);
        assert!(bytes * 100 >= 115200 / 10 && bytes <= 1024);
        assert_eq!(serial_rx::transfer_size(size, false), Some(size));
    }
    assert_eq!(serial_rx::transfer_size(0, true), None);
    assert_eq!(serial_rx::transfer_size(1025, true), None);
}

#[test]
fn acm_wraps_a_short_completion_across_the_end_of_the_ring() {
    let mut ring = serial_rx::RxRingBuffer::new();
    for _ in 0..4 {
        ring.complete(&[7; 1024], Ok(1023));
    }
    let mut out = [0; 4096];
    assert_eq!(ring.read_into(&mut out[..4091]), 4091);
    ring.complete(b"abcdefghi", Ok(7));
    assert_eq!(ring.read_into(&mut out), 8);
    assert_eq!(&out[..8], b"\x07abcdefg");
}

#[path = "../../drivers/usb/hid/consumer.rs"]
mod consumer;

fn volume(keys: &mut consumer::Report, data: &[u8]) -> Vec<u8> {
    let mut seen = Vec::new();
    keys.input(data, |code| seen.push(code));
    seen
}
#[test]
fn volume_keys_from_a_list_and_from_bits() {
    // Report 2: one usage of 16 bits. Behind a system control in report 1.
    let list = [
        5, 1, 9, 0x80, 0xa1, 1, 0x85, 1, 0x19, 0x81, 0x29, 0x83, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 3,
        0x81, 2, 0x95, 5, 0x81, 1, 0xc0, 5, 12, 9, 1, 0xa1, 1, 0x85, 2, 0x19, 0, 0x2a, 0x3c, 2,
        0x15, 0, 0x26, 0x3c, 2, 0x95, 1, 0x75, 16, 0x81, 0, 0xc0,
    ];
    let mut keys = consumer::Report::parse(&list).unwrap();
    assert_eq!(volume(&mut keys, &[2, 0xe9, 0]), [0x30]);
    assert!(volume(&mut keys, &[2, 0xe9, 0]).is_empty());
    assert_eq!(volume(&mut keys, &[2, 0xea, 0]), [0xb0, 0x2e]);
    assert!(volume(&mut keys, &[1, 7]).is_empty() && volume(&mut keys, &[2, 0]).is_empty());
    assert_eq!(volume(&mut keys, &[2, 0, 0]), [0xae]);
    // Without a report number: play, next, mute, louder, quieter
    let bits = [
        5, 12, 9, 1, 0xa1, 1, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 5, 9, 0xcd, 9, 0xb5, 9, 0xe2, 9,
        0xe9, 9, 0xea, 0x81, 2, 0x95, 3, 0x81, 1, 0xc0,
    ];
    let mut keys = consumer::Report::parse(&bits).unwrap();
    assert!(volume(&mut keys, &[3]).is_empty());
    assert_eq!(volume(&mut keys, &[0x0c]), [0x30, 0x20]);
    let mut seen = Vec::new();
    keys.release(|code| seen.push(code));
    assert_eq!(seen, [0xb0, 0xa0]);
    for end in 0..list.len() {
        let _ = consumer::Report::parse(&list[..end]);
    }
    assert!(consumer::Report::parse(&list[..27]).is_none());
}
