//! The thread for lent devices. It starts with the first one, and the system
//! takes all of them back when it ends, however that happens.
use super::{Lender, Loan, News, Order, Progress, Speed, State};
use crate::vm::{crew, mailbox::Mailbox};
use alloc::{format, vec::Vec};
use anyos_std::{ipc, process, sys};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use libavm::usb;

const STACK: usize = 256 * 1024;
/// While something moves, while a device has nothing to say, and otherwise
const FAST_MS: u32 = 1;
const SLOW_MS: u32 = 4;
const REST_MS: u32 = 100;
/// Time after the last answer in which the next one is probably near
const NEAR_MS: u32 = 50;

/// Orders, news and the machine that both belong to
struct Content {
    orders: Vec<Order>,
    news: Vec<News>,
    machine: u32,
}

static BOX: Mailbox<Content> = Mailbox::new(Content { orders: Vec::new(), news: Vec::new(), machine: 0 });
static RUNS: AtomicBool = AtomicBool::new(false);
static NEWS: AtomicBool = AtomicBool::new(false);
static CHANNEL: AtomicU32 = AtomicU32::new(0);

impl Loan for usb::Loan {
    fn ask(number: u32) -> Option<Self> {
        usb::Loan::ask(number)
    }
    fn state(&self) -> State {
        match usb::Loan::state(self) {
            usb::State::Waiting => State::Waiting,
            usb::State::Gone => State::Gone,
            usb::State::Ready(speed) => State::Ready(match speed {
                usb::Speed::Low => Speed::Low,
                usb::Speed::Full => Speed::Full,
                usb::Speed::High => Speed::High,
                usb::Speed::Super => Speed::Super,
            }),
        }
    }
    fn control(&self, setup: [u8; 8], data: &[u8]) -> Result<(), Progress> {
        usb::Loan::control(self, setup, data).map_err(progress)
    }
    fn send(&self, endpoint: u8, data: &[u8]) -> Result<(), Progress> {
        usb::Loan::send(self, endpoint, data).map_err(progress)
    }
    fn receive(&self, endpoint: u8, length: usize) -> Result<(), Progress> {
        usb::Loan::receive(self, endpoint, length).map_err(progress)
    }
    fn progress(&self, endpoint: u8, out: &mut [u8]) -> Progress {
        progress(usb::Loan::progress(self, endpoint, out))
    }
    fn cancel(&self, endpoint: u8) {
        usb::Loan::cancel(self, endpoint)
    }
    fn reset(&self) {
        usb::Loan::reset(self)
    }
}

fn progress(progress: usb::Progress) -> Progress {
    match progress {
        usb::Progress::Waiting => Progress::Waiting,
        usb::Progress::Done(bytes) => Progress::Done(bytes),
        usb::Progress::Refused => Progress::Refused,
        usb::Progress::Failed => Progress::Failed,
    }
}

/// Holds the thread, if one is needed, for all starts of a machine.
#[derive(Default)]
pub struct Worker(Option<process::Thread>);

impl Worker {
    /// Hand a device of the computer to the guest, or take it back.
    pub fn lend(&mut self, number: u32, lend: bool) {
        if self.0.is_none() {
            if !lend || !self.start() {
                return;
            }
        }
        order([if lend { Order::Lend(number) } else { Order::Back(number) }]);
    }

    fn start(&mut self) -> bool {
        let channel = ipc::evt_chan_create(&format!("avm-usb-{}", process::getpid()));
        if channel == 0 || channel == u32::MAX {
            return false;
        }
        CHANNEL.store(channel, Release);
        RUNS.store(true, Release);
        self.0 = process::Thread::spawn_with_stack(serve, STACK, "avm-usb").ok();
        if self.0.is_none() {
            RUNS.store(false, Release);
            ipc::evt_chan_destroy(CHANNEL.swap(0, AcqRel));
        }
        self.0.is_some()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(thread) = self.0.take() {
            RUNS.store(false, Release);
            wake();
            thread.join();
            ipc::evt_chan_destroy(CHANNEL.swap(0, AcqRel));
        }
    }
}

fn wake() {
    ipc::evt_chan_emit(CHANNEL.load(Acquire), &[1, 0, 0, 0, 0]);
}

pub(in crate::vm) fn order(orders: impl IntoIterator<Item = Order>) {
    let mut orders = orders.into_iter().peekable();
    if orders.peek().is_some() {
        BOX.open(|content| content.orders.extend(orders));
        wake();
    }
}

/// Forget what the last machine wanted, but keep its devices for this one.
pub(in crate::vm) fn new_machine() {
    BOX.open(|content| {
        content.machine += 1;
        content.news.clear();
        content.orders.retain(|o| !matches!(o, Order::Do(..)));
        content.orders.push(Order::NewMachine);
        NEWS.store(false, Release);
    });
    if RUNS.load(Acquire) {
        wake();
    }
}

pub(in crate::vm) fn news() -> Vec<News> {
    if !NEWS.load(Acquire) {
        return Vec::new();
    }
    BOX.open(|content| {
        NEWS.store(false, Release);
        core::mem::take(&mut content.news)
    })
}

fn serve() {
    let channel = CHANNEL.load(Acquire);
    let events = ipc::evt_chan_subscribe(channel, 0);
    let mut lender = Lender::<usb::Loan>::new();
    let mut last = sys::uptime_ms();
    while RUNS.load(Acquire) {
        let (orders, machine) = BOX.open(|content| (core::mem::take(&mut content.orders), content.machine));
        let mut moved = !orders.is_empty();
        let news = lender.step(orders);
        if !news.is_empty() {
            moved = true;
            // Not for a machine that came in the meantime.
            let sent = BOX.open(|content| {
                let same = content.machine == machine;
                if same {
                    content.news.extend(news);
                    NEWS.store(true, Release);
                }
                same
            });
            if sent {
                crew::ring(|| NEWS.load(Acquire));
            }
        }
        let now = sys::uptime_ms();
        if moved {
            last = now;
        }
        let time = match lender.busy() {
            true if now.wrapping_sub(last) < NEAR_MS => FAST_MS,
            true => SLOW_MS,
            false => REST_MS,
        };
        ipc::evt_chan_wait(channel, events, time);
        while ipc::evt_chan_poll(channel, events, &mut [0; 5]) {}
    }
    ipc::evt_chan_unsubscribe(channel, events);
}
