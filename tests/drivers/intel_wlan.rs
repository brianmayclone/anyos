//! Offline PCI configuration, identity and transport preflight. No hardware I/O.
extern crate alloc;
extern crate self as libwifi;
// Same rule as libs/libwifi/src/lib.rs, compared by a test below.
pub fn client_channel(channel: u8) -> bool {
    matches!(channel, 1..=13 | 36 | 40 | 44 | 48 | 149 | 153 | 157 | 161 | 165)
}
#[test]
fn channel_rule_matches_the_library() {
    let library = include_str!("../../libs/libwifi/src/lib.rs");
    assert!(library.contains("matches!(channel, 1..=13 | 36 | 40 | 44 | 48 | 149 | 153 | 157 | 161 | 165)"));
}
pub const SCAN_LIMIT: usize = 128;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.try_lock().unwrap()
            }
        }
    }
}
mod arch {
    pub mod hal {
        use std::sync::atomic::{AtomicU32, Ordering};
        pub static TICKS: AtomicU32 = AtomicU32::new(0);
        pub fn timer_current_ticks() -> u32 {
            TICKS.load(Ordering::Relaxed)
        }
        pub fn timer_frequency_hz() -> u64 {
            1000
        }
    }
}
#[path = "../../libs/libwifi/src/security.rs"]
mod security;
#[allow(dead_code)]
#[path = "../../kernel/src/net/wifi.rs"]
mod wifi;
pub use security::{Beacon, WifiSecurity};
#[path = "../../libs/libwifi/src/iwl_firmware.rs"]
pub mod iwl_firmware;
#[path = "../../kernel/src/crypto/sha256.rs"]
pub mod sha256;
pub mod crypto {
    pub use crate::sha256;
}
#[path = "../../drivers/network/iwl_wifi/preflight.rs"]
mod preflight;
use preflight::{candidate, identify, verify, Family};

fn config(id: u16) -> [u32; 64] {
    let mut pci = [0; 64];
    pci[0] = u32::from(id) << 16 | 0x8086;
    pci[1] = (1 << 20) | 2;
    pci[2] = 0x0280001a;
    pci[4] = 0xc0400004;
    pci[5] = 0x11;
    pci[11] = 0x00848086;
    pci[13] = 0xc0;
    pci[0xc0 / 4] = 0x4005;
    pci[0x40 / 4] = 0x0001;
    pci
}

#[test]
fn pci_and_radio_pair_must_match() {
    for (device, rev, rf, family) in [
        (0x2723, 0x340, 0x10a100, Family::Ax200),
        (0x2725, 0x420, 0x10d000, Family::Ax210),
        (0x51f0, 0x370, 0x10d000, Family::Ax211),
        (0x7af0, 0x371, 0x10d100, Family::Ax211),
        (0x2526, 0x324, 0x105100, Family::Ac9260),
    ] {
        let c = config(device);
        let id = candidate(device, |at| c[at as usize / 4]).unwrap();
        assert_eq!(id.base, 0x11_c040_0000);
        assert_eq!(id.revision, 0x1a);
        let mut offsets = Vec::new();
        assert_eq!(
            identify(id, |offset| {
                offsets.push(offset);
                match offset {
                    0x28 => rev,
                    0x9c => rf,
                    _ => panic!(),
                }
            }),
            Ok(family)
        );
        assert_eq!(offsets, [0x28, 0x9c, 0x28, 0x9c]);
        assert!(identify(id, |at| if at == 0x28 { rev } else { rf ^ 0x1000 }).is_err());
        assert!(identify(id, |_| u32::MAX).is_err());
        let mut seq = [rev, rf, rev, 0].into_iter();
        assert!(identify(id, |_| seq.next().unwrap()).is_err());
    }
}

