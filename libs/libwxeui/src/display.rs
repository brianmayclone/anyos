//! Single-display Win32 coordinate model. A DPI-unaware client sees a
//! virtual 96 DPI desktop. An aware one draws directly in device pixels.
/// VREFRESH and DEVMODE use whole Hz. Match OutputMode's nominal 60 Hz
/// for a framebuffer without scanout timing or a disconnected output.
pub fn refresh_hz(millihertz: Option<u32>) -> u32 {
    let hz = millihertz.unwrap_or_default().saturating_add(500) / 1000;
    if hz <= 1 { 60 } else { hz }
}

#[derive(Clone, Copy)]
pub struct DisplayMetrics {
    pub scale: u32,
    pub dpi: u32,
    screen: (u32, u32),
    physical: (u32, u32),
}

impl DisplayMetrics {
    pub fn new(physical: (u32, u32), desktop: u32, client: u32) -> Self {
        // A system-aware app pins its coordinate space at launch. After
        // a live desktop change the native window tracks the new scale.
        let desktop = desktop.clamp(100, 300);
        let scale = client.clamp(100, 300);
        let virtualized = |n: u32| (n * scale + desktop / 2) / desktop;
        let screen = (virtualized(physical.0), virtualized(physical.1));
        Self {
            scale,
            dpi: (96 * scale + 50) / 100,
            screen,
            physical,
        }
    }

    /// Replace the desktop size by the mode a process selected with
    /// ChangeDisplaySettings, in that process's own pixels.
    pub fn with_mode(mut self, mode: Option<(u32, u32)>) -> Self {
        if let Some(mode) = mode {
            self.screen = mode;
            self.physical = mode;
        }
        self
    }

    pub fn size(self) -> (u32, u32) {
        self.screen
    }

    pub fn metric(self, index: u32, dpi: u32) -> u32 {
        if dpi == 0 {
            return 0;
        }
        let base = match index {
            // Maximized client area on our single display. The outer resize
            // frame extends beyond the desktop, the caption occupies client space.
            16 => return self.screen.0, // SM_CXFULLSCREEN
            17 => return self.screen.1.saturating_sub(self.metric(4, dpi)), // SM_CYFULLSCREEN
            // Largest size of a window that the user drags: the resize frame and
            // two pixels per side extend beyond the desktop.
            59 | 60 => {
                let screen = if index == 59 { self.screen.0 } else { self.screen.1 };
                return screen + 2 * self.metric(index - 27, dpi) + 4;
            }
            0 | 78 => return self.screen.0, // SM_CXSCREEN, SM_CXVIRTUALSCREEN
            1 | 79 => return self.screen.1,
            80 => return (self.screen.0 != 0 && self.screen.1 != 0) as u32,
            2 | 3 | 9 | 10 | 20 | 21 => 17, // scroll bars
            4 | 30 | 31 => 23,              // caption, caption buttons
            5 | 6 => 1,                     // borders
            7 | 8 => 3,                     // fixed frame
            11..=14 => 32,                  // icons, cursors
            15 => 19,                       // menu
            19 => return 1,                 // SM_MOUSEPRESENT, virtual desktop pointer
            32 | 33 => 4,                   // sizing frame
            38 => 104, // desktop icon grid, matching Finder's logical cells
            39 => 92,
            45 | 46 => 2,                   // 3D edge
            49 | 50 => 16,                  // small icons
            71 | 72 => 13,                 // checkmark inside a 19px menu row
            51..=53 => 17,                  // small caption and tool-window buttons
            _ => return 0,
        };
        ((base * dpi as u64 + 48) / 96) as u32
    }

    pub fn caps(self, index: u32) -> u32 {
        let mm = |n: u32| (n * 254 + self.dpi * 5) / (self.dpi * 10);
        match index {
            2 => 1, // DT_RASDISPLAY
            4 => mm(self.screen.0),
            6 => mm(self.screen.1),
            8 => self.screen.0, // HORZRES
            10 => self.screen.1,
            12 => 32,               // BITSPIXEL
            14 => 1,                // PLANES
            16 | 18 => 0xffff_ffff, // NUMBRUSHES, NUMPENS
            // The capability masks of a TrueColor raster display. Clients
            // treat a display without RC_BITBLT as a plotter or printer.
            28 => 0x1ff,            // CURVECAPS
            30 => 0xfe,             // LINECAPS
            32 => 0xff,             // POLYGONALCAPS
            34 => 0x7807,           // TEXTCAPS
            36 => 1,                // CLIPCAPS, CP_RECTANGLE
            38 => 0x7e99,           // RASTERCAPS, no RC_PALETTE
            40 | 42 => 36,          // ASPECTX/Y
            44 => 51,               // ASPECTXY
            24 => 0xffff_ffff,      // NUMCOLORS on TrueColor
            88 | 90 => self.dpi,    // LOGPIXELSX/Y
            117 => self.physical.1, // DESKTOPVERTRES
            118 => self.physical.0,
            _ => 0,
        }
    }
}

