// Host-only instrumentation. Independent of the production allocator.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use wpa_core::{
    Association, Disposition, EntropyError, Error, MAX_EAPOL_LEN, Mode, Pmk, RX_CAPACITY, Status,
    Submission, Supplicant,
};

mod common;
use common::{AP, STA, fixture, raw_pmk, roam_ap, vector};

#[derive(Clone, Copy, Default)]
struct Counts {
    enabled: bool,
    deny: bool,
    allocated: usize,
    freed: usize,
}

thread_local! {
    static STATS: Cell<Counts> = const { Cell::new(Counts {
        enabled: false, deny: false, allocated: 0, freed: 0
    }) };
}

struct CountingAllocator;

// SAFETY: each successful allocation and its matching deallocation go to
// System with the same unmodified layout. The test counters use no heap.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let deny = STATS.with(|cell| {
            let mut c = cell.get();
            if c.enabled {
                c.allocated += layout.size();
                cell.set(c);
            }
            c.deny
        });
        if deny {
            return std::ptr::null_mut();
        }
        // SAFETY: forwarded directly from GlobalAlloc.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        STATS.with(|cell| {
            let mut c = cell.get();
            if c.enabled {
                c.freed += layout.size();
                cell.set(c);
            }
        });
        // SAFETY: ptr was returned by System with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn reservation_failure_is_recoverable() {
    STATS.set(Counts {
        enabled: true,
        deny: true,
        ..Counts::default()
    });
    let failed = Supplicant::new(|_: &mut [u8; 32]| Err(EntropyError));
    STATS.set(Counts::default());
    assert!(matches!(failed, Err(Error::Allocation)));
    let recovered = Supplicant::new(|_: &mut [u8; 32]| Err(EntropyError)).unwrap();
    assert_eq!(recovered.status(), Status::Idle);
    assert!(!recovered.ready());
}

#[test]
fn deriving_credentials_needs_no_heap() {
    STATS.set(Counts {
        enabled: true,
        ..Counts::default()
    });
    let pmk = Pmk::derive(b"password", b"IEEE").unwrap();
    let polled = Pmk::derive_while(b"password", b"IEEE", || true).unwrap();
    let first = pmk.for_ssid(b"IEEE").unwrap();
    let second = polled.for_ssid(b"IEEE").unwrap();
    drop((pmk, polled, first, second));
    let counts = STATS.replace(Counts::default());
    assert_eq!(counts.allocated, 0);
    assert_eq!(counts.freed, 0);
}

#[test]
fn session_footprint_for_all_modes() {
    for mode in common::psk_modes() {
        measure_session(mode);
    }
}

fn measure_session(mode: Mode) {
    // Decode the test inputs before counting allocations in the core.
    let mut nonce: [u8; 32] = vector("snonce").try_into().unwrap();
    let source = |out: &mut [u8; 32]| {
        *out = nonce;
        nonce[0] ^= 1;
        Ok(())
    };
    let ie = fixture(mode, "ie");
    let m1 = fixture(mode, "m1");
    let m3 = fixture(mode, "m3");
    let initial_group = matches!(mode, Mode::Wpa1(_)).then(|| fixture(mode, "group"));
    let rekey = fixture(mode, "rekey");
    let bssid = roam_ap();
    let target_ie = fixture(mode, "roam_ie");
    let target_rsnxe = matches!(mode, Mode::Wpa2(_)).then(|| vector("roam_rsnxe"));
    let target_m1 = fixture(mode, "roam_m1");
    let target_m3 = fixture(mode, "roam_m3");
    let target_group = initial_group.as_ref().map(|_| fixture(mode, "roam_group"));
    let target_rekey = fixture(mode, "roam_rekey");
    let pmk = raw_pmk();

    STATS.set(Counts {
        enabled: true,
        ..Counts::default()
    });
    let mut core = Supplicant::new(source).unwrap();
    let reserved = STATS.get().allocated;
    let inline = std::mem::size_of_val(&core);
    let key = || pmk.for_ssid(b"profile").unwrap();
    let config = Association::new(mode, STA, AP, key(), &ie, None).unwrap();
    let id = core.start(config, 0).unwrap();
    assert_eq!(core.receive(id, &m1, 0), Ok(Disposition::Accepted));
    assert_eq!(core.receive(id, &m3, 0), Ok(Disposition::Queued));
    if let Some(group) = &initial_group {
        assert_eq!(core.receive(id, group, 0), Ok(Disposition::Queued));
    }
    assert_eq!(core.receive(id, &rekey, 0), Ok(Disposition::Queued));
    let mut actions = 0;
    while let Some((token, _)) = core.pending() {
        core.confirm(token, Submission::Submitted, 1).unwrap();
        actions += 1;
    }
    assert!(core.ready());
    assert_eq!(
        actions,
        6 + usize::from(initial_group.is_some()) + 2 * usize::from(mode.requires_pmf())
    );

    let target =
        Association::new(mode, STA, bssid, key(), &target_ie, target_rsnxe.as_deref()).unwrap();
    let next = core.begin_roam(id, target, 2).unwrap();
    assert_eq!(core.receive(next, &target_m1, 2), Ok(Disposition::Queued));
    assert_eq!(core.receive(next, &target_m3, 2), Ok(Disposition::Queued));
    if let Some(group) = target_group.as_ref() {
        assert_eq!(core.receive(next, group, 2), Ok(Disposition::Queued));
    }
    assert_eq!(
        core.receive(next, &target_rekey, 2),
        Ok(Disposition::Queued)
    );
    assert!(core.pending().is_none());
    core.confirm_roam(next, bssid, 3).unwrap();
    let mut target_actions = 0;
    while let Some((token, _)) = core.pending() {
        core.confirm(token, Submission::Submitted, 4).unwrap();
        target_actions += 1;
    }
    assert!(core.ready());
    assert_eq!(target_actions, actions);
    core.cancel(next).unwrap();
    drop(core);
    drop(pmk);
    let counts = STATS.replace(Counts::default());
    assert!(reserved >= RX_CAPACITY * MAX_EAPOL_LEN);
    assert_eq!(counts.allocated, reserved);
    assert_eq!(counts.freed, reserved);
    println!(
        "{mode:?} with test nonce source {inline} bytes inline, {reserved} bytes reserved on heap, no event allocations"
    );
}

