//! One connected process: its bytes, its messages, its memory.
use anyos_std::net::{LxeBuffer, LxeStream};
use anyos_std::{sys, Box, Vec};
use core::sync::atomic::Ordering;
use libwebpage::{Canvas, Connection};
use libwebwire::{Frame, Frames, Report};

/// Pictures follow each other at least this far apart.
const FRAME_MS: u32 = 16;
/// More than this waits only for a program that has stopped reading.
const MOST_WAITING: usize = 16 << 20;
const AGAIN: i32 = -11;

struct Shared(LxeBuffer);

impl Canvas for Shared {
    fn write(&mut self, at: usize, pixels: &[u32]) {
        let words = self.0.words().get(at..).unwrap_or_default();
        words.iter().zip(pixels).for_each(|(word, pixel)| word.store(*pixel, Ordering::Relaxed));
    }
}

/// Goes out in this order.
enum Outgoing {
    Bytes(Vec<u8>),
    /// The zero byte with the descriptor of this many bytes.
    Memory { view: u32, number: u32, bytes: usize },
}

pub struct Client {
    stream: LxeStream,
    connection: Connection,
    frames: Frames,
    outgoing: Vec<Outgoing>,
    stepped: u32,
}

impl Client {
    pub fn new(stream: LxeStream, transport: Option<libwebpage::Broker>, text_only: bool) -> Self {
        Self {
            stream,
            connection: match transport {
                _ if text_only => Connection::text_only().decoding(crate::pictures::DECODER),
                Some(broker) => Connection::with_broker(broker),
                None => Connection::default(),
            },
            frames: Frames::default(),
            outgoing: Vec::new(),
            stepped: sys::uptime_ms(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.connection.is_busy() || !self.outgoing.is_empty()
    }

    /// False when the other side has gone or does not follow the rules.
    pub fn serve(&mut self) -> bool {
        self.try_serve().is_some()
    }

    fn try_serve(&mut self) -> Option<()> {
        self.receive()?;
        let mut frames = Vec::new();
        while let Some(frame) = self.frames.next().ok()? {
            self.connection.receive(&frame, &mut frames).ok()?;
        }
        let now = sys::uptime_ms();
        let passed = now.wrapping_sub(self.stepped);
        if passed >= FRAME_MS {
            self.stepped = now;
            self.connection.step(passed, &mut frames);
        }
        for frame in &frames {
            self.queue(frame)?;
        }
        self.send()
    }

    fn receive(&mut self) -> Option<()> {
        let mut chunk = [0; 16384];
        while self.stream.available()? > 0 {
            match self.stream.read(&mut chunk) {
                count @ 1.. => self.frames.add(&chunk[..count as usize]),
                AGAIN => break,
                _ => return None,
            }
        }
        Some(())
    }

    fn queue(&mut self, frame: &Frame) -> Option<()> {
        let bytes = frame.bytes()?;
        match self.outgoing.last_mut() {
            Some(Outgoing::Bytes(waiting)) => waiting.extend(bytes),
            _ => self.outgoing.push(Outgoing::Bytes(bytes)),
        }
        if let Ok(Some(Report::Memory(memory))) = Report::read(frame) {
            let bytes = libwebpage::bytes(&memory);
            self.outgoing.push(Outgoing::Memory { view: frame.view, number: memory.memory, bytes });
        }
        let waiting = self.outgoing.iter().map(|one| match one {
            Outgoing::Bytes(bytes) => bytes.len(),
            Outgoing::Memory { .. } => 1,
        });
        (waiting.sum::<usize>() <= MOST_WAITING).then_some(())
    }

    fn send(&mut self) -> Option<()> {
        while let Some(first) = self.outgoing.first_mut() {
            match first {
                Outgoing::Bytes(bytes) => {
                    match self.stream.write(bytes) {
                        count @ 1.. => {
                            bytes.drain(..count as usize);
                        }
                        AGAIN => return Some(()),
                        _ => return None,
                    }
                    if !bytes.is_empty() {
                        continue;
                    }
                }
                &mut Outgoing::Memory { view, number, bytes } => {
                    let fd = match self.stream.share_buffer(bytes) {
                        Ok(fd) => fd,
                        Err(AGAIN) => return Some(()),
                        Err(_) => return None,
                    };
                    let memory = LxeBuffer::memory(fd, bytes).ok()?;
                    self.connection.share(view, number, Box::new(Shared(memory)));
                }
            }
            self.outgoing.remove(0);
        }
        Some(())
    }
}