#[test]
fn reject_powered_down_ambiguous_or_malformed_pci() {
    assert!(candidate(0x272b, |_| panic!("must not read")).is_err());
    for (offset, invalid) in [
        (0, 0x27238086),
        (4, 1 << 20),
        (4, 2),
        (8, 0x02000000),
        (12, 0x10000),
        (16, 0),
        (16, 0x80000001),
        (16, 0xfffffff4),
        (20, 0xffffffff),
        (0x2c, 0x15518086),
        (0x34, 0x11),
        (0x34, 0),
        (0x40, 0xc001),
        (0x40, 0x05),
        (0x44, 1),
        (0x44, 2),
        (0x44, 3),
        (0xc0, 0x4101),
    ] {
        let mut c = config(0x2526);
        c[offset / 4] = invalid;
        assert!(
            candidate(0x2526, |a| c[a as usize / 4]).is_err(),
            "at {offset:x}, got {invalid:x}"
        );
    }
}

#[test]
fn pinned_images_and_paging_layout() {
    for (family, cpu, paging, css) in [
        (Family::Ax200, [14, 15], 0x8f000, 1656),
        (Family::Ax210, [15, 16], 720896, 1656),
        (Family::Ax211, [15, 16], 749568, 1656),
        (Family::Ac9260, [4, 4], 0x3b000, 664),
    ] {
        let (file, api) = family.file();
        let mut bytes = std::fs::read(format!("sysroot/System/Drivers/wifi/{file}")).unwrap();
        let plan = verify(family, &bytes).unwrap();
        assert_eq!(plan.image.api, api);
        assert_eq!(plan.image.cpu_sections, cpu);
        assert!(plan.cpu_bytes.iter().all(|n| *n > 0));
        assert_eq!(plan.paging_bytes, paging);
        assert_eq!(plan.paging_css_bytes, css);
        let other = if family == Family::Ax200 {
            Family::Ac9260
        } else {
            Family::Ax200
        };
        assert!(verify(other, &bytes).is_err());
        // Corrupt the descriptive header string without changing TLV structure.
        bytes[8] ^= 0x40;
        assert!(iwl_firmware::inspect(&bytes, api).is_ok());
        assert_eq!(verify(family, &bytes).unwrap_err(), "image digest mismatch");
    }
}

#[test]
fn shared_cnvi_ids_reject_other_radios() {
    for device in [0x51f0, 0x51f1, 0x54f0, 0x7a70, 0x7af0] {
        let mut c = config(device);
        let id = candidate(device, |at| c[at as usize / 4]).unwrap();
        let radio = |rf| identify(id, |at| if at == 0x28 { 0x370 } else { rf });
        assert_eq!(radio(0x10d000), Ok(Family::Ax211));
        // The AX201 and AX203 of these chipsets
        assert_eq!(radio(0x10a100), Ok(Family::Ax201So));
        assert!(radio(0x1010a100).is_err() && radio(0x10c100).is_err() && radio(0x105100).is_err());
        // SO with GF and concurrent dual-band is AX411, even when the
        // subsystem is not one of the known Killer IDs.
        assert!(radio(0x1010d000).is_err(), "CDB accepted on {device:04x}");
        assert!(radio(0x10e000).is_err());
        c[11] = 0x16918086;
        assert!(candidate(device, |at| c[at as usize / 4]).is_err());
    }
}

#[test]
fn active_low_hardware_switch_needs_two_valid_samples() {
    for (a, b, expect) in [
        (0, 1, Some(true)),
        (1 << 27, (1 << 27) | 2, Some(false)),
        (0, 1 << 27, None),
        (u32::MAX, u32::MAX, None),
    ] {
        let mut samples = [a, b].into_iter();
        assert_eq!(
            preflight::radio_blocked(|at| {
                assert_eq!(at, 0x24);
                samples.next().unwrap()
            }),
            expect
        );
    }
}

