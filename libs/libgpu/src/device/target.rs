//! Keep adapter selection and the distinction between Venus and a physical
//! graphics service out of the compositor.
use crate::adapters::{self, AdapterInfo, FAILED, HAS_3D, MAKER, RENDER};
use core::sync::atomic::{AtomicBool, Ordering};

type CardQuery = unsafe extern "C" fn(*mut u16) -> u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompositionTarget {
    Virtual(u64),
    Card(u64),
}

impl CompositionTarget {
    pub fn current() -> Option<Self> {
        Self::select(adapters::get, || {
            libsyscall::gpu_3d_venus_caps(&mut [0; 64]) != 0
        })
    }

    fn select(
        get: impl Fn(u16) -> Option<AdapterInfo>,
        virtual_renderer: impl FnOnce() -> bool,
    ) -> Option<Self> {
        let first = get(0)?;
        if first.flags & FAILED != 0 {
            return None;
        }
        let Some(second) = get(1) else {
            let key = adapters::pack(first.bdf, first.vendor, first.device);
            if virtual_renderer() {
                return (first.flags & (MAKER | RENDER | HAS_3D) == RENDER | HAS_3D)
                    .then_some(Self::Virtual(key));
            }
            return (first.flags & MAKER != 0).then_some(Self::Card(key));
        };

        // Readback leaves scanout on its existing display. Only a separate,
        // verified renderer can contribute pixels. Never use PCI order or a
        // program's preferred adapter to break a tie.
        if second.flags & FAILED != 0
            || first.bdf == second.bdf
            || get(2).is_some()
            || virtual_renderer()
        {
            return None;
        }
        let role = |a: AdapterInfo| a.flags & (adapters::DISPLAY | MAKER);
        let renderer = match (role(first), role(second)) {
            (adapters::DISPLAY, MAKER) => second,
            (MAKER, adapters::DISPLAY) => first,
            _ => return None,
        };
        Some(Self::Card(adapters::pack(
            renderer.bdf,
            renderer.vendor,
            renderer.device,
        )))
    }

    pub(super) fn matches_opened(
        self,
        resolve: impl FnOnce(&str) -> Option<CardQuery>,
        current: impl FnOnce() -> Option<Self>,
    ) -> bool {
        let (Self::Virtual(key) | Self::Card(key)) = self;
        let Some((slot, _, _)) = adapters::unpack(key) else {
            super::diagnostic!("invalid target key {:#x}", key);
            return false;
        };
        let Some(query) = resolve("drv_card_v1") else {
            super::diagnostic!("missing drv_card_v1 for bdf={:04x}", slot);
            return false;
        };
        let mut bdf = 0;
        let result = unsafe { query(&mut bdf) };
        if result != 1 {
            super::diagnostic!(
                "drv_card_v1 returned {} for requested bdf={:04x}",
                result,
                slot
            );
            return false;
        }
        if slot != bdf {
            super::diagnostic!(
                "drv_card_v1 wanted bdf={:04x}, opened bdf={:04x}",
                slot,
                bdf
            );
            return false;
        }
        // The driver validates vendor and device against the PCI inventory.
        // Recheck the entire selection after opening, including its kind.
        self.still_selected(current(), "after open")
    }

    fn still_selected(self, current: Option<Self>, _stage: &str) -> bool {
        if current == Some(self) {
            return true;
        }
        super::diagnostic!(
            "target changed {}: wanted {:x?}, current {:x?}",
            _stage,
            self,
            current
        );
        false
    }

    // A missing address alone says nothing about the type of the renderer.
    fn report_cpu_once(self, devices: &[[u32; 4]], reported: &AtomicBool) -> bool {
        const VK_PHYSICAL_DEVICE_TYPE_CPU: u32 = 4;
        matches!(self, Self::Virtual(_))
            && !devices.is_empty()
            && devices.iter().all(|d| d[3] == VK_PHYSICAL_DEVICE_TYPE_CPU)
            && !reported.swap(true, Ordering::Relaxed)
    }

    pub(super) fn explain_fallback(self) {
        static REPORTED: AtomicBool = AtomicBool::new(false);
        if matches!(self, Self::Virtual(_)) && !REPORTED.load(Ordering::Relaxed) {
            let mut devices = [[0; 4]; 16];
            let n = crate::venus::devices(&mut devices);
            if self.report_cpu_once(&devices[..n], &REPORTED) {
                libsyscall::serial_println!(
                    "[libgpu] Venus reports only CPU devices, keeping CPU composition"
                );
            }
        }
    }

    pub(super) fn driver(self) -> Option<crate::GpuDrv> {
        if !self.still_selected(Self::current(), "before open") {
            return None;
        }
        let choice = crate::chosen();
        let card = self.vulkan_path(choice.trim_ascii(), crate::card_with_vulkan)?;
        let driver = crate::open_vulkan(card);
        if driver.is_none() {
            super::diagnostic!("cannot load Vulkan graphics interface, card_only={}", card);
        }
        driver
    }

