// SPDX-License-Identifier: MIT
use super::*;
use alloc::rc::Rc;
use core::cell::RefCell;
use printing::discovery::{browse, Device};
type Results = Result<Vec<Device>, &'static str>;
static RESULT: AtomicPtr<Results> = AtomicPtr::new(core::ptr::null_mut());
static BUSY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
fn run() {
    RESULT.store(Box::into_raw(Box::new(browse())), Ordering::Release)
}
struct Search {
    worker: process::Thread,
    choices: ui::DropDown,
    reload: ui::Button,
    timer: u32,
    devices: Rc<RefCell<Vec<Device>>>,
    editable: bool,
}
fn start(
    choices: ui::DropDown,
    reload: ui::Button,
    devices: Rc<RefCell<Vec<Device>>>,
    editable: bool,
) {
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    choices.set_enabled(false);
    choices.set_items(t("Searching…"));
    choices.set_selected_index(0);
    reload.set_enabled(false);
    let Ok(worker) = process::Thread::spawn_with_stack(run, 512 * 1024, "printer-browse") else {
        choices.set_items(t("Discovery unavailable"));
        reload.set_enabled(true);
        BUSY.store(false, Ordering::Release);
        return;
    };
    let ptr = Box::into_raw(Box::new(Search {
        worker,
        choices,
        reload,
        timer: 0,
        devices,
        editable,
    }));
    unsafe {
        (*ptr).timer = ui::set_timer_raw(100, poll, ptr as u64);
    }
}
extern "C" fn poll(_: u32, _: u32, user: u64) {
    let ptr = user as *mut Search;
    if unsafe { (*ptr).worker.try_join() }.is_none() {
        return;
    }
    let s = unsafe { Box::from_raw(ptr) };
    ui::kill_timer(s.timer);
    let result = RESULT.swap(core::ptr::null_mut(), Ordering::Acquire);
    BUSY.store(false, Ordering::Release);
    s.reload.set_enabled(true);
    let result = if result.is_null() {
        Err("Discovery unavailable")
    } else {
        unsafe { *Box::from_raw(result) }
    };
    let mut devices = s.devices.borrow_mut();
    devices.clear();
    let mut items = match result {
        Err(msg) => String::from(t(msg)),
        Ok(d) if d.is_empty() => String::from(t("No printers found")),
        Ok(d) => {
            *devices = d;
            String::from(t("Choose a printer…"))
        }
    };
    for d in devices.iter() {
        items.push('|');
        items.push_str(&d.label())
    }
    let enabled = !devices.is_empty();
    drop(devices);
    s.choices.set_items(&items);
    s.choices.set_selected_index(0);
    s.choices.set_enabled(enabled && s.editable);
}
pub(super) fn build(
    row: &ui::View,
    driver: ui::DropDown,
    field: ui::TextField,
    status: ui::Label,
    save: ui::Button,
    editable: bool,
) {
    let reload = ui::Button::new(t("Refresh"));
    reload.set_dock(ui::DOCK_RIGHT);
    reload.set_size(92, 28);
    reload.set_margin(8, 8, 0, 8);
    row.add(&reload);
    let choices = ui::DropDown::new(t("Searching…"));
    choices.set_dock(ui::DOCK_FILL);
    choices.set_size(220, 28);
    choices.set_margin(196, 8, 0, 8);
    row.add(&choices);
    let devices = Rc::new(RefCell::new(Vec::<Device>::new()));
    let rows = devices.clone();
    choices.on_selection_changed(move |e| {
        if e.index == 0 || !TASK.load(Ordering::Acquire).is_null() {
            return;
        }
        let rows = rows.borrow();
        let Some(d) = rows.get(e.index as usize - 1) else {
            return;
        };
        let message = if d.secure || d.ambiguous || (d.ipp.is_none() && d.raw.is_none()) {
            driver.set_selected_index(0);
            field.set_text("");
            field.set_enabled(false);
            save.set_enabled(false);
            if d.secure {
                "IPPS requires secure printing support"
            } else if d.ambiguous {
                "Multiple queues · enter the address manually"
            } else {
                "No supported print transport advertised"
            }
        } else if let Some(addr) = &d.ipp {
            driver.set_selected_index(1);
            field.set_enabled(true);
            field.set_text(addr);
            save.set_enabled(true);
            "Apply to check IPP formats · unencrypted"
        } else if let Some(port) = d.raw {
            driver.set_selected_index(0);
            field.set_enabled(false);
            field.set_text(&format!("{}:{}", d.address(), port));
            save.set_enabled(false);
            "Choose a JetDirect driver above"
        } else {
            "No supported print transport advertised"
        };
        status.set_text(t(message));
        status.set_tooltip(t(message));
    });
    let again = devices.clone();
    reload.on_click(move |_| start(choices, reload, again.clone(), editable));
    start(choices, reload, devices, editable);
}
