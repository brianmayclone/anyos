//! Per-output GET_DISPLAY_INFO history. Only successful replies update it.
#[derive(Clone, Copy, Default)]
pub(super) struct Scanout {
    mode: Option<(u32, u32, bool)>,
    seen_size: bool,
}

impl Scanout {
    pub(super) fn update(&mut self, width: u32, height: u32, enabled: bool) {
        let sized = width != 0 && height != 0;
        self.seen_size |= sized;
        self.mode = Some((width, height, enabled && sized));
    }

    pub(super) fn mode(&self) -> Option<(u32, u32, bool)> {
        self.mode
    }

    pub(super) fn preferred(&self, edid: Option<&[u8; 128]>) -> Option<(u32, u32)> {
        match self.mode {
            Some((w, h, _)) if w > 0 && h > 0 => Some((w, h)),
            // A host can keep synthesizing EDID after disabling an output.
            Some((0, 0, _)) if self.seen_size => None,
            // At boot a secondary may have EDID before its first host size.
            _ => detailed_mode(edid?),
        }
    }
}

pub(super) fn detailed_mode(edid: &[u8; 128]) -> Option<(u32, u32)> {
    let w = edid[56] as u32 | ((edid[58] as u32 >> 4) << 8);
    let h = edid[59] as u32 | ((edid[61] as u32 >> 4) << 8);
    (w >= 640 && h >= 480).then_some((w, h))
}
