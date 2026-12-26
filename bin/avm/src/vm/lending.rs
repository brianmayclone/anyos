//! USB devices of the computer in the hands of the guest. The controller of the
//! guest (`xhci.rs`) leaves requests, and one thread (`lending/worker.rs`)
//! carries them out, piece by piece and without waiting for any of them.
use super::xhci::device::{Answer, Ask, Speed};
use alloc::{collections::VecDeque, vec::Vec};

#[cfg(not(target_os = "linux"))]
mod worker;
#[cfg(not(target_os = "linux"))]
pub use worker::Worker;
#[cfg(not(target_os = "linux"))]
pub(super) use worker::{news, new_machine, order};

/// Longest piece of a transfer
const PIECE: usize = 64 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Order {
    Lend(u32),
    Back(u32),
    /// The machine starts anew and knows of nothing.
    NewMachine,
    /// Request with its number for a device
    Do(u32, u64, Ask),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum News {
    Here(u32, Speed),
    Gone(u32),
    Answer(u64, Answer),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Waiting,
    Ready(Speed),
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    Waiting,
    Done(usize),
    Refused,
    Failed,
}

impl Progress {
    fn answer(self) -> Answer {
        if self == Self::Refused { Answer::Refused } else { Answer::Failed }
    }
}

/// A device on loan. It has one transfer per endpoint at a time.
trait Loan: Sized {
    /// Ask for a device. None if that is not possible at all.
    fn ask(number: u32) -> Option<Self>;
    fn state(&self) -> State;
    fn control(&self, setup: [u8; 8], data: &[u8]) -> Result<(), Progress>;
    fn send(&self, endpoint: u8, data: &[u8]) -> Result<(), Progress>;
    fn receive(&self, endpoint: u8, length: usize) -> Result<(), Progress>;
    fn progress(&self, endpoint: u8, out: &mut [u8]) -> Progress;
    fn cancel(&self, endpoint: u8);
    fn reset(&self);
}

struct Transfer {
    id: u64,
    endpoint: u8,
    /// All that is to be sent, or what has arrived
    data: Vec<u8>,
    input: bool,
    /// Bytes of the whole transfer, those behind it, and of the present piece
    length: usize,
    done: usize,
    piece: usize,
    /// The answer describes the parts of the device.
    parts: bool,
}

/// Fast drives offer a second protocol (UAS), which needs several transfers at
/// once on one endpoint. Without its name the guest takes the other one. The
/// answer may end anywhere.
fn hide_uas(mut data: &mut [u8]) {
    while data.len() >= 2 {
        let length = (data[0] as usize).max(2).min(data.len());
        let (part, rest) = data.split_at_mut(length);
        if part.len() >= 9 && part[1] == 4 && part[3] != 0 && part[5..8] == [8, 6, 0x62] {
            part[5..8].copy_from_slice(&[0xff, 0, 0]);
        }
        data = rest;
    }
}

impl Transfer {
    fn new(id: u64, endpoint: u8, input: bool, length: usize, data: Vec<u8>) -> Self {
        Self { id, endpoint, data, input, length, done: 0, piece: 0, parts: false }
    }

    fn next(&mut self, loan: &impl Loan) -> Result<(), Progress> {
        self.piece = (self.length - self.done).min(PIECE);
        if self.input {
            loan.receive(self.endpoint, self.piece)
        } else {
            loan.send(self.endpoint, &self.data[self.done..self.done + self.piece])
        }
    }

    fn result(&mut self) -> Answer {
        if self.parts {
            hide_uas(&mut self.data);
        }
        if self.input { Answer::Received(core::mem::take(&mut self.data)) } else { Answer::Sent(self.done) }
    }

    /// The answer, once there is one
    fn look(&mut self, loan: &impl Loan, room: &mut [u8]) -> Option<Answer> {
        loop {
            let room = if self.input { &mut room[..self.piece] } else { &mut [] };
            let bytes = match loan.progress(self.endpoint, room) {
                Progress::Waiting => return None,
                Progress::Done(bytes) if bytes <= self.piece => bytes,
                other => return Some(other.answer()),
            };
            if self.input {
                self.data.extend_from_slice(&room[..bytes]);
            }
            self.done += bytes;
            if bytes < self.piece || self.done == self.length {
                return Some(self.result());
            }
            if let Err(error) = self.next(loan) {
                return Some(error.answer());
            }
        }
    }
}

struct Device<L> {
    number: u32,
    loan: L,
    /// The guest knows of it.
    known: bool,
    asks: VecDeque<(u64, Ask)>,
    running: Vec<Transfer>,
}

impl<L: Loan> Device<L> {
    fn drop_all(&mut self, mut each: impl FnMut(u64)) {
        for transfer in self.running.drain(..) {
            self.loan.cancel(transfer.endpoint);
            each(transfer.id);
        }
    }

    /// Returns false if the device is gone.
    fn step(&mut self, room: &mut [u8], news: &mut Vec<News>) -> bool {
        let speed = match self.loan.state() {
            State::Gone => return false,
            State::Waiting => return true,
            State::Ready(speed) => speed,
        };
        if !self.known {
            self.known = true;
            news.push(News::Here(self.number, speed));
        }
        while let Some((id, ask)) = self.asks.pop_front() {
            let (transfer, started) = match ask {
                Ask::Reset => {
                    self.drop_all(|id| news.push(News::Answer(id, Answer::Failed)));
                    self.loan.reset();
                    // The rest follows when it is back.
                    return true;
                }
                Ask::Cancel(id) => {
                    if let Some(at) = self.running.iter().position(|t| t.id == id) {
                        self.loan.cancel(self.running.swap_remove(at).endpoint);
                    }
                    continue;
                }
                // The system did that when the device refused.
                Ask::Clear { .. } => continue,
                Ask::Control { setup, data } => {
                    let length = u16::from_le_bytes([setup[6], setup[7]]) as usize;
                    let started = self.loan.control(setup, &data);
                    let mut transfer = Transfer::new(id, 0, setup[0] & 0x80 != 0, length, data);
                    transfer.piece = length;
                    // Description of a configuration, also at another speed
                    transfer.parts = setup[..2] == [0x80, 6] && matches!(setup[3], 2 | 7);
                    (transfer, started)
                }
                Ask::Send { endpoint, data } => {
                    let mut transfer = Transfer::new(id, endpoint, false, data.len(), data);
                    let started = transfer.next(&self.loan);
                    (transfer, started)
                }
                Ask::Receive { endpoint, length } => {
                    let mut transfer = Transfer::new(id, endpoint, true, length, Vec::new());
                    let started = transfer.next(&self.loan);
                    (transfer, started)
                }
            };
            match started {
                Ok(()) => self.running.push(transfer),
                Err(error) => news.push(News::Answer(id, error.answer())),
            }
        }
        let loan = &self.loan;
        self.running.retain_mut(|transfer| match transfer.look(loan, room) {
            Some(answer) => {
                news.push(News::Answer(transfer.id, answer));
                false
            }
            None => true,
        });
        true
    }
}

struct Lender<L> {
    devices: Vec<Device<L>>,
    room: Vec<u8>,
}

impl<L: Loan> Lender<L> {
    fn new() -> Self {
        Self { devices: Vec::new(), room: alloc::vec![0; PIECE] }
    }

    fn step(&mut self, orders: Vec<Order>) -> Vec<News> {
        let mut news = Vec::new();
        for order in orders {
            match order {
                Order::Lend(number) if self.devices.iter().any(|d| d.number == number) => {}
                Order::Lend(number) => match L::ask(number) {
                    Some(loan) => {
                        let (asks, running) = (VecDeque::new(), Vec::new());
                        self.devices.push(Device { number, loan, known: false, asks, running });
                    }
                    None => news.push(News::Gone(number)),
                },
                Order::Back(number) => {
                    self.devices.retain(|d| d.number != number);
                    news.push(News::Gone(number));
                }
                Order::NewMachine => {
                    for device in self.devices.iter_mut() {
                        device.asks.clear();
                        device.drop_all(|_| {});
                        if core::mem::take(&mut device.known) {
                            device.loan.reset();
                        }
                    }
                }
                Order::Do(number, id, ask) => match self.devices.iter_mut().find(|d| d.number == number) {
                    Some(device) => device.asks.push_back((id, ask)),
                    None => news.push(News::Answer(id, Answer::Failed)),
                },
            }
        }
        let room = &mut self.room;
        self.devices.retain_mut(|device| {
            let there = device.step(room, &mut news);
            if !there {
                news.push(News::Gone(device.number));
            }
            there
        });
        news
    }

    fn busy(&self) -> bool {
        self.devices.iter().any(|d| !d.running.is_empty() || !d.asks.is_empty() || !d.known)
    }
}

#[cfg(test)]
mod tests;