#[cfg(any(feature = "wpa3", feature = "owe"))]
fn finish_protected_exchange(
    core: &mut Supplicant<impl wpa_core::NonceSource>,
    id: wpa_core::AssociationId,
    m3: &[u8],
    rekey: &[u8],
    now: u64,
) {
    assert_eq!(core.receive(id, m3, now), Ok(Disposition::Queued));
    assert_eq!(core.receive(id, rekey, now), Ok(Disposition::Queued));
    let mut actions = 0;
    while let Some((token, _)) = core.pending() {
        core.confirm(token, Submission::Submitted, now + 1).unwrap();
        actions += 1;
    }
    assert_eq!(actions, 8);
    assert!(core.ready());
}

#[cfg(feature = "wpa3")]
#[test]
fn driver_sae_connection_and_roam_need_no_event_allocations() {
    use wpa_core::{DriverSae, PmksaCaching, PweMethod};

    for method in [PweMethod::Loop, PweMethod::Direct] {
        let mode = Mode::Wpa3(method);
        let xe = (method == PweMethod::Direct).then_some([244, 1, 0x20].as_slice());
        let ssid = fixture(mode, "ssid");
        let bssid = roam_ap();
        let [ie, m1, m3, rekey, station] =
            ["ie", "m1", "m3", "rekey", "cached_station"].map(|name| fixture(mode, name));
        let [other_ie, other_m1, other_m3, other_rekey, other_station] = [
            "roam_ie",
            "roam_m1",
            "roam_m3",
            "roam_rekey",
            "roam_cached_station",
        ]
        .map(|name| fixture(mode, name));
        let [pmk, other_pmk] =
            ["pmk", "roam_pmk"].map(|name| fixture(mode, name).try_into().unwrap());
        let [pmkid, other_pmkid] =
            ["pmkid", "roam_pmkid"].map(|name| fixture(mode, name).try_into().unwrap());
        let mut nonce: [u8; 32] = vector("snonce").try_into().unwrap();
        let mut core = Supplicant::new(|out: &mut [u8; 32]| {
            *out = nonce;
            nonce[0] ^= 1;
            Ok(())
        })
        .unwrap();

        STATS.set(Counts {
            enabled: true,
            ..Counts::default()
        });
        let request = |peer, ie: &[u8]| {
            DriverSae::new(STA, peer, &ssid, ie, xe, PmksaCaching::Enabled).unwrap()
        };
        let first = request(AP, &ie).on_pmk_available(&pmk, &pmkid);
        assert_eq!(first.station_ies(), station);
        let id = core.start(first, 0).unwrap();
        assert_eq!(core.receive(id, &m1, 0), Ok(Disposition::Accepted));
        finish_protected_exchange(&mut core, id, &m3, &rekey, 0);
        let next = core
            .begin_driver_sae_roam(id, request(bssid, &other_ie), 2)
            .unwrap();
        let ies = core
            .on_pmk_available(next, &other_pmk, &other_pmkid, 3)
            .unwrap();
        assert_eq!(ies, other_station);
        assert_eq!(core.receive(next, &other_m1, 3), Ok(Disposition::Queued));
        core.confirm_roam(next, bssid, 4).unwrap();
        finish_protected_exchange(&mut core, next, &other_m3, &other_rekey, 4);
        core.cancel(next).unwrap();
        let counts = STATS.replace(Counts::default());
        assert_eq!(counts.allocated, 0);
        assert_eq!(counts.freed, 0);
    }
}