    /// true requests a hardware-only device. Venus is an explicit choice.
    fn vulkan_path(self, choice: &[u8], available: impl FnOnce() -> bool) -> Option<bool> {
        match (self, choice) {
            (Self::Virtual(_), b"vulkan") => Some(false),
            (Self::Card(_), b"" | b"card" | b"vulkan") => {
                if available() {
                    return Some(true);
                }
                super::diagnostic!("Vulkan CAPS with ONLY_A_CARD failed for {:x?}", self);
                None
            }
            (Self::Virtual(_), b"") => {
                // Normal on virtual desktops without an explicit Vulkan request.
                static REPORTED: AtomicBool = AtomicBool::new(false);
                if !REPORTED.swap(true, Ordering::Relaxed) {
                    super::diagnostic!("Venus requires explicit Vulkan selection");
                }
                None
            }
            _ => {
                super::diagnostic!(
                    "renderer choice {:?} excludes {:x?}",
                    core::str::from_utf8(choice).unwrap_or("<invalid UTF-8>"),
                    self
                );
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manufacturer_service_is_automatic_and_requires_a_card() {
        let card = CompositionTarget::Card(adapters::pack(0, 1, 2));
        for choice in [b"".as_slice(), b"card", b"vulkan"] {
            assert_eq!(card.vulkan_path(choice, || true), Some(true));
            assert_eq!(card.vulkan_path(choice, || false), None);
        }
        assert_eq!(card.vulkan_path(b"software", || unreachable!()), None);
        let model = CompositionTarget::Virtual(0);
        assert_eq!(model.vulkan_path(b"", || unreachable!()), None);
        assert_eq!(model.vulkan_path(b"vulkan", || unreachable!()), Some(false));
    }

    #[test]
    fn only_a_single_live_card_is_unambiguous() {
        let card = AdapterInfo {
            flags: MAKER,
            ..Default::default()
        };
        let select = |a: &[AdapterInfo], venus| {
            CompositionTarget::select(|i| a.get(i as usize).copied(), || venus)
        };
        assert_eq!(select(&[], false), None);
        assert_eq!(select(&[AdapterInfo::default()], false), None);
        assert_eq!(select(&[card, card], false), None);
        assert_eq!(
            select(
                &[AdapterInfo {
                    flags: MAKER | FAILED,
                    ..card
                }],
                false
            ),
            None
        );
        assert_eq!(select(&[card], true), None);
        let model = AdapterInfo {
            flags: RENDER | HAS_3D,
            ..card
        };
        assert_eq!(
            select(&[model], true),
            Some(CompositionTarget::Virtual(adapters::pack(0, 0, 0)))
        );
        assert_eq!(
            select(&[card], false),
            Some(CompositionTarget::Card(adapters::pack(0, 0, 0)))
        );
    }

    #[test]
    fn separate_display_requires_a_unique_verified_renderer() {
        let display = AdapterInfo {
            bdf: 16,
            flags: adapters::DISPLAY | adapters::INTEGRATED | RENDER,
            ..Default::default()
        };
        let render = AdapterInfo {
            bdf: 256,
            vendor: 1,
            device: 2,
            flags: MAKER,
            ..Default::default()
        };
        let select = |a: &[AdapterInfo], venus| {
            CompositionTarget::select(|i| a.get(i as usize).copied(), || venus)
        };
        let expected = CompositionTarget::Card(adapters::pack(256, 1, 2));
        for pair in [[display, render], [render, display]] {
            assert_eq!(select(&pair, false), Some(expected));
            assert_eq!(select(&pair, true), None);
        }
        assert_eq!(expected.vulkan_path(b"", || true), Some(true));
        for flags in [0, FAILED | MAKER, MAKER | adapters::DISPLAY] {
            assert_eq!(
                select(&[display, AdapterInfo { flags, ..render }], false),
                None
            );
        }
        for flags in [0, adapters::DISPLAY | FAILED, adapters::DISPLAY | MAKER] {
            assert_eq!(
                select(&[AdapterInfo { flags, ..display }, render], false),
                None
            );
        }
        assert_eq!(
            select(
                &[
                    display,
                    AdapterInfo {
                        bdf: display.bdf,
                        ..render
                    }
                ],
                false
            ),
            None
        );
        assert_eq!(select(&[display, render, render], false), None);

        unsafe extern "C" fn opened(out: *mut u16) -> u32 {
            unsafe { out.write(256) };
            1
        }
        let query = |_: &str| Some(opened as CardQuery);
        assert!(expected.matches_opened(query, || select(&[render, display], false)));
        // A service loss between enumeration and activation cancels the switch.
        assert!(!expected.matches_opened(|_| Some(opened), || select(&[display], false)));
    }

    #[test]
    fn only_a_confirmed_cpu_inventory_explains_the_fallback_once() {
        let reported = AtomicBool::new(false);
        let model = CompositionTarget::Virtual(adapters::pack(16, 1, 2));
        let cpu = [0, 0, 0, 4];
        assert!(!model.report_cpu_once(&[], &reported));
        assert!(!model.report_cpu_once(&[cpu, [0, 0, 0, 2]], &reported));
        assert!(!CompositionTarget::Card(1).report_cpu_once(&[cpu], &reported));
        assert!(model.report_cpu_once(&[cpu], &reported));
        assert!(!model.report_cpu_once(&[cpu], &reported));
    }

    #[test]
    fn opened_identity_requires_export_success_and_unchanged_inventory() {
        unsafe extern "C" fn zero(out: *mut u16) -> u32 {
            unsafe { out.write(0) };
            1
        }
        unsafe extern "C" fn unknown(_: *mut u16) -> u32 {
            0
        }
        let card = CompositionTarget::Card(adapters::pack(0, 1, 2));
        let changed = CompositionTarget::Card(adapters::pack(0, 1, 3));
        let other = CompositionTarget::Card(adapters::pack(8, 1, 2));
        let query = |name: &str| (name == "drv_card_v1").then_some(zero as CardQuery);
        assert!(card.matches_opened(query, || Some(card)));
        assert!(!card.matches_opened(|_| None, || Some(card)));
        assert!(!card.matches_opened(|_| Some(unknown), || Some(card)));
        assert!(!card.matches_opened(query, || Some(changed)));
        assert!(!other.matches_opened(query, || Some(other)));
    }
}
