// SPDX-License-Identifier: MIT
//! Host model of the local i915 request. No PCI access or module loading.
#[path = "../../drivers/gpu/intel/module_trial.rs"]
mod trial;
use trial::{allowed, candidate, take, Card, Request};

const CARD: Card = Card {
    at: [0, 2, 0],
    revision: 1,
    ids: [0x8086, 0x9b41, 0x8086, 0x1234],
};
const REQUEST: Request = Request {
    card: CARD,
    number: 42,
    module: [7; 32],
};

#[test]
fn single_display_function_only() {
    assert_eq!(candidate([Some(CARD)].into_iter()), Some(CARD));
    assert_eq!(candidate([].into_iter()), None);
    for other in [Some(CARD), None] {
        assert_eq!(candidate([Some(CARD), other].into_iter()), None);
        assert_eq!(candidate([other, Some(CARD)].into_iter()), None);
    }
    for (vendor, id, function) in [
        (0x1002, 0x9b41, 0),
        (0x8086, 0x191b, 0),
        (0x8086, 0x9b41, 1),
    ] {
        let mut card = CARD;
        card.ids[..2].copy_from_slice(&[vendor, id]);
        card.at[2] = function;
        assert_eq!(candidate([Some(card)].into_iter()), None);
    }
}

#[test]
fn consume_before_checking_and_never_repeat() {
    let mut pending = REQUEST.record().to_vec();
    let result = take(
        &pending.clone(),
        || {
            pending.clear();
            true
        },
        true,
        || Some(CARD),
        || Some((99, REQUEST.module)),
    );
    assert_eq!(result, Some((CARD, 99)));
    assert_eq!(
        take::<()>(&pending, || panic!(), true, || panic!(), || panic!()),
        None
    );
    assert_eq!(
        take::<()>(&REQUEST.record(), || false, true, || panic!(), || panic!()),
        None
    );
}

#[test]
fn menu_and_visit_always_win() {
    assert!(allowed("verbose res=1024x768", false));
    for args in [
        "gpu=i915",
        "gpu=off",
        "gpu=pointer",
        "gpu=intel2d",
        "gpu=amdgpu",
        "gpu=nvidia-open",
        "gpu=",
        "gpu=other",
        "gpu=i915 gpu=off",
        "gpu=off gpu=i915",
        "setup",
        "nogui",
        "nodrivers",
        "gpu=i915 gpu=amdgpu",
        "gpu=amdgpu gpu=i915",
        "",
    ] {
        let mut cleared = false;
        let result = take::<()>(
            &REQUEST.record(),
            || {
                cleared = true;
                true
            },
            allowed(args, args.is_empty()),
            || panic!(),
            || panic!(),
        );
        assert_eq!(result, None);
        assert!(cleared);
    }
}

#[test]
fn identity_module_and_storage_changes() {
    let bytes = REQUEST.record();
    assert_eq!(Request::parse(&bytes), Some(REQUEST));
    for length in 1..bytes.len() {
        let mut cleared = false;
        assert_eq!(
            take::<()>(
                &bytes[..length],
                || {
                    cleared = true;
                    true
                },
                true,
                || panic!(),
                || panic!()
            ),
            None
        );
        assert!(cleared);
    }
    assert!(Request::parse(&[0; 57]).is_none());
    for i in (0..16).chain(24..56) {
        let mut changed = bytes;
        changed[i] ^= 1;
        assert_eq!(
            take(
                &changed,
                || true,
                true,
                || Some(CARD),
                || Some(((), REQUEST.module))
            ),
            None
        );
    }
    assert_eq!(
        take::<()>(&bytes, || true, true, || None, || panic!()),
        None
    );
    assert_eq!(
        take::<()>(&bytes, || true, true, || Some(CARD), || None),
        None
    );
}

#[test]
fn cancellation_is_for_one_request_even_after_removal() {
    assert!(REQUEST.can_cancel(CARD.at, 42));
    assert!(!REQUEST.can_cancel([1, 2, 0], 42));
    assert!(!REQUEST.can_cancel(CARD.at, 43));
    let replacement = Request {
        number: 43,
        ..REQUEST
    };
    assert!(!replacement.can_cancel(CARD.at, 42));
    assert!(Request::parse(
        &Request {
            number: 0,
            ..REQUEST
        }
        .record()
    )
    .is_none());
}