/// Modes offered beside the desktop's own size. A window that fills one of
/// them is stretched over the monitor, whose signal never changes.
const MODES: [(u32, u32); 17] = [
    (640, 480), (800, 600), (1024, 768), (1152, 864), (1280, 720), (1280, 800),
    (1280, 960), (1280, 1024), (1366, 768), (1440, 900), (1600, 900), (1600, 1200),
    (1680, 1050), (1920, 1080), (1920, 1200), (2560, 1440), (2560, 1600),
];

/// Mode `index` for a desktop of size `native`, ascending, native last.
pub fn mode(native: (u32, u32), index: u32) -> Option<(u32, u32)> {
    let fits = |m: &(u32, u32)| m.0 <= native.0 && m.1 <= native.1 && *m != native;
    if native.0 == 0 || native.1 == 0 {
        return None;
    }
    MODES.iter().copied().filter(fits).chain(core::iter::once(native)).nth(index as usize)
}

pub fn valid_mode(native: (u32, u32), wanted: (u32, u32)) -> bool {
    (0..).map_while(|i| mode(native, i)).any(|m| m == wanted)
}

#[test]
fn track_size_exceeds_the_desktop() {
    let m = DisplayMetrics::new((1024, 768), 100, 100);
    assert_eq!((m.metric(59, 96), m.metric(60, 96)), (1036, 780));
}

#[test]
fn display_modes_fit_the_monitor() {
    let native = (1024, 768);
    assert_eq!(mode(native, 0), Some((640, 480)));
    assert_eq!(mode(native, 1), Some((800, 600)));
    assert_eq!(mode(native, 2), Some(native));
    assert_eq!(mode(native, 3), None);
    assert!(valid_mode(native, (800, 600)) && !valid_mode(native, (1280, 720)));
    assert_eq!(mode((1000, 700), 2), Some((1000, 700)));
    assert_eq!(mode((0, 0), 0), None);
    let m = DisplayMetrics::new((3840, 2160), 200, 100).with_mode(Some((800, 600)));
    assert_eq!((m.metric(0, 96), m.metric(1, 96), m.caps(8), m.caps(118)), (800, 600, 800, 800));
}

