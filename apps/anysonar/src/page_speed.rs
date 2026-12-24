//! Speedtest result panel. Input and start/cancel actions are owned by the main UI.
use crate::{
    gfx::{Fb, FONT_REG},
    speed,
    ui::{self, Rect},
};
use anyos_std::format;
pub fn draw(fb: &mut Fb, area: Rect) {
    let s = speed::STATE.lock();
    fb.text_fit(
        area.x + 20,
        area.y + 84,
        14,
        FONT_REG,
        ui::YELLOW,
        "Drive results include cache effects. TCP/HTTP measures payload, not the iperf protocol.",
        area.w - 40,
    );
    fb.text_fit(
        area.x + 20,
        area.y + 122,
        14,
        FONT_REG,
        ui::CYAN,
        &s.message,
        area.w - 40,
    );
    if !s.message.is_empty() {
    let write = speed::rate(s.bytes, s.write_ms);
    let read = if s.read_ms > 0 {
        speed::rate(s.read_bytes, s.read_ms)
    } else {
        0
    };
    fb.text(
        area.x + 20,
        area.y + 160,
        18,
        FONT_REG,
        ui::TEXT,
        &tr!("Write: {} MB/s · {} Mbit/s{}",
            write / 1_000_000,
            write / 125_000,
            if s.write_ok { "" } else { " (incomplete)" }
        ),
    );
    fb.text(
        area.x + 20,
        area.y + 194,
        18,
        FONT_REG,
        ui::TEXT,
        &tr!("Read: {} MB/s · {} Mbit/s{}",
            read / 1_000_000,
            read / 125_000,
            if s.read_ok { "" } else { " (incomplete)" }
        ),
    );
    fb.text_fit(
        area.x + 20,
        area.y + 252,
        13,
        FONT_REG,
        ui::TEXT_DIM,
        speed::rules::classification(read.max(write)),
        area.w - 40,
    );
    fb.text_fit(
        area.x + 20,
        area.y + 230,
        12,
        FONT_REG,
        ui::TEXT_DIM,
        &tr!("TCP connection time before the measurement {} ms", s.baseline_ms),
        area.w - 40,
    );
    let baseline = if s.ping_baseline_us == u32::MAX {
        anyos_std::String::from("unknown")
    } else {
        format!("{} ms", s.ping_baseline_us / 1000)
    };
    let loaded = if s.ping_loaded_us == u32::MAX {
        anyos_std::String::from("unknown")
    } else {
        format!("{} ms", s.ping_loaded_us / 1000)
    };
    fb.text_fit(
        area.x + 20,
        area.y + 274,
        12,
        FONT_REG,
        ui::TEXT_DIM,
        &tr!("ICMP · before {} · under load at most {} · loss {}/{}",
            baseline, loaded, s.ping_lost, s.ping_sent
        ),
        area.w - 40,
    );
    } else {
        fb.text_fit(area.x+20,area.y+150,15,FONT_REG,ui::TEXT_DIM,"No measurement started yet. Choose mode and peer above.",area.w-40);
    }
    drop(s);
    let history = crate::store::section("speed_history");
    if let Some(items) = history.as_array() {
        for (i, item) in items.iter().rev().take(3).enumerate() {
            fb.text_fit(
                area.x + 20,
                area.y + 300 + i as i32 * 22,
                11,
                FONT_REG,
                ui::TEXT_DIM,
                &tr!("{} · ↓ {} Mbit/s · ↑ {} Mbit/s",
                    item["time"].as_str().unwrap_or(""),
                    item["download_bps"].as_i64().unwrap_or(0) / 125000,
                    item["upload_bps"].as_i64().unwrap_or(0) / 125000
                ),
                area.w - 40,
            );
        }
    }
}
