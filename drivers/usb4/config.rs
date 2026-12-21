// SPDX-License-Identifier: MIT
//! Config-space transport for one reserved DP tunnel. The native host
//! interface is responsible for control-ring delivery, event demultiplexing
//! and rejecting stale topology generations before submitting each frame.
use super::usb4_dp::{Entry, Error, Reservation, Route, Tunnel};

/// One outstanding control packet. Serialized DWORDs and CRC are big endian.
/// A transport must cancel/drain a timed-out request before reusing its tag.
pub trait Control {
    fn exchange(
        &mut self,
        generation: u64,
        kind: u8,
        request: &[u8],
        reply: &mut [u8; 24],
    ) -> Result<(u8, usize), Error>;
    fn millis(&self) -> u64;
    fn wait_one_ms(&mut self);
    fn quarantine(&mut self);
}

fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

pub struct Direct<'a, C> {
    control: &'a mut C,
    generation: u64,
    seq: u32,
    route: Route,
    dp_in: u16,
    dp_out: u16,
    failed: bool,
}

impl<'a, C: Control> Direct<'a, C> {
    /// Capability offsets in the two DP adapter config spaces, in DWORDs.
    /// The caller holds all path and adapter resources through disconnect.
    pub fn reserved(
        control: &'a mut C,
        generation: u64,
        route: Route,
        dp_in: u16,
        dp_out: u16,
    ) -> Result<Self, Error> {
        if [dp_in, dp_out].iter().any(|o| !(1..=0x1ffe).contains(o)) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            control,
            generation,
            seq: 0,
            route,
            dp_in,
            dp_out,
            failed: false,
        })
    }

    pub fn connect(&mut self) -> Result<Tunnel<'_, Self>, Error> {
        Tunnel::activate(self, self.route)
    }

    fn access(&mut self, entry: Entry, write: Option<[u32; 2]>) -> Result<[u32; 2], Error> {
        if self.failed {
            return Err(Error::Cleanup);
        }
        // Never allow this reservation to touch unrelated ports or paths.
        if !self.route.owns(entry)? {
            return Err(Error::Invalid);
        }
        let (route, port, space, offset) = match entry {
            Entry::Path {
                route,
                port,
                offset,
            } => (route, port, 0, offset),
            Entry::Adapter { route, port } => (
                route,
                port,
                1,
                if route == 0 { self.dp_in } else { self.dp_out },
            ),
        };
        let addr = u32::from(offset)
            | (2 << 13)
            | (u32::from(port) << 19)
            | (space << 25)
            | (self.seq << 27);
        self.seq = (self.seq + 1) & 3;
        let mut frame = [0u8; 24];
        frame[4..8].copy_from_slice(&(route as u32).to_be_bytes());
        frame[8..12].copy_from_slice(&addr.to_be_bytes());
        let (kind, tx, rx) = if let Some([a, b]) = write {
            frame[12..16].copy_from_slice(&a.to_be_bytes());
            frame[16..20].copy_from_slice(&b.to_be_bytes());
            (2, 20, 12)
        } else {
            (1, 12, 20)
        };
        let crc = crc32c(&frame[..tx]);
        frame[tx..tx + 4].copy_from_slice(&crc.to_be_bytes());
        let mut reply = [0; 24];
        let (reply_kind, len) =
            self.control
                .exchange(self.generation, kind, &frame[..tx + 4], &mut reply)?;
        frame[0] = 0x80;
        if reply_kind != kind
            || len != rx + 4
            || reply[..8] != frame[..8]
            // The response identifies the sender's upstream port. Check
            // every other field, including sequence, and CRC the original.
            || (u32::from_be_bytes(reply[8..12].try_into().unwrap()) ^ addr) & !(63 << 19) != 0
            || reply[rx..rx + 4] != crc32c(&reply[..rx]).to_be_bytes()
        {
            return Err(Error::Verify);
        }
        Ok(if rx == 20 {
            [
                u32::from_be_bytes(reply[12..16].try_into().unwrap()),
                u32::from_be_bytes(reply[16..20].try_into().unwrap()),
            ]
        } else {
            [0; 2]
        })
    }
}

