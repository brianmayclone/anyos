//! Display settings in compositor.conf.

use anyos_std::println;

use super::file::{read_i64, register_manifest, write_i64};

pub fn read_font_smoothing() -> Option<u32> {
    register_manifest();
    read_i64("display/font_smoothing")
        .and_then(|v| u32::try_from(v).ok())
        .map(|v| v.min(2))
}

pub fn save_font_smoothing(mode: u32) {
    register_manifest();
    if !write_i64("display/font_smoothing", mode.min(2) as i64) {
        println!("compositor: FAILED to save font smoothing");
    }
}

pub fn read_scale_factor() -> Option<u32> {
    register_manifest();
    read_i64("display/scale")
        .and_then(|v| u32::try_from(v).ok())
        .map(|v| v.clamp(100, 300))
}

pub fn save_scale_factor(percent: u32) {
    let clamped = percent.max(100).min(300);
    let rounded = ((clamped + 12) / 25) * 25;
    register_manifest();
    if !write_i64("display/scale", rounded as i64) {
        println!("compositor: FAILED to save scale");
    }
}

/// The monitor service can also start before confd. Query its saved choice
/// on the login worker, including an explicit 100%. Only zero means unset.
pub(crate) struct LoginScale {
    output: u32,
    edid_hash: u64,
    pub percent: u32,
}

impl LoginScale {
    fn primary() -> Option<(u32, u64)> {
        anyos_std::display::list(16)
            .iter()
            .find(|o| o.is_connected() && o.is_primary())
            .map(|o| (o.id, o.edid_hash))
    }

    pub fn read() -> Option<Self> {
        let (output, edid_hash) = Self::primary()?;
        let percent = if edid_hash == 0 {
            read_scale_factor()?
        } else {
            let client = libdisplay_client::DisplaydClient::connect()?;
            let saved = client.get_output_config(edid_hash);
            client.disconnect();
            match saved.filter(|c| c.edid_hash == edid_hash)?.scale_percent {
                0 => read_scale_factor()?,
                value @ 100..=300 => value,
                _ => return None,
            }
        };
        Some(Self { output, edid_hash, percent })
    }

    pub fn still_primary(&self) -> bool {
        Self::primary() == Some((self.output, self.edid_hash))
    }
}