#[test]
fn gen2_context_preserves_section_order_and_css() {
    for family in [Family::Ax200, Family::Ax210, Family::Ax211, Family::Ac9260] {
        let (file, api) = family.file();
        let data = std::fs::read(format!("sysroot/System/Drivers/wifi/{file}")).unwrap();
        let plan = verify(family, &data).unwrap();
        if family == Family::Ac9260 {
            assert!(plan.sections.is_none());
            continue;
        }
        let sections = plan.sections.unwrap();
        assert_eq!(sections.lmac.len(), plan.image.cpu_sections[0]);
        assert_eq!(sections.umac.len(), plan.image.cpu_sections[1]);
        assert_eq!(sections.paging.len(), plan.image.paging_sections);
        assert_eq!(sections.paging[0].len(), plan.paging_css_bytes);
        let mut ordered = sections
            .lmac
            .iter()
            .chain(&sections.umac)
            .chain(&sections.paging);
        let mut seen = 0;
        iwl_firmware::inspect_sections(&data, api, |_, _, bytes| {
            assert!(std::ptr::eq(*ordered.next().unwrap(), bytes));
            seen += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, sections.count());
        assert!(ordered.next().is_none());
    }
}

#[test]
fn pm_status_cannot_double_as_a_capability_header() {
    // Following the PM capability into its own control/status register
    // must not turn a zero status word into a valid end of list.
    for (first, pm, status) in [(0x40, 0x4401, 0), (0x44, 1, 0x4004)] {
        let mut c = config(0x2725);
        c[0x34 / 4] = first;
        c[0x40 / 4] = pm;
        c[0x44 / 4] = status;
        assert!(candidate(0x2725, |at| c[at as usize / 4]).is_err());
    }
}

#[test]
fn a_different_board_cannot_reuse_the_cached_radio() {
    let mut pci = config(0x2725);
    let initial = candidate(0x2725, |at| pci[at as usize / 4]).unwrap();
    pci[11] ^= 1 << 16;
    let replacement = candidate(0x2725, |at| pci[at as usize / 4]).unwrap();
    assert_ne!(initial, replacement);
}

#[path = "../../drivers/network/iwl_wifi/staging.rs"]
mod staging;

struct Run<'a> {
    base: u64,
    data: Vec<u8>,
    live: &'a std::cell::Cell<usize>,
}

impl staging::Block for Run<'_> {
    fn address(&self) -> u64 {
        self.base
    }
    fn bytes(&mut self) -> &mut [u8] {
        &mut self.data
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        self.live.set(self.live.get() - 1);
    }
}

#[test]
fn staged_gen2_blocks_follow_hardware_order_and_release_on_every_failure() {
    for family in [Family::Ax200, Family::Ax210, Family::Ax211] {
        let data =
            std::fs::read(format!("sysroot/System/Drivers/wifi/{}", family.file().0)).unwrap();
        let sections = verify(family, &data).unwrap().sections.unwrap();
        let live = std::cell::Cell::new(0);
        for fail_at in 0..=sections.count() {
            let result = staging::stage(&sections, |pages| {
                let index = live.get();
                if index == fail_at {
                    return None;
                }
                live.set(index + 1);
                Some(Run {
                    base: 0x1_0000_0000 + index as u64 * 32768,
                    data: vec![0x5a; pages * 4096],
                    live: &live,
                })
            });
            if fail_at != sections.count() {
                assert!(result.is_err());
            } else {
                let staged = result.unwrap();
                assert_eq!(staged.map.len(), 3 * 64 * 8);
                let mut blocks = staged.blocks.iter();
                let mut slots = staged.map.chunks_exact(8);
                for group in [&sections.umac, &sections.lmac, &sections.paging] {
                    for &src in group {
                        let run = blocks.next().unwrap();
                        assert_eq!(slots.next().unwrap(), run.base.to_le_bytes());
                        assert_eq!(&run.data[..src.len()], src);
                        assert!(run.data[src.len()..].iter().all(|&b| b == 0));
                    }
                    for _ in group.len()..64 {
                        assert_eq!(slots.next().unwrap(), [0; 8]);
                    }
                }
                assert!(blocks.next().is_none());
            }
            assert_eq!(live.get(), 0);
        }
    }
}

#[test]
fn invalid_or_overlapping_mappings_are_rolled_back() {
    let sections = preflight::Sections {
        umac: vec![&[1; 8192]],
        lmac: vec![&[2; 128]],
        paging: vec![&[3; 128]],
    };
    for second in [0, 0x1234, 0x2000, u64::MAX - 4095] {
        let live = std::cell::Cell::new(0);
        assert!(staging::stage(&sections, |pages| {
            let base = if live.get() == 0 { 0x1000 } else { second };
            live.set(live.get() + 1);
            Some(Run {
                base,
                data: vec![0; pages * 4096],
                live: &live,
            })
        })
        .is_err());
        assert_eq!(live.get(), 0);
    }
}

