//! Installer diagnostics. Never probe a volume by mounting it here.
use crate::{app, helpers};
use anyos_std::{format, i18n::t, net, process, sys, String};
use core::fmt::Write;
use libanyui_client as ui;
use ui::Widget;

pub fn startup() -> String {
    // Capture once before installation traffic displaces early kernel messages.
    let mut bytes = anyos_std::vec![0; 32 * 1024];
    let n = sys::dmesg(&mut bytes) as usize;
    let Some(log) = bytes.get(..n) else {
        return String::new();
    };
    String::from_utf8_lossy(log)
        .replace('\r', "")
        .replace('\0', "")
}

/// The start and everything since then. The kernel keeps only the newest part,
/// and a touchpad reports after the installer has started.
fn whole_log() -> String {
    let mut log = app().startup_log.clone();
    let live = startup();
    let tail = log.char_indices().rev().nth(200).map_or(0, |(i, _)| i);
    match live.rfind(&log[tail..]) {
        Some(at) => {
            let end = at + log.len() - tail;
            log.push_str(&live[end..]);
        }
        None => {
            log.push_str("\n…\n");
            log.push_str(&live);
        }
    }
    log
}

/// The newest lines of the startup log that contain one of `markers`, each once
pub fn log_lines(markers: &[&str], limit: usize) -> anyos_std::Vec<String> {
    let live = startup();
    let mut found = anyos_std::Vec::new();
    for line in app().startup_log.lines().chain(live.lines()) {
        if let Some(i) = markers.iter().find_map(|marker| line.find(*marker)) {
            let message = String::from(&line[i..]);
            if !found.contains(&message) {
                found.push(message);
            }
        }
    }
    found.split_off(found.len().saturating_sub(limit))
}

fn system() -> String {
    let mode = if helpers::is_uefi_boot() {
        "UEFI"
    } else {
        "BIOS"
    };
    let mut report = format!(
        "anyOS {}   ·   {}\n{} {}\n",
        env!("ANYOS_VERSION"),
        mode,
        sys::cpu_count(),
        t("logical processors")
    );
    let mut memory = [0; 28];
    if sys::sysinfo(0, &mut memory) == 0 {
        let pages = u32::from_le_bytes(memory[..4].try_into().unwrap());
        let _ = writeln!(report, "{} MiB RAM", pages / 256);
    }
    if let Some(percent) = sys::power_sources().and_then(|p| p.percent) {
        let _ = writeln!(report, "{}   {}%", t("Battery"), percent);
    }
    let flags = sys::sysinfo(21, &mut []);
    if flags != u32::MAX {
        let late = match (flags >> 16) & 7 {
            1 => "pending", 2 => "ACK", 3 => "failed", 4 => "skipped", _ => "off",
        };
        let flag = |mask: u32| if flags & mask != 0 { "yes" } else { "no" };
        let _ = writeln!(report, "PS/2   keyboard={}   IRQ1={}   poll={}   data={}   port64={:02X}   late={}",
            flag(32), flag(16), flag(1), flag(2), (flags >> 8) & 255, late);
        let _ = writeln!(report, "PS/2   key in Setup={}   status error={}   discarded AUX={}", flag(128), flag(4), flag(8));
    }
    // Preserve the interpreter's failure context separately from device logs.
    // HAL inventory entries only name the generic input endpoints.
    let live = startup();
    let saved = &app().startup_log;
    for (markers, limit) in [
        (&["PS/2 firmware keyboard", "PS/2 keyboard ", "PS/2 FADT"][..], 4),
        (&["PS/2 controller ", "PS/2 scan set"][..], 3),
        (&["PS/2 keyboard active config"][..], 1),
        (&["PS/2 SPACE"][..], 1),
        (&["xHCI: legacy SMI"][..], 2),
        (&["LPSS BAR0 before UEFI"][..], 1),
        (&["PS/2 ACPI:"][..], 1),
        (&["I2C-HID:", "I2C-HID touchpad", "I2C touchpad skipped"][..], 9),
        (&["[ACPI] events", "PS/2 keyboard set up again"][..], 2),
        (&["AML region:"][..], 1),
        (&["AML attach:"][..], 1),
        (&["ACPI AML:"][..], 5),
    ] {
        let mut messages = anyos_std::Vec::new();
        for line in saved.lines().chain(live.lines()) {
            if line.contains("ACPI AML: I2C-HID:") && markers == ["ACPI AML:"] { continue; }
            if let Some(i) = markers.iter().find_map(|marker| line.find(*marker)) {
                let message = &line[i..];
                if message.starts_with("PS/2 keyboard active config") && markers.len() > 1 { continue; }
                if !messages.contains(&message) {
                    messages.push(message);
                }
            }
        }
        for message in messages.iter().skip(messages.len().saturating_sub(limit)) {
            let _ = writeln!(report, "{}", message);
        }
    }
    let mut reason = [0; 192];
    for gpu in (0..32).map_while(libgpu::adapters::get) {
        let name = core::str::from_utf8(&gpu.driver)
            .unwrap_or("")
            .trim_end_matches('\0');
        let _ = writeln!(
            report,
            "\nGPU   {:04X}:{:04X}   {}",
            gpu.vendor, gpu.device, name
        );
    }
    if let Some(why) = libgpu::adapters::intel_fallback(&mut reason) {
        let _ = writeln!(report, "Intel 2D   {}", why);
    }
    if let Some(why) = net::wifi_ax201_reason(&mut reason) {
        let _ = writeln!(report, "\nIntel WLAN   {}", why);
    }
    report
}

fn drives() -> String {
    let mut report = String::new();
    for d in helpers::devices() {
        let _ = writeln!(
            report,
            "{}   ·   {}   {}\n{}   ·   LBA {}\n",
            d.name(),
            d.size(),
            if d.installer_media {
                t("Installation media")
            } else {
                ""
            },
            d.label,
            d.start_lba
        );
    }
    report
}

pub fn show(id: u32) {
    if id == 4 {
        if let Some(pid) = app().device_pid {
            if process::try_waitpid(pid) == process::STILL_RUNNING {
                return;
            }
            app().device_pid = None;
        }
        let pid = process::spawn(
            "/Applications/Device Manager.app/Device Manager",
            "devicemanager --read-only",
        );
        if pid == 0 || pid == u32::MAX {
            ui::MessageBox::show(
                ui::MessageBoxType::Warning,
                t("Could not start Device Manager."),
                None,
            );
        } else {
            // Check and reap on the next launch, without polling during install.
            app().device_pid = Some(pid);
        }
        return;
    }
    let (title, text) = match id {
        3 => ("Startup log", whole_log()),
        5 => ("System overview", system()),
        6 => ("Drives and partitions", drives()),
        _ => return,
    };
    let (_, _, w, h) = ui::work_area();
    let win = ui::Window::new(
        t(title),
        -1,
        -1,
        w.saturating_sub(28).min(684),
        h.saturating_sub(60).min(406),
    );
    let area = ui::TextArea::new();
    area.set_dock(ui::DOCK_FILL);
    area.set_font_size(13);
    area.set_read_only(true);
    area.set_text(if text.is_empty() {
        t("No data available.")
    } else {
        &text
    });
    area.set_cursor(0);
    win.add(&area);
    area.focus();
    let id = win.clone();
    win.on_key_down(move |key| {
        if key.keycode == ui::KEY_ESCAPE {
            id.destroy();
        }
    });
}
