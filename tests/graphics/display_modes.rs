//! Run only inside a disposable, freshly built single-monitor anyOS VM.
#![no_std]
#![no_main]

use anyos_std::{display, println, process, sys};
use libdisplay_client::{DisplaydClient, OutputConfig};

anyos_std::entry!(main);

fn probe() -> Option<()> {
    let client = DisplaydClient::connect()?;
    let output = display::list(16)
        .into_iter()
        .find(|o| o.is_primary() && o.is_connected())?;
    let modes = display::modes(output.id);
    let key = output.edid_hash;
    if key == 0 || !modes.contains(&(2560, 1440)) || !display::modes(99).is_empty() {
        return None;
    }
    let mut expected = (output.current_w, output.current_h, 100);
    for &(w, h, dpi) in &[
        (2560, 1440, 150),
        (2560, 1440, 175),
        (3840, 2160, 200),
        (1920, 1080, 125),
        (1234, 1000, 125), // not advertised, must not become the persisted default
        (1024, 768, 100),
    ] {
        let start = sys::uptime_ms();
        let config = OutputConfig {
            edid_hash: key,
            mode_w: w,
            mode_h: h,
            scale_percent: dpi,
            ..OutputConfig::default()
        };
        let status = client.set_output_config(&config)?;
        if modes.contains(&(w, h)) {
            if status != 0 {
                println!("DPI rejected {}x{} code={}", w, h, status);
                return None;
            }
            expected = (w, h, dpi);
        } else if status != 5 {
            return None;
        }
        let saved = client.get_output_config(key)?;
        if (saved.mode_w, saved.mode_h, saved.scale_percent) != expected {
            return None;
        }
        if dpi == 175 && client.reapply_layout()? != 0 {
            return None;
        }
        // The compositor commits the shared DPI and insets asynchronously.
        let (width, height, scale) = expected;
        let mut matched = false;
        for _ in 0..100 {
            process::sleep(50);
            let live = display::list(16).into_iter().find(|o| o.id == output.id)?;
            let published = unsafe { core::ptr::read_volatile(0x0400_0014 as *const u32) };
            if live.edid_hash == key && (live.current_w, live.current_h, published) == expected {
                matched = true;
                break;
            }
        }
        let logical = |v: u32| (v * 100 + scale / 2) / scale;
        let work = display::primary_work_area(logical(width), logical(height))?;
        if !matched || work.1 != 25 || work.3 + 25 + 74 != logical(height) {
            return None;
        }
        println!(
            "DPI {}x{}@{} code={} live={}x{}@{} area={:?} elapsed={}ms",
            w,
            h,
            dpi,
            status,
            width,
            height,
            scale,
            work,
            sys::uptime_ms().wrapping_sub(start)
        );
        process::sleep(1400);
    }
    client.disconnect();
    Some(())
}

fn main() {
    if probe().is_some() {
        println!("DISPLAY_DPI_OK");
    } else {
        println!("DISPLAY_DPI_FAILED");
    }
}