#[path = "../../drivers/network/iwl_wifi/ax200.rs"]
mod ax200;

#[path = "../../drivers/network/iwl_wifi/gen3.rs"]
mod gen3;

#[test]
fn comet_lake_integrated_mac_needs_both_board_and_radio_identity() {
    let mut pci = config(0x02f0);
    for board in [
        0x0070, 0x0074, 0x6074, 0x0078, 0x007c, 0x0310, 0x2074, 0x4070,
    ] {
        pci[11] = (board << 16) | 0x8086;
        let id = candidate(0x02f0, |a| pci[a as usize / 4]).unwrap();
        let radio = |rev, rf| {
            identify(id, |a| match a {
                0x28 => rev,
                0x9c => rf,
                _ => panic!("read outside identity registers"),
            })
        };
        assert_eq!(radio(0x351, 0x10a100), Ok(Family::Ax201));
        for (rev, rf) in [
            (0x331, 0x10a100),
            (0x332, 0x10a100),
            (0x340, 0x10a100),
            (0x350, 0x10a100),
            (0x351, 0x10c100),
            (0x351, 0x105100),
            (0x351, 0x1010a100),
            (0x351, 0),
        ] {
            assert!(radio(rev, rf).is_err());
        }
    }
    for subsystem in [0x007417aa, 0x165117aa, 0x00741a56, 0x15521a56, 0x00848086, 0x00008086] {
        pci[11] = subsystem;
        assert!(candidate(0x02f0, |a| pci[a as usize / 4]).is_err());
    }
}

#[test]
fn qu_step_selects_image_and_chipset_selects_timing() {
    for (device, soc) in [
        (0x34f0, [12, 1820]),
        (0x3df0, [12, 1820]),
        (0x4df0, [12, 1820]),
        (0x43f0, [10, 12000]),
        (0xa0f0, [10, 12000]),
    ] {
        assert_eq!(preflight::soc(device), soc);
        let mut pci = config(device);
        pci[11] = 0x00748086;
        let id = candidate(device, |a| pci[a as usize / 4]).unwrap();
        assert!(id.station());
        for (rev, rf, expected) in [
            (0x331, 0x10a100, Some(Family::Ax201QuB)),
            (0x332, 0x10a100, Some(Family::Ax201QuC)),
            (0x351, 0x10a100, Some(Family::Ax201)),
            (0x330, 0x10a100, None),
            (0x340, 0x10a100, None),
            (0x331, 0x105100, None),
            (0x331, 0x10c100, None),
            (0x331, 0x1010a100, None),
        ] {
            let found = identify(id, |a| if a == 0x28 { rev } else { rf }).ok();
            assert_eq!(found, expected, "{device:x} {rev:x} {rf:x}");
        }
        for (board, allowed) in [
            (0x0310, !matches!(device, 0x43f0 | 0xa0f0)),
            (0x6074, matches!(device, 0x4df0 | 0xa0f0)),
            (0x0a10, device == 0xa0f0),
            (0x0030, true),
            (0x2030, true),
            (0x1030, false),
            (0x1550, false),
        ] {
            pci[11] = board << 16 | 0x8086;
            assert_eq!(candidate(device, |a| pci[a as usize / 4]).is_ok(), allowed);
        }
    }
    // Killer boards carry one of two vendor IDs, and still need the HR2 radio.
    for device in [0x02f0, 0x06f0, 0x34f0, 0x3df0, 0x4df0, 0x43f0, 0xa0f0] {
        for subsystem in [0x16518086, 0x16528086, 0x16511a56, 0x16521a56] {
            let mut pci = config(device);
            pci[11] = subsystem;
            let id = candidate(device, |a| pci[a as usize / 4]).unwrap();
            let radio = |rf| identify(id, |a| if a == 0x28 { 0x351 } else { rf });
            assert_eq!(radio(0x10a100), Ok(Family::Ax201), "{device:x} {subsystem:x}");
            for other in [0x105100, 0x10c100, 0x1010a100] {
                assert!(radio(other).is_err(), "{device:x} {subsystem:x} {other:x}");
            }
        }
    }
    assert_eq!(preflight::soc(0x02f0), [4, 500]);
    assert_eq!(preflight::soc(0x2723), [1, 0]);
    assert_eq!(preflight::soc(0x2725), [4, 500]);
    assert_eq!(preflight::soc(0x51f0), [10, 12000]);
}

