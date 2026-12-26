//! Channels between programs in the guest and AVM (chapter 5.3). There is one,
//! for the clipboard. Its name is that of the SPICE agent, a program that most
//! Linux systems bring along and start as soon as the channel is there.
use super::Transport;
use alloc::{collections::VecDeque, vec::Vec};

const SEVERAL_PORTS: u64 = 1 << 1;
/// Port 0 is a text console, which this device does not have.
const PORT: u32 = 1;
const NAME: &[u8] = b"com.redhat.spice.0";

const CONTROL_RECEIVE: usize = 2;
const CONTROL_SEND: usize = 3;
const RECEIVE: usize = 4;
const SEND: usize = 5;
const QUEUES: usize = 6;

const DEVICE_READY: u16 = 0;
const ADD: u16 = 1;
const PORT_READY: u16 = 3;
const OPEN: u16 = 6;
const PORT_NAME: u16 = 7;

/// Requests handled in one call, and bytes of each.
const BUDGET: usize = 256;
const LARGEST: usize = 64 << 10;
/// Answers that wait for the guest. A driver needs three.
const ANSWERS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) enum Event {
    Opened,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Console {
    pub transport: Transport,
    answers: VecDeque<Vec<u8>>,
    /// Bytes for the program in the guest
    pub outgoing: VecDeque<u8>,
    /// A program in the guest listens.
    open: bool,
}

impl Console {
    pub fn new() -> Self {
        Self {
            transport: Transport::new(SEVERAL_PORTS, QUEUES),
            answers: VecDeque::new(),
            outgoing: VecDeque::new(),
            open: false,
        }
    }

    pub fn read(&mut self, offset: u32, width: u8) -> u32 {
        let mut config = [0; 12];
        config[4] = PORT as u8 + 1; // Largest number of ports
        self.transport.read(offset, width, &config)
    }

    pub fn write(&mut self, offset: u32, width: u8, value: u64) {
        self.transport.write(offset, width, value);
    }

    /// Takes what the guest sends. `ram` is empty as long as the device may not
    /// access memory. Bytes before `Opened` belong to an earlier program.
    pub fn collect(&mut self, ram: &mut [u8], mut each: impl FnMut(Result<&[u8], Event>)) {
        if self.transport.take_restart() {
            self.answers.clear();
            self.set_open(false, &mut each);
        }
        if ram.is_empty() {
            return;
        }
        for _ in 0..BUDGET {
            if self.answers.len() + 2 > ANSWERS {
                break;
            }
            let Some(request) = self.transport.request(CONTROL_SEND, ram) else { break };
            let message = request.data(ram, 8);
            self.transport.finish(CONTROL_SEND, ram, request.head, 0);
            if let Ok(message) = <[u8; 8]>::try_from(message) {
                self.control(message, &mut each);
            }
        }
        for _ in 0..BUDGET {
            let Some(request) = self.transport.request(SEND, ram) else { break };
            let data = request.data(ram, LARGEST);
            self.transport.finish(SEND, ram, request.head, 0);
            if self.open {
                each(Ok(&data));
            }
        }
        // Nobody reads the text console.
        for _ in 0..BUDGET {
            let Some(request) = self.transport.request(1, ram) else { break };
            self.transport.finish(1, ram, request.head, 0);
        }
    }

    pub fn deliver(&mut self, ram: &mut [u8]) {
        if ram.is_empty() {
            return;
        }
        while !self.answers.is_empty() {
            let Some(request) = self.transport.request(CONTROL_RECEIVE, ram) else { break };
            let Some(answer) = self.answers.pop_front() else { break };
            let written = request.answer(ram, &answer);
            self.transport.finish(CONTROL_RECEIVE, ram, request.head, written);
        }
        for _ in 0..BUDGET {
            if self.outgoing.is_empty() {
                break;
            }
            let Some(request) = self.transport.request(RECEIVE, ram) else { break };
            let room = request.write.iter().map(|part| part.len()).sum::<usize>().min(LARGEST);
            let data: Vec<u8> = self.outgoing.drain(..room.min(self.outgoing.len())).collect();
            let written = request.answer(ram, &data);
            self.transport.finish(RECEIVE, ram, request.head, written);
        }
    }

    fn control(&mut self, message: [u8; 8], each: &mut impl FnMut(Result<&[u8], Event>)) {
        let port = u32::from_le_bytes([message[0], message[1], message[2], message[3]]);
        let kind = u16::from_le_bytes([message[4], message[5]]);
        let yes = message[6..] != [0, 0];
        match kind {
            DEVICE_READY if yes => self.answer(ADD, &[]),
            PORT_READY if yes && port == PORT => {
                self.answer(PORT_NAME, NAME);
                self.answer(OPEN, &[]);
            }
            OPEN if port == PORT => self.set_open(yes, each),
            _ => {}
        }
    }

    fn set_open(&mut self, open: bool, each: &mut impl FnMut(Result<&[u8], Event>)) {
        if self.open != open {
            self.outgoing.clear();
            self.open = open;
            each(Err(if open { Event::Opened } else { Event::Closed }));
        }
    }

    fn answer(&mut self, kind: u16, text: &[u8]) {
        let mut message = PORT.to_le_bytes().to_vec();
        message.extend_from_slice(&kind.to_le_bytes());
        message.extend_from_slice(&1u16.to_le_bytes());
        message.extend_from_slice(text);
        self.answers.push_back(message);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{queue::tests::descriptor, tests::start, DEVICE, NOTIFY};
    use super::*;
    use alloc::vec;

    const WRITE: u16 = 2;
    const BUFFER: usize = 0x10000;

    struct Guest {
        console: Console,
        ram: Vec<u8>,
        sent: [u16; QUEUES],
        got: Vec<u8>,
        events: Vec<Event>,
    }

    impl Guest {
        fn new() -> Self {
            let mut console = Console::new();
            start(&mut console.transport, SEVERAL_PORTS);
            Self { console, ram: vec![0; 1 << 17], sent: [0; QUEUES], got: Vec::new(), events: Vec::new() }
        }

        fn offer(&mut self, queue: usize, at: usize, bytes: usize, flags: u16) {
            let (base, slot) = (0x1000 * (queue + 1), self.sent[queue]);
            let index = slot % 8;
            descriptor(&mut self.ram, base + 16 * index as usize, at as u64, bytes as u32, flags, 0);
            let place = base + 0x404 + 2 * index as usize;
            self.ram[place..place + 2].copy_from_slice(&index.to_le_bytes());
            self.sent[queue] += 1;
            self.ram[base + 0x402..base + 0x404].copy_from_slice(&self.sent[queue].to_le_bytes());
            self.console.write(NOTIFY + 4 * queue as u32, 2, 0);
        }

        fn send(&mut self, queue: usize, data: &[u8]) {
            self.ram[BUFFER..BUFFER + data.len()].copy_from_slice(data);
            self.offer(queue, BUFFER, data.len(), 0);
            let (got, events) = (&mut self.got, &mut self.events);
            self.console.collect(&mut self.ram, |news| match news {
                Ok(data) => got.extend_from_slice(data),
                Err(event) => events.push(event),
            });
        }

        fn control(&mut self, port: u8, kind: u16, value: u8) {
            self.send(CONTROL_SEND, &[port, 0, 0, 0, kind as u8, 0, value, 0]);
        }

        fn receive(&mut self, queue: usize, bytes: usize) -> Vec<u8> {
            self.offer(queue, BUFFER, bytes, WRITE);
            self.console.deliver(&mut self.ram);
            let entry = 0x1000 * (queue + 1) + 0x804 + 8 * ((self.sent[queue] as usize - 1) % 8);
            let written = u32::from_le_bytes(self.ram[entry + 4..entry + 8].try_into().unwrap());
            self.ram[BUFFER..BUFFER + written as usize].to_vec()
        }
    }

    #[test]
    fn a_program_finds_the_channel_and_talks() {
        let mut guest = Guest::new();
        assert_eq!(guest.console.read(DEVICE + 4, 4), 2);
        guest.control(0, DEVICE_READY, 1);
        assert_eq!(guest.receive(CONTROL_RECEIVE, 64), [1, 0, 0, 0, 1, 0, 1, 0]);
        guest.control(1, PORT_READY, 1);
        assert_eq!(&guest.receive(CONTROL_RECEIVE, 64)[4..], b"\x07\0\x01\0com.redhat.spice.0");
        assert_eq!(guest.receive(CONTROL_RECEIVE, 64), [1, 0, 0, 0, 6, 0, 1, 0]);
        guest.send(SEND, b"too early");
        guest.control(1, OPEN, 1);
        guest.send(SEND, b"hello");
        assert_eq!((&guest.got[..], &guest.events[..]), (&b"hello"[..], &[Event::Opened][..]));
        guest.console.outgoing.extend(b"welcome");
        assert_eq!(guest.receive(RECEIVE, 4), b"welc");
        assert_eq!(guest.receive(RECEIVE, 9), b"ome");
        guest.console.outgoing.extend(b"never read");
        guest.control(1, OPEN, 0);
        assert!(guest.console.outgoing.is_empty());
        guest.control(1, OPEN, 1);
        guest.console.write(0x14, 1, 0);
        guest.console.collect(&mut [], |news| assert_eq!(news, Err(Event::Closed)));
    }

    #[test]
    fn a_flood_of_messages_stays_small() {
        let mut guest = Guest::new();
        for round in 0..2000u32 {
            guest.control(round as u8 % 3, round as u16 % 9, (round / 9) as u8 & 1);
            guest.send(1, b"text");
        }
        guest.send(CONTROL_SEND, b"short");
        assert!(guest.console.answers.len() <= ANSWERS);
    }
}