/// Read the two plain-text DPI policy elements in a Windows application
/// manifest. No entity expansion or external resource loading. Accept
/// namespace prefixes and the modern ordered fallback list.
pub fn manifest_awareness(mut xml: &str) -> Option<bool> {
    let mut legacy = None;
    let mut settings = false;
    while let Some((_, rest)) = xml.split_once('<') {
        if let Some(comment) = rest.strip_prefix("!--") {
            xml = comment.split_once("-->")?.1;
            continue;
        }
        if rest.starts_with('!') {
            return None;
        }
        let (tag, rest) = rest.split_once('>')?;
        xml = rest;
        let full = tag.split_ascii_whitespace().next()?;
        let closing = full.starts_with('/');
        let name = full.trim_start_matches('/').rsplit(':').next()?;
        if name == "windowsSettings" {
            settings = !closing;
            continue;
        }
        if !settings || closing || !matches!(name, "dpiAware" | "dpiAwareness") {
            continue;
        }
        let (text, end) = xml.split_once('<')?;
        if end.strip_prefix('/')?.split_once('>')?.0.trim() != full {
            return None;
        }
        let value = text.trim();
        if name == "dpiAwareness" {
            for entry in value.split(',').map(str::trim) {
                if entry.eq_ignore_ascii_case("system") {
                    return Some(true);
                }
                if entry.eq_ignore_ascii_case("unaware") {
                    return Some(false);
                }
            }
        } else if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("true/pm") {
            legacy = Some(true);
        } else if value.eq_ignore_ascii_case("false") {
            legacy = Some(false);
        }
    }
    legacy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_is_integer_hz_with_a_framebuffer_default() {
        assert_eq!(refresh_hz(None), 60);
        assert_eq!(refresh_hz(Some(0)), 60);
        assert_eq!(refresh_hz(Some(1_000)), 60);
        assert_eq!(refresh_hz(Some(59_940)), 60);
        assert_eq!(refresh_hz(Some(75_000)), 75);
        assert_eq!(refresh_hz(Some(143_970)), 144);
    }
    #[test]
    fn manifest_prefers_modern_supported_modes_and_ignores_comments() {
        assert_eq!(
            manifest_awareness("<windowsSettings><dpiAware>true/pm</dpiAware></windowsSettings>"),
            Some(true)
        );
        assert_eq!(
            manifest_awareness(
                r#"
          <asm:windowsSettings>
            <dpiAware>false</dpiAware>
            <!-- <dpiAwareness>unaware</dpiAwareness> -->
            <ws:dpiAwareness xmlns:ws="http://schemas.microsoft.com/SMI/2016/WindowsSettings">
              PerMonitorV2, System
            </ws:dpiAwareness>
          </asm:windowsSettings>"#
            ),
            Some(true)
        );
        assert_eq!(manifest_awareness("<windowsSettings><dpiAware>true</dpiAware><dpiAwareness>unaware</dpiAwareness></windowsSettings>"), Some(false));
        assert_eq!(
            manifest_awareness(
                "<windowsSettings><dpiAwareness>PerMonitorV2</dpiAwareness></windowsSettings>"
            ),
            None
        );
        assert_eq!(manifest_awareness("<dpiAware>true</dpiAware>"), None);
        assert_eq!(
            manifest_awareness("<windowsSettings><dpiAware>true</other>"),
            None
        );
    }
    #[test]
    fn maximized_client_uses_virtual_screen_and_scaled_caption() {
        let d = DisplayMetrics::new((1024, 768), 100, 100);
        assert_eq!((d.metric(16, 96), d.metric(17, 96)), (1024, 745));
        let d = DisplayMetrics::new((2048, 1536), 200, 100);
        assert_eq!((d.metric(16, 96), d.metric(17, 96)), (1024, 745));
        assert_eq!(d.metric(17, 192), 722);
        assert_eq!(DisplayMetrics::new((0, 0), 100, 100).metric(17, 96), 0);
    }

    #[test]
    fn one_scale_for_the_window_and_the_display_context() {
        for percent in (100..=300).step_by(25) {
            let client = DisplayMetrics::new((3840, 2160), percent, 100);
            let native = DisplayMetrics::new((3840, 2160), percent, percent);
            assert_eq!(native.metric(0, native.dpi), 3840);
            assert_eq!(native.caps(10), 2160);
            assert_eq!(native.caps(88), 96 * percent / 100);
            assert_eq!(native.caps(38) & 0x101, 1); // RC_BITBLT without RC_PALETTE
            assert_eq!(client.caps(90), 96);
            assert_eq!(client.metric(11, client.dpi), 32);
            assert_eq!(client.metric(49, native.dpi), 16 * percent / 100);
            assert_eq!(client.caps(118), native.caps(8));
            assert_eq!(client.caps(117), native.caps(10));
            assert_eq!(client.caps(8), client.metric(78, client.dpi));
            assert_eq!(client.caps(10), client.metric(79, client.dpi));
            assert!(client.caps(4).abs_diff(native.caps(4)) <= 1);
            assert_eq!(native.metric(80, native.dpi), 1);
            assert_eq!(native.metric(19, native.dpi), 1);
            assert_eq!(client.metric(11, 0), 0);
        }
        // Mode-independent requests skip the GPU query in the syscall layer.
        assert_eq!(DisplayMetrics::new((0, 0), 100, 100).metric(19, 96), 1);
        let d = DisplayMetrics::new((3840, 2160), 150, 100);
        assert_eq!((d.caps(8), d.caps(10)), (2560, 1440));
        assert_eq!(d.metric(11, 144), 48);
        assert_eq!(d.metric(38, 144), 156);
        assert_eq!(d.metric(39, 144), 138);
        let pinned = DisplayMetrics::new((3840, 2160), 200, 150);
        assert_eq!((pinned.caps(8), pinned.caps(10)), (2880, 1620));
        assert_eq!((pinned.caps(118), pinned.caps(88)), (3840, 144));
    }

    #[test]
    fn accepts_4k_and_preserves_a_bounded_shared_surface() {
        assert_eq!(
            crate::surface_size(3840, 2160),
            Some(crate::PIXELS + 33_177_600)
        );
        assert!(crate::surface_size(0, 1024).is_none());
        assert!(crate::surface_size(4097, 100).is_none());
        assert!(crate::surface_size(1920, u32::MAX).is_none());
    }
}