#[test]
fn boards_with_another_radio_need_exactly_that_radio() {
    let mut cases = vec![];
    for device in [0x02f0, 0x06f0] {
        cases.push((device, 0x351, Family::Ax201, Family::Ac9560));
    }
    for device in [0x34f0, 0x3df0, 0x4df0, 0x43f0, 0xa0f0] {
        cases.push((device, 0x331, Family::Ax201QuB, Family::Ac9560QuB));
        cases.push((device, 0x332, Family::Ax201QuC, Family::Ac9560QuC));
        cases.push((device, 0x351, Family::Ax201, Family::Ac9560));
    }
    for device in [0x51f0, 0x51f1, 0x54f0, 0x7a70, 0x7af0] {
        cases.push((device, 0x370, Family::Ax201So, Family::Ac9560So));
    }
    let (jf2, jf1, hr1, hr2) = (0x105100, 0x108100, 0x10c100, 0x10a100);
    for (device, rev, hr, jf) in cases {
        for (board, radio, family) in [
            (0x0034, jf2, jf), (0x4234, jf2, jf), (0x0064, jf1, jf), (0x02a4, jf1, jf),
            (0x0244, hr1, hr), (0x4244, hr1, hr),
        ] {
            let mut pci = config(device);
            pci[11] = board << 16 | 0x8086;
            let id = candidate(device, |a| pci[a as usize / 4]).unwrap();
            let found = |rev, rf| identify(id, |a| if a == 0x28 { rev } else { rf });
            assert!(id.station());
            assert_eq!(id.single_chain(), radio == hr1);
            assert_eq!(found(rev, radio), Ok(family), "{device:x} {board:x}");
            assert_eq!(family.regions(), if radio == hr1 { 8 } else { 3 });
            for other in [jf2, jf1, hr1, 0x1000_0000 | radio, 0] {
                assert!(other == radio || found(rev, other).is_err(), "{board:x} {other:x}");
            }
            // The HR2 boards of the newer chipsets are not listed one by one.
            assert_eq!(found(rev, hr2).is_ok(), hr == Family::Ax201So);
            for strange in [0x320, 0x340, 0x430] {
                assert!(found(strange, radio).is_err());
            }
            // Another vendor uses the number for something else.
            pci[11] = board << 16 | 0x17aa;
            let foreign = candidate(device, |a| pci[a as usize / 4]);
            assert!(foreign.map_or(true, |id| {
                identify(id, |a| if a == 0x28 { rev } else { radio }).is_err()
            }));
        }
    }
}

#[test]
#[ignore = "requires the staged Intel Qu-HR API 77 files in ANYOS_WIFI_DIR"]
fn qu_images_match_pins_and_never_stand_in_for_each_other() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    let all = [Family::Ax201, Family::Ax201QuB, Family::Ax201QuC, Family::Ax201So,
        Family::Ac9560, Family::Ac9560QuB, Family::Ac9560QuC, Family::Ac9560So];
    for family in all {
        let bytes = std::fs::read(dir.join(family.file().0)).unwrap();
        for other in all {
            assert_eq!(verify(other, &bytes).is_ok(), other == family);
        }
    }
}

#[test]
#[ignore = "requires the matching Intel QuZ-HR API 77 file in ANYOS_WIFI_DIR"]
fn ax201_exact_quz_hr_runtime_and_paging() {
    let family = Family::Ax201;
    let (filename, api) = family.file();
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    let mut bytes = std::fs::read(dir.join(filename)).unwrap();
    let plan = verify(family, &bytes).unwrap();
    assert_eq!(api, 77);
    assert_eq!(plan.image.cpu_sections, [14, 15]);
    assert_eq!(plan.cpu_bytes, [375752, 393020]);
    assert_eq!((plan.paging_bytes, plan.paging_css_bytes), (618496, 1656));
    assert_eq!(plan.sections.unwrap().count(), 49);
    assert!(verify(Family::Ax200, &bytes).is_err());
    bytes[8] ^= 1;
    assert_eq!(verify(family, &bytes).unwrap_err(), "image digest mismatch");
}

