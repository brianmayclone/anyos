//! The sockets of UHCI, OHCI and EHCI controllers, of any number of them.
//! xHCI has its own way, because it gives out the addresses itself.

mod socket;

use super::route::Routes;
use super::{hub, ControllerType, UsbSpeed};
use crate::arch::x86::pit::delay_ms;
use crate::sync::spinlock::Spinlock;
use alloc::sync::Arc;
use alloc::vec::Vec;
use socket::Socket;

/// What one type of controller does. `port` counts from 0.
pub(super) trait Sockets {
    /// Something is plugged in, and this has changed since the last call.
    /// None if the controller does not work.
    fn look(&self, port: u8) -> Option<(bool, bool)>;
    /// None if the device does not answer or belongs to another controller
    fn reset(&self, port: u8) -> Option<UsbSpeed>;
    /// Nothing reaches the device any more until the next reset.
    fn disable(&self, port: u8);
}

/// The controllers of one type. They are never removed.
pub(super) struct Hosts<T>(Spinlock<Vec<Arc<T>>>);

impl<T> Hosts<T> {
    pub(super) const fn new() -> Self {
        Self(Spinlock::new(Vec::new()))
    }
    pub(super) fn get(&self, index: u8) -> Option<Arc<T>> {
        self.0.lock().get(usize::from(index)).cloned()
    }
    /// The controller of this device
    pub(super) fn of(&self, address: u8) -> Option<Arc<T>> {
        let route = ROUTES.lock().of(address)?;
        self.get(route.host)
    }
    pub(super) fn any(&self, test: impl Fn(&T) -> bool) -> bool {
        self.0.lock().iter().any(|h| test(h))
    }
    /// Returns its index
    pub(super) fn add(&self, host: T) -> u8 {
        let mut hosts = self.0.lock();
        hosts.push(Arc::new(host));
        hosts.len() as u8 - 1
    }
}

pub(super) static ROUTES: Spinlock<Routes> = Spinlock::new(Routes::new());

/// Sockets of one controller. `first` is the number of the first one among all
/// controllers of this type, as shown to the user.
struct Row {
    kind: ControllerType,
    host: u8,
    first: u8,
    sockets: Vec<Socket>,
}
static ROWS: Spinlock<Vec<Row>> = Spinlock::new(Vec::new());

/// Numbers from 128 belong to devices behind hubs.
pub(super) fn add(kind: ControllerType, host: u8, ports: u8) -> bool {
    let mut rows = ROWS.lock();
    let first = 1 + rows.iter().filter(|r| r.kind == kind).map(|r| r.sockets.len()).sum::<usize>();
    if first + usize::from(ports) > 128 {
        return false;
    }
    rows.push(Row { kind, host, first: first as u8, sockets: alloc::vec![Socket::default(); ports.into()] });
    true
}

/// Look at all sockets of one type. Only the USB thread and the start do that,
/// one after the other. No lock is held while a device is set up.
pub(super) fn poll<T: Sockets>(kind: ControllerType, hosts: &Hosts<T>) {
    let count = ROWS.lock().len();
    for index in 0..count {
        let (host_index, first, ports) = {
            let rows = ROWS.lock();
            let row = &rows[index];
            if row.kind != kind {
                continue;
            }
            (row.host, row.first, row.sockets.len() as u8)
        };
        let Some(host) = hosts.get(host_index) else { continue };
        for port in 0..ports {
            let Some((connected, changed)) = host.look(port) else { break };
            // The clock runs at 1000 Hz, see poll_thread().
            let now_ms = crate::arch::hal::timer_current_ticks();
            let (step, greets) = {
                let socket = &mut ROWS.lock()[index].sockets[usize::from(port)];
                (socket.see(connected, changed, now_ms), socket.greets())
            };
            let number = first + port;
            if step.remove {
                hub::detach(number, kind);
            }
            if !step.attach {
                continue;
            }
            // USB 2.0, 7.1.7.3: the plug has to rest for 100 ms.
            delay_ms(100);
            let Some(speed) = host.reset(port) else {
                ROWS.lock()[index].sockets[usize::from(port)].not_ready();
                continue;
            };
            delay_ms(10);
            ROUTES.lock().root(host_index);
            let mut again = || host.reset(port) == Some(speed);
            match hub::enumerate_port(kind, 0, number, speed, greets.then_some(&mut again)) {
                Ok(_) => ROWS.lock()[index].sockets[usize::from(port)].attached(),
                Err(e) => {
                    crate::serial_println!("  USB: {:?} port {}: {}", kind, number, e);
                    // It may listen to an address that another device gets later.
                    host.disable(port);
                }
            }
        }
    }
}