#[cfg(feature = "wpa3")]
#[test]
fn sae_through_protected_rekey_needs_no_event_allocations() {
    use wpa_core::{AuthFrameRx, PweMethod, Sae, SaeStatus};

    for method in [PweMethod::Loop, PweMethod::Direct] {
        let mode = Mode::Wpa3(method);
        let [
            ssid,
            password,
            ie,
            rand,
            mask,
            commit,
            confirm,
            m1,
            m3,
            rekey,
        ] = [
            "ssid",
            "password",
            "ie",
            "sta_rand",
            "sta_mask",
            "ap_commit",
            "ap_confirm",
            "m1",
            "m3",
            "rekey",
        ]
        .map(|name| fixture(mode, name));
        let (xe, status_code) = match method {
            PweMethod::Loop => (None, 0),
            PweMethod::Direct => (Some([244, 1, 0x20].as_slice()), 126),
        };
        let mut draws = [&rand, &mask].into_iter();
        let nonce = vector("snonce");
        let mut core = Supplicant::new(|out: &mut [u8; 32]| {
            out.copy_from_slice(&nonce);
            Ok(())
        })
        .unwrap();

        STATS.set(Counts {
            enabled: true,
            ..Counts::default()
        });
        let mut sae = Sae::new(
            STA,
            AP,
            &ssid,
            &password,
            &ie,
            xe,
            &mut |out: &mut [u8; 32]| {
                out.copy_from_slice(draws.next().ok_or(EntropyError)?);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(sae.initiate_sae().frames().len(), 1);
        let reply = sae.handle_frame(
            AP,
            AuthFrameRx {
                seq: 1,
                status_code,
                body: &commit,
            },
        );
        assert_eq!(reply.frames().len(), 1);
        let success = sae.handle_frame(
            AP,
            AuthFrameRx {
                seq: 2,
                status_code: 0,
                body: &confirm,
            },
        );
        assert_eq!(success.status, SaeStatus::Accepted);
        let id = core.start(sae.take_association().unwrap(), 0).unwrap();
        drop(sae);
        assert_eq!(core.receive(id, &m1, 0), Ok(Disposition::Accepted));
        finish_protected_exchange(&mut core, id, &m3, &rekey, 0);
        core.cancel(id).unwrap();
        let counts = STATS.replace(Counts::default());
        assert_eq!(counts.allocated, 0);
        assert_eq!(counts.freed, 0);
    }
}

#[cfg(feature = "owe")]
#[test]
fn owe_connection_and_roam_need_no_event_allocations() {
    use wpa_core::Owe;
    let target = roam_ap();
    let trace = |name: &str| {
        ["ie", "private", "request", "response", "m1", "m3", "rekey"]
            .map(|field| vector(&format!("{name}_{field}")))
    };
    let first = trace("owe");
    let next = trace("owe_roam");
    let mut nonce: [u8; 32] = vector("snonce").try_into().unwrap();
    let mut core = Supplicant::new(|out: &mut [u8; 32]| {
        *out = nonce;
        nonce[0] ^= 1;
        Ok(())
    })
    .unwrap();

    STATS.set(Counts {
        enabled: true,
        ..Counts::default()
    });
    let mut previous = None;
    for (peer, [ie, private, request, response, m1, m3, rekey], now) in
        [(AP, &first, 0), (target, &next, 2)]
    {
        let mut source = |out: &mut [u8; 32]| {
            out.copy_from_slice(private);
            Ok(())
        };
        let owe = Owe::new(STA, peer, b"Enhanced\0Open", ie, None, &mut source).unwrap();
        assert_eq!(owe.association_ies().as_slice(), request);
        let id = if let Some(old) = previous {
            let id = core.begin_owe_roam(old, owe, now).unwrap();
            core.confirm_owe_roam(id, peer, response, now).unwrap();
            id
        } else {
            let association = owe.on_association_response(peer, response).unwrap();
            core.start(association, now).unwrap()
        };
        assert_eq!(core.receive(id, m1, now), Ok(Disposition::Accepted));
        finish_protected_exchange(&mut core, id, m3, rekey, now);
        previous = Some(id);
    }
    core.cancel(previous.unwrap()).unwrap();
    let counts = STATS.replace(Counts::default());
    assert_eq!(counts.allocated, 0);
    assert_eq!(counts.freed, 0);
}