#[test]
fn active_loader_requires_idle_function_even_after_staging() {
    let mut pci = config(0x02f0);
    pci[11] = 0x00748086;
    let check = |c: &[u32; 64]| preflight::loader_candidate(0x02f0, |addr| c[addr as usize / 4]);
    assert!(check(&pci).is_ok());
    for (index, value) in [
        (1, pci[1] | 4),
        (48, 0x14005),
        (48, 0x80004011),
        (4, 0xc0401004),
    ] {
        let mut changed = pci;
        changed[index] = value;
        assert!(candidate(0x02f0, |addr| changed[addr as usize / 4]).is_ok());
        assert!(check(&changed).is_err());
    }
}

/// An AX201 as some firmware leaves it. Like the hardware, it only takes
/// what can be written, and clears events that are written as ones.
struct Left {
    pci: [u32; 64],
    /// Milliseconds until its last request is answered
    busy: u32,
    writes: Vec<u8>,
    /// Memory access cannot be switched off.
    stuck: bool,
    /// Reads until the device is gone, or its list runs in a circle
    lasts: std::cell::Cell<u32>,
    circle: bool,
}
impl preflight::Function for Left {
    fn read(&self, at: u8) -> u32 {
        let left = self.lasts.get();
        self.lasts.set(left.saturating_sub(1));
        if left == 0 {
            return if self.circle && at >= 0x40 { 0xc809 } else { u32::MAX };
        }
        self.pci[at as usize / 4] | if at == 0x88 && self.busy > 0 { 1 << 21 } else { 0 }
    }
    fn write(&mut self, at: u8, value: u32) {
        self.writes.push(at);
        let old = self.pci[at as usize / 4];
        let (kept, cleared) = match at {
            4 if self.stuck => (u32::MAX, 0),
            4 => (0xffff_0000, value & 0xf900_0000),
            0xd0 => (0xff8e_ffff, 0),
            0x90 => (0x3fff_ffff, 0),
            _ => panic!("write to {at:#x}"),
        };
        self.pci[at as usize / 4] = (old & kept | value & !kept) & !cleared;
    }
    fn wait(&mut self) {
        assert!(self.stuck || self.pci[1] & 4 == 0, "waits although new requests can begin");
        self.busy = self.busy.saturating_sub(1);
    }
}
fn left(command: u32, msi: bool, msix: bool, busy: u32) -> Left {
    let mut pci = config(0x02f0);
    pci[11] = 0x00748086;
    // An event that nobody has looked at yet
    pci[1] |= command | 1 << 29;
    // Power, PCI Express, MSI, MSI-X
    pci[0x34 / 4] = 0xc8;
    pci[0xc0 / 4] = 0;
    pci[0xc8 / 4] = 0xd001;
    pci[0x80 / 4] = 0x0092_9010;
    pci[0xd0 / 4] = 0x0080_8005 | u32::from(msi) << 16;
    pci[0x90 / 4] = 0x000f_0011 | u32::from(msix) << 31;
    pci[0xcc / 4] = 0;
    Left {
        pci,
        busy,
        writes: Vec::new(),
        stuck: false,
        lasts: std::cell::Cell::new(u32::MAX),
        circle: false,
    }
}

