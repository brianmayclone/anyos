//! One follow-up per NVMe inventory, including scans with cached values.
//! The thermal call can also read SMBus devices, so keep it off the UI thread.
use super::{inventory, model::Hardware, ui, Device, Manager, Rc, RefCell};
use anyos_std::{process::Thread, sys};
use core::sync::atomic::{AtomicI32, Ordering};

// One worker at a time. Disk numbers occupy the entire u8 range.
const EMPTY: i32 = i32::MIN;
static VALUES: [AtomicI32; 256] = [const { AtomicI32::new(EMPTY) }; 256];

fn read() {
    for s in sys::thermal_read(64) {
        if s.src_type == 6 {
            VALUES[s.src_id as usize].store(s.temp_x10, Ordering::Release);
        }
    }
}

#[derive(Default)]
pub(super) struct FollowUp {
    owner: u64,
    timer: u32,
    worker: Option<Thread>,
    requested: bool,
    discard: bool,
    ready: bool,
}

impl FollowUp {
    pub fn bind(&mut self, state: &Rc<RefCell<Manager>>) {
        self.owner = Rc::as_ptr(state) as u64;
    }

    pub fn schedule(&mut self, devices: &[Device]) {
        self.ready = false;
        self.discard = self.worker.is_some();
        self.requested = devices.iter().any(|d| {
            // VMD can hide the PCI function. Disk transport 7 is native
            // NVMe, distinct from NVMe/TCP (6).
            d.transport == Some(7)
                || matches!(
                    d.hardware,
                    Some(Hardware::Pci {
                        class: [1, 8, 2],
                        ..
                    })
                )
        });
        self.stop_timer();
        if self.owner != 0 && (self.requested || self.discard) {
            self.timer = ui::set_timer_raw(100, tick, self.owner);
        }
    }

    fn stop_timer(&mut self) {
        if self.timer != 0 {
            ui::kill_timer(core::mem::take(&mut self.timer));
        }
    }

    pub fn close(&mut self) {
        self.stop_timer();
        self.owner = 0;
        self.ready = false;
        if let Some(worker) = self.worker.take() {
            // Dropping a running thread waits for it. The process is exiting.
            worker.detach();
        }
    }

    fn advance(&mut self) -> bool {
        if let Some(worker) = &mut self.worker {
            if worker.try_join().is_none() {
                return false;
            }
            self.worker = None;
            self.ready = !self.discard;
        }
        if core::mem::take(&mut self.requested) {
            self.discard = false;
            for value in &VALUES {
                value.store(EMPTY, Ordering::Relaxed);
            }
            self.worker = Thread::spawn(read, "nvme-sensors").ok();
        }
        if self.worker.is_none() {
            self.stop_timer();
        }
        self.ready && VALUES.iter().any(|v| v.load(Ordering::Acquire) != EMPTY)
    }

    // Merge only after populate() has saved selection and expansion by key.
    pub fn merge(&mut self, devices: &mut alloc::vec::Vec<Device>) -> bool {
        if !core::mem::take(&mut self.ready) {
            return false;
        }
        let mut added = false;
        for (disk, value) in VALUES.iter().enumerate() {
            let temp_x10 = value.load(Ordering::Acquire);
            if temp_x10 == EMPTY {
                continue;
            }
            let sensor = sys::ThermalEntry {
                src_type: 6,
                src_id: disk as u8,
                temp_x10,
            };
            let Some(row) = inventory::temperature(sensor) else {
                continue;
            };
            if let Some(old) = devices.iter_mut().find(|d| d.key == row.key) {
                *old = row;
            } else {
                devices.push(row);
                added = true;
            }
        }
        added
    }
}

extern "C" fn tick(id: u32, _: u32, owner: u64) {
    // main retains the Rc through ui::run(). Timer callbacks run on this
    // thread only, even when a cancelled tick is already in the event batch.
    let state = unsafe { &*(owner as *const RefCell<Manager>) };
    let Ok(mut m) = state.try_borrow_mut() else {
        return;
    };
    if m.sensors.timer == id && m.sensors.advance() {
        m.populate(false);
    }
}
