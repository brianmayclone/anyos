// SPDX-License-Identifier: MIT
//! Default output for the central print queue. No driver downloads required.
use crate::layout;
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::{i18n::t, printing, process};
use core::sync::atomic::{AtomicPtr, Ordering};
use libanyui_client as ui;
use ui::Widget;

pub(super) fn build(panel: &ui::View) {
    layout::section_title(panel, t("Printers"));
    let card = layout::build_auto_card(panel);
    let address = anyos_std::fs::read_to_string("/System/etc/printer.conf").unwrap_or_default();
    let address = address.trim();
    let mut items = format!(
        "{}|IPP · {}|IPP · PDF|IPP · PostScript|IPP · PCL 5|JetDirect · PostScript|JetDirect · PCL 5",
        t("None"),
        t("Automatic")
    );
    let mut usb = Vec::new();
    for id in printing::usb_printers() {
        let suffix = format!("{:04x}:{:04x}", id >> 16, id & 65535);
        items.push_str(&format!("|USB {} · PostScript", suffix));
        usb.push(format!("usb://{}", suffix));
        items.push_str(&format!("|USB {} · PCL 5", suffix));
        usb.push(format!("pcl5+usb://{}", suffix));
    }
    let mut index = 0;
    let mut host = "";
    for (i, prefix) in [
        "ipp://",
        "ps+ipp://",
        "pcl5+ipp://",
        "socket://",
        "pcl5+socket://",
    ]
    .iter()
    .enumerate()
    {
        if let Some(rest) = address.strip_prefix(prefix) {
            index = i + 2;
            host = rest;
        }
    }
    if address.starts_with("usb://") || address.starts_with("pcl5+usb://") {
        if let Some(pos) = usb.iter().position(|u| u == address) {
            index = pos + 7;
        } else {
            items.push_str(&format!("|USB · {}", t("Disconnected")));
            index = usb.len() + 7;
            usb.push(String::from(address))
        }
    }
    let row = layout::build_setting_row(&card, t("Default printer"), true);
    let dd = ui::DropDown::new(&items);
    dd.set_dock(ui::DOCK_FILL);
    dd.set_size(220, 28);
    dd.set_margin(196, 8, 0, 8);
    dd.set_selected_index(index as u32);
    row.add(&dd);
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, t("Network address"), false);
    let field = ui::TextField::new();
    field.set_dock(ui::DOCK_FILL);
    field.set_margin(196, 7, 0, 7);
    field.set_size(260, 30);
    field.set_text(host);
    row.add(&field);
    layout::build_separator(&card);
    let found = layout::build_setting_row(&card, t("Nearby printers"), false);
    let actions = ui::View::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_margin(20, 4, 20, 12);
    actions.set_size(500, 34);
    card.add(&actions);
    let save = ui::Button::new(t("Apply"));
    save.set_dock(ui::DOCK_RIGHT);
    save.set_size(106, 32);
    actions.add(&save);
    let status = ui::Label::new("");
    status.set_dock(ui::DOCK_FILL);
    status.set_margin(0, 8, 8, 0);
    status.set_font_size(12);
    status.set_text_color(layout::text_dim());
    actions.add(&status);
    let update = move |idx| {
        field.set_enabled(matches!(idx, 1..=6));
        field.set_placeholder(match idx {
            1..=4 => "printer.example.org/ipp/print",
            5 | 6 => "192.0.2.10:9100",
            _ => "",
        });
        status.set_text(t(match idx {
            0 => "Select a printer to enable delivery",
            1 => "Detect formats · unencrypted network",
            2 => "PDF documents · unencrypted network",
            3 | 5 => "Text documents · unencrypted network",
            4 | 6 => "Requires PCL 5 · unencrypted network",
            n if n % 2 == 0 => "Text documents · USB PCL 5 printer",
            _ => "Text documents · USB PostScript printer",
        }));
    };
    update(index as u32);
    discovery::build(&found, dd, field, status, save);
    dd.on_selection_changed(move |e| {
        save.set_enabled(true);
        update(e.index)
    });
    save.on_click(move |_| {
        let mut buf = [0; 256];
        let n = field.get_text(&mut buf) as usize;
        let value = buf
            .get(..n)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or("")
            .trim();
        let endpoint = match dd.selected_index() {
            0 => String::new(),
            1..=4 => format!(
                "{}ipp://{}{}",
                match dd.selected_index() {
                    3 => "ps+",
                    4 => "pcl5+",
                    _ => "",
                },
                value,
                if value.contains('/') {
                    ""
                } else {
                    "/ipp/print"
                }
            ),
            5 => format!("socket://{}", value),
            6 => format!("pcl5+socket://{}", value),
            idx => match usb.get(idx as usize - 7) {
                Some(s) => s.clone(),
                None => return,
            },
        };
        if dd.selected_index() == 1 {
            start(endpoint, dd, field, save, status);
            return;
        }
        store(&endpoint, save, status, "Printer settings saved");
    });
}

