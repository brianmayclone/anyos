// SPDX-License-Identifier: MIT
//! USB Remote NDIS 1.0, connectionless Ethernet. Offsets in query
//! completions and data messages are relative to byte 8 of each message.
extern crate alloc;
use alloc::vec::Vec;

const INIT: u32 = 2;
const QUERY: u32 = 4;
const SET: u32 = 5;
const MAC: u32 = 0x01010102;
const FILTER: u32 = 0x0001010e;
const MEDIA: u32 = 0x00010114;
const HEADER: usize = 44;

fn word(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn payload(data: &[u8], offset: u32, len: u32, min: usize) -> Option<&[u8]> {
    let start = 8usize.checked_add(offset as usize)?;
    if start < min {
        return None;
    }
    data.get(start..start.checked_add(len as usize)?)
}

pub struct Transport {
    pub mac: [u8; 6],
    limit: usize,
    alignment: usize,
}

impl Transport {
    pub fn negotiate(mut exchange: impl FnMut(&[u8]) -> Option<Vec<u8>>) -> Option<Self> {
        let mut rpc = |words: &[u32]| {
            let mut msg = [0; 32];
            for (slot, value) in msg.chunks_exact_mut(4).zip(words) {
                slot.copy_from_slice(&value.to_le_bytes());
            }
            let mut reply = exchange(&msg[..words.len() * 4])?;
            let n = word(&reply, 4)? as usize;
            if n > reply.len()
                || n < 16
                || word(&reply, 0)? != words[0] | 0x80000000
                || word(&reply, 8)? != words[2]
                || word(&reply, 12)? != 0
            {
                return None;
            }
            reply.truncate(n);
            Some(reply)
        };
        let init = rpc(&[INIT, 24, 1, 1, 0, 4096])?;
        if init.len() < 52
            || word(&init, 16)? != 1
            || word(&init, 24)? & 1 == 0
            || word(&init, 28)? != 0
            || word(&init, 32)? == 0
        {
            return None;
        }
        let limit = (word(&init, 36)? as usize).min(4096);
        let alignment = 1usize.checked_shl(word(&init, 40)?)?;
        if alignment > 128 || limit < HEADER.next_multiple_of(alignment) + 1514 {
            return None;
        }
        let address = rpc(&[QUERY, 28, 2, MAC, 0, 0, 0])?;
        let mac: [u8; 6] = payload(&address, word(&address, 20)?, word(&address, 16)?, 24)?
            .try_into()
            .ok()?;
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return None;
        }
        let state = rpc(&[QUERY, 28, 3, MEDIA, 0, 0, 0])?;
        if payload(&state, word(&state, 20)?, word(&state, 16)?, 24)? != [0; 4] {
            return None;
        }
        // Directed, all multicast and broadcast. No promiscuous mode.
        rpc(&[SET, 32, 4, FILTER, 4, 20, 0, 0x0d])?;
        Some(Self {
            mac,
            limit,
            alignment,
        })
    }
    pub fn encode(&self, frame: &[u8], mps: usize, buf: &mut [u8]) -> Option<usize> {
        if !(14..=1518).contains(&frame.len()) || mps == 0 {
            return None;
        }
        let start = HEADER.next_multiple_of(self.alignment);
        let size = start + frame.len();
        let transfer = size + usize::from(size % mps == 0 && size < self.limit);
        if transfer > self.limit {
            return None;
        }
        let msg = buf.get_mut(..transfer)?;
        msg.fill(0);
        msg[0] = 1;
        msg[4..8].copy_from_slice(&(size as u32).to_le_bytes());
        msg[8..12].copy_from_slice(&((start - 8) as u32).to_le_bytes());
        msg[12..16].copy_from_slice(&(frame.len() as u32).to_le_bytes());
        msg[start..size].copy_from_slice(frame);
        Some(transfer)
    }
    pub fn decode(mut data: &[u8], mut push: impl FnMut(&[u8])) -> Option<()> {
        while !data.is_empty() && data != [0] {
            let size = word(data, 4)? as usize;
            let msg = data.get(..size)?;
            if word(msg, 0)? != 1 || msg.len() < HEADER {
                return None;
            }
            let frame = payload(msg, word(msg, 8)?, word(msg, 12)?, HEADER)?;
            if !(14..=1518).contains(&frame.len()) {
                return None;
            }
            push(frame);
            data = &data[size..];
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_packets_and_offsets() {
        let mut buf = [0xff; 4096];
        let t = Transport {
            mac: [2; 6],
            limit: 4096,
            alignment: 4,
        };
        let n = t.encode(&[9; 468], 512, &mut buf).unwrap();
        assert_eq!(n, 513);
        let mut count = 0;
        Transport::decode(&buf[..n], |pkt| {
            assert_eq!(pkt, [9; 468]);
            count += 1;
        })
        .unwrap();
        Transport::decode(&[&buf[..512], &buf[..512]].concat(), |_| count += 1).unwrap();
        assert_eq!(count, 3);
        for i in 1..512 {
            assert!(Transport::decode(&buf[..i], |_| panic!()).is_none());
        }
        for offset in [0u32, 35, 37, u32::MAX] {
            buf[8..12].copy_from_slice(&offset.to_le_bytes());
            assert!(Transport::decode(&buf[..n], |_| panic!()).is_none());
        }
    }
    #[test]
    fn reject_invalid_completion() {
        for index in [0, 4, 8, 12, 16, 24, 28, 32, 36, 40] {
            let mut calls = 0;
            assert!(Transport::negotiate(|_| {
                calls += 1;
                let mut reply: [u32; 13] = [0x80000002, 52, 1, 0, 1, 0, 1, 0, 1, 4096, 2, 0, 0];
                reply[index / 4] ^= if index == 40 {
                    128
                } else if index == 36 {
                    4096
                } else {
                    1
                };
                Some(reply.into_iter().flat_map(u32::to_le_bytes).collect())
            })
            .is_none());
            assert_eq!(calls, 1);
        }
    }
}