#[test]
fn what_the_firmware_left_on_is_ended() {
    let known = |f: &Left| candidate(0x02f0, |at| f.pci[at as usize / 4]).unwrap();
    let ready = |f: &Left| preflight::loader_candidate(0x02f0, |at| f.pci[at as usize / 4]);
    for (command, msi, msix, busy, writes) in [
        (0, false, true, 0, vec![0x90]),
        (0, true, false, 0, vec![0xd0]),
        (4, true, true, 30, vec![4, 0xd0, 0x90]),
        (4, false, false, 0, vec![4]),
    ] {
        let mut f = left(command, msi, msix, busy);
        assert!(ready(&f).is_err());
        let (id, events) = (known(&f), f.pci[1] >> 16);
        assert_eq!(preflight::quiet(0x02f0, id, &mut f), Ok(true));
        assert_eq!(f.writes, writes);
        assert_eq!(ready(&f), Ok(id));
        assert_eq!(f.pci[1] >> 16, events, "events are not for us to clear");
        // A second time there is nothing to do.
        assert_eq!(preflight::quiet(0x02f0, id, &mut f), Ok(false));
        assert_eq!(f.writes.len(), writes.len());
    }
    // Requests that never end, and another device
    let mut f = left(4, true, false, 1000);
    let id = known(&f);
    assert_eq!(preflight::quiet(0x02f0, id, &mut f), Err("Intel WLAN DMA busy"));
    assert_eq!(f.writes, [4], "the interrupts are left alone");
    let mut f = left(4, true, true, 0);
    f.stuck = true;
    assert_eq!(preflight::quiet(0x02f0, id, &mut f), Err("Intel WLAN DMA busy"));
    assert_eq!(f.writes, [4]);
    // It vanishes at any moment, or its list changes to a circle.
    let mut f = left(4, true, true, 0);
    assert!(preflight::quiet(0x02f0, id, &mut f).is_ok());
    let all = u32::MAX - f.lasts.get();
    for (circle, lasts) in [false, true].into_iter().flat_map(|c| (0..all).map(move |n| (c, n))) {
        let mut f = left(4, true, true, 0);
        (f.circle, f.lasts) = (circle, std::cell::Cell::new(lasts));
        assert!(preflight::quiet(0x02f0, id, &mut f).is_err(), "{lasts} of {all} reads");
    }
    // Nothing tells when the last request is answered.
    let mut f = left(4, true, false, 0);
    f.pci[0x80 / 4] = 0x9009;
    assert_eq!(preflight::quiet(0x02f0, id, &mut f), Err("Intel WLAN DMA busy"));
    assert!(f.writes.is_empty());
    let mut f = left(4, true, true, 0);
    f.pci[4] = 0xc0500004;
    assert!(preflight::quiet(0x02f0, id, &mut f).is_err());
    assert!(f.writes.is_empty());
}

#[test]
fn ax201_requires_explicit_unambiguous_scan_request() {
    for arg in [
        "",
        "ax201",
        "foo=ax201=scan",
        "ax201=scan1",
        "ax201=off ax201=scan",
        "ax201=scan ax201=scan",
    ] {
        assert!(!preflight::scan_requested(arg));
    }
    assert!(preflight::scan_requested("iso_disk\tax201=scan verbose"));
    for (device, station) in [
        (0x02f0, true),
        (0x06f0, true),
        (0x2723, true),
        (0x2725, true),
        (0x2526, false),
    ] {
        let mut pci = config(device);
        pci[11] = 0x00748086;
        let found = candidate(device, |addr| pci[addr as usize / 4]).unwrap();
        assert_eq!(found.station(), station);
    }
}

#[test]
fn ax201_client_requires_unambiguous_separate_boot_token() {
    for s in [
        "",
        "ax201",
        "test=ax201=client",
        "ax201=scan",
        "ax201=client ax201=scan",
        "ax201=client ax201=client",
        "ax201=off ax201=client",
        "ax201=client2",
    ] {
        assert!(!preflight::client_requested(s));
    }
    assert!(preflight::client_requested("iso_disk ax201=client verbose"));
    assert!(!preflight::scan_requested("ax201=client"));
}