fn show(status: ui::Label, text: &str) {
    status.set_text(t(text));
    status.set_tooltip(t(text));
}
fn store(endpoint: &str, save: ui::Button, status: ui::Label, saved: &'static str) {
    save.set_enabled(false);
    let address = if endpoint.is_empty() { "none" } else { endpoint };
    if address.contains(char::is_whitespace) {
        save.set_enabled(true);
        return show(status, "Invalid printer address");
    }
    crate::change::apply(&format!("printer {address}"), move |result| {
        save.set_enabled(true);
        show(status, result.as_ref().map_or_else(|text| text.as_str(), |_| saved));
    });
}

// DNS and network calls can take several seconds. The worker only receives
// the URI. UI controls stay on the main thread.
struct Task {
    uri: String,
    result: Result<printing::ipp::Attributes, &'static str>,
}
static TASK: AtomicPtr<Task> = AtomicPtr::new(core::ptr::null_mut());
fn work() {
    let task = TASK.load(Ordering::Acquire);
    // The event loop retains this allocation until the worker has joined.
    let task_ref = unsafe { &mut *task };
    task_ref.result = printing::probe(&task_ref.uri);
    TASK.store(task, Ordering::Release);
}
struct Pending {
    worker: process::Thread,
    dd: ui::DropDown,
    field: ui::TextField,
    save: ui::Button,
    status: ui::Label,
    timer: u32,
}
fn start(uri: String, dd: ui::DropDown, field: ui::TextField, save: ui::Button, status: ui::Label) {
    if !TASK.load(Ordering::Acquire).is_null() {
        status.set_text(t("Printer query in progress"));
        return;
    }
    let task = Box::into_raw(Box::new(Task {
        uri,
        result: Err("Cannot query printer"),
    }));
    TASK.store(task, Ordering::Release);
    let Ok(worker) = process::Thread::spawn_with_stack(work, 128 * 1024, "ipp-query") else {
        TASK.store(core::ptr::null_mut(), Ordering::Release);
        unsafe { drop(Box::from_raw(task)) };
        status.set_text(t("Cannot query printer"));
        return;
    };
    dd.set_enabled(false);
    field.set_enabled(false);
    save.set_enabled(false);
    status.set_text(t("Checking printer formats…"));
    let ptr = Box::into_raw(Box::new(Pending {
        worker,
        dd,
        field,
        save,
        status,
        timer: 0,
    }));
    // This timer runs on the same event loop. Its last callback reclaims
    // both allocations once the worker has exited.
    unsafe {
        (*ptr).timer = ui::set_timer_raw(100, poll, ptr as u64);
    }
}

extern "C" fn poll(_: u32, _: u32, user: u64) {
    let ptr = user as *mut Pending;
    let p = unsafe { &mut *ptr };
    if p.worker.try_join().is_none() {
        return;
    }
    ui::kill_timer(p.timer);
    let p = unsafe { Box::from_raw(ptr) };
    let task = unsafe { Box::from_raw(TASK.swap(core::ptr::null_mut(), Ordering::Acquire)) };
    p.dd.set_enabled(true);
    p.field.set_enabled(true);
    p.save.set_enabled(true);
    match task.result {
        Ok(a) if a.pdf => {
            p.dd.set_selected_index(2);
            let also = "PDF selected · PostScript also available";
            store(&task.uri, p.save, p.status, if a.postscript { also } else { "Printer saved · PDF" });
        }
        Ok(a) if a.postscript => {
            p.dd.set_selected_index(3);
            store(&format!("ps+{}", task.uri), p.save, p.status, "Printer saved · PostScript");
        }
        Ok(_) => show(p.status, "Printer reports no PDF or PostScript support"),
        Err(text) => show(p.status, text),
    }
}
mod discovery;