impl<C: Control> Reservation for Direct<'_, C> {
    fn read(&mut self, entry: Entry) -> Result<[u32; 2], Error> {
        self.access(entry, None)
    }
    fn write(&mut self, entry: Entry, words: [u32; 2]) -> Result<(), Error> {
        self.access(entry, Some(words)).map(|_| ())
    }
    fn millis(&self) -> u64 {
        self.control.millis()
    }
    fn wait_one_ms(&mut self) {
        self.control.wait_one_ms();
    }
    fn quarantine(&mut self) {
        self.failed = true;
        self.control.quarantine();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[derive(Default)]
    struct Bus {
        words: BTreeMap<(u8, u32), [u8; 8]>,
        count: usize,
        fault: u8,
    }
    impl Control for Bus {
        fn millis(&self) -> u64 {
            0
        }
        fn wait_one_ms(&mut self) {}
        fn quarantine(&mut self) {
            panic!("unexpected quarantine")
        }
        fn exchange(
            &mut self,
            g: u64,
            kind: u8,
            tx: &[u8],
            rx: &mut [u8; 24],
        ) -> Result<(u8, usize), Error> {
            assert_eq!(g, 42);
            let payload = tx.len() - 4;
            assert_eq!(tx[payload..], crc32c(&tx[..payload]).to_be_bytes());
            let addr = u32::from_be_bytes(tx[8..12].try_into().unwrap());
            assert_eq!(addr >> 27, self.count as u32 & 3);
            assert_eq!(addr >> 13 & 63, 2);
            self.count += 1;
            let key = (tx[7], addr & 0x7ffffff);
            let data = self.words.entry(key).or_default();
            rx[..12].copy_from_slice(&tx[..12]);
            rx[0] = 0x80;
            let upstream = if tx[7] == 5 { 3 } else { 0 };
            rx[8..12].copy_from_slice(&((addr & !(63 << 19)) | (upstream << 19)).to_be_bytes());
            let n = if kind == 1 {
                assert_eq!(payload, 12);
                rx[12..20].copy_from_slice(data);
                20
            } else {
                assert_eq!(kind, 2);
                data.copy_from_slice(&tx[12..20]);
                12
            };
            if self.fault == 1 {
                rx[8] ^= 8;
            }
            let crc = crc32c(&rx[..n]);
            rx[n..n + 4].copy_from_slice(&crc.to_be_bytes());
            if self.fault == 2 {
                rx[n] ^= 1;
            }
            Ok((kind, n + 4))
        }
    }
    fn route() -> Route {
        Route {
            source: 2,
            downstream: 5,
            upstream: 3,
            sink: 7,
            video: 31,
            aux_out: 32,
            aux_in: 33,
            credits: [4, 5, 6, 7],
        }
    }
    #[test]
    fn roundtrip() {
        assert_eq!(crc32c(b"123456789"), 0xe3069283);
        let mut bus = Bus::default();
        let mut cfg = Direct::reserved(&mut bus, 42, route(), 0x20, 0x24).unwrap();
        cfg.connect().unwrap().disconnect().unwrap();
        assert_eq!(bus.words.len(), 8);
        assert!(bus.words.values().all(|w| *w == [0; 8]));
        assert!(bus.words.contains_key(&(5, 0x02384024)));
        assert!(bus.words.contains_key(&(0, 0x00104012)));
    }
    #[test]
    fn reject_other_paths_wrong_sequence_and_crc() {
        for fault in [1, 2] {
            let mut bus = Bus {
                fault,
                ..Default::default()
            };
            let mut cfg = Direct::reserved(&mut bus, 42, route(), 32, 36).unwrap();
            assert_eq!(
                cfg.read(Entry::Adapter { route: 0, port: 6 }),
                Err(Error::Invalid)
            );
            assert!(matches!(cfg.connect(), Err(Error::Verify)));
            assert_eq!(bus.count, 1);
        }
    }
}