static CANCELLED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
struct Air(std::sync::atomic::AtomicU64);
impl wifi::Radio for Air {
    fn scan(&self, id: u64) -> bool {
        self.0.store(id, std::sync::atomic::Ordering::Relaxed);
        true
    }
    fn supports(&self, _: WifiSecurity) -> bool {
        true
    }
    fn join(&self, id: u64, _: &wifi::BssInfo, _: &[u8]) -> bool {
        self.scan(id)
    }
    fn cancel(&self, id: u64) {
        assert_eq!(id, self.0.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!wifi::is_connected());
        CANCELLED.store(id, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The only test that uses the shared management state
#[test]
fn a_failed_connection_keeps_its_reason_until_the_next_attempt() {
    use wifi::Refusal;
    static AIR: Air = Air(std::sync::atomic::AtomicU64::new(0));
    const PEER: [u8; 6] = [2, 1, 1, 1, 1, 1];
    let id = || AIR.0.load(std::sync::atomic::Ordering::Relaxed);
    let join = || {
        assert!(wifi::join(b"net", WifiSecurity::Open, None, b"", false));
        assert_eq!(wifi::refusal(), Refusal::None);
    };
    assert!(wifi::attach(&AIR) && wifi::start_scan());
    let mut beacon = vec![0u8; 36];
    beacon[0] = 0x80;
    beacon[10..16].copy_from_slice(&PEER);
    beacon[16..22].copy_from_slice(&PEER);
    beacon[34] = 1;
    beacon.extend_from_slice(b"\0\x03net\x03\x01\x06");
    wifi::report_bss(id(), &beacon, -40, 6);
    wifi::complete_scan(id());
    assert_eq!(wifi::refusal(), Refusal::None);

    join();
    wifi::link_down(id());
    assert_eq!(wifi::refusal(), Refusal::Association);
    join();
    wifi::associated(id(), PEER);
    wifi::link_down(id());
    assert_eq!(wifi::refusal(), Refusal::Interrupted);
    // Only a rejected key points to the password, and only while it is tried.
    join();
    wifi::key_rejected(id());
    wifi::associated(id(), PEER);
    wifi::key_rejected(id() - 1);
    wifi::link_down(id());
    assert_eq!(wifi::refusal(), Refusal::Interrupted);
    join();
    wifi::associated(id(), PEER);
    wifi::key_rejected(id());
    wifi::link_down(id());
    wifi::key_rejected(id());
    assert_eq!(wifi::refusal(), Refusal::Handshake);
    // The driver knows better, and a late report changes nothing.
    join();
    wifi::refuse(id(), Refusal::Name);
    wifi::link_down(id());
    wifi::refuse(id() - 1, Refusal::Password);
    assert_eq!(wifi::refusal(), Refusal::Name);
    // A lost connection and a cancelled attempt are no refusals.
    join();
    wifi::associated(id(), PEER);
    wifi::port_authorized(id(), PEER, WifiSecurity::Open);
    assert!(wifi::is_connected());
    wifi::link_down(id());
    assert_eq!(wifi::refusal(), Refusal::None);
    join();
    wifi::disconnect();
    assert_eq!(wifi::refusal(), Refusal::None);
    recovery::exercise(&AIR, &beacon, PEER);
}

#[path = "wifi_recovery.rs"]
mod recovery;

#[test]
fn so_gf_trial_requires_an_explicit_board_and_matching_radio() {
    assert!(!preflight::trial_only(0x7af0));
    assert!(preflight::trial_only(0x7f70));
    assert_eq!(preflight::soc(0x7f70), [4, 500]);
    let mut pci = config(0x7f70);
    for board in [0x16718086, 0x16728086] {
        pci[11] = board;
        let found = candidate(0x7f70, |a| pci[a as usize / 4]).unwrap();
        assert!(found.station());
        let radio = |mac, rf| identify(found, |a| if a == 0x28 { mac } else { rf });
        assert_eq!(radio(0x370, 0x10d000), Ok(Family::Ax211));
        for (mac, rf) in [
            (0x430, 0x10d000),
            (0x370, 0x1010d000),
            (0x370, 0x10a000),
            (0x370, 0x10e000),
        ] {
            assert!(radio(mac, rf).is_err());
        }
        pci[1] |= 4;
        assert!(preflight::loader_candidate(0x7f70, |a| pci[a as usize / 4]).is_err());
        pci[1] &= !4;
    }
    for board in [0x16711234, 0x16738086, 0x00908086, 0x16918086] {
        pci[11] = board;
        assert!(candidate(0x7f70, |a| pci[a as usize / 4]).is_err());
    }
}
