// SPDX-License-Identifier: MIT
//! USB Attached SCSI wire format. One outstanding command at a time, LUN 0.
//! At SuperSpeed the status and data pipes use stream 1, equal to the IU tag.
//! At High Speed a Ready IU gates the data phase instead.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pipes {
    pub command: u8,
    pub status: u8,
    pub input: u8,
    pub output: u8,
}

fn take<'a>(raw: &mut &'a [u8], len: usize, kind: u8) -> Option<&'a [u8]> {
    let (desc, tail) = raw.split_at_checked(len)?;
    if desc[0] as usize != len || desc[1] != kind {
        return None;
    }
    *raw = tail;
    Some(desc)
}

/// Dedicated default UAS interface only. Do not steal endpoints from
/// composites or change an active BOT alternate. Pipe IDs, not endpoint
/// numbers or descriptor order, determine each endpoint's role.
pub fn layout(mut raw: &[u8], superspeed: bool) -> Option<Pipes> {
    let total = raw.len();
    let config = take(&mut raw, 9, 2)?;
    if u16::from_le_bytes([config[2], config[3]]) as usize != total || config[4] != 1 {
        return None;
    }
    let interface = take(&mut raw, 9, 4)?;
    if interface[3..8] != [0, 4, 8, 6, 0x62] {
        return None;
    }
    let mut pipes = [0; 4];
    let mut exponent = None;
    for _ in 0..4 {
        let endpoint = take(&mut raw, 7, 5)?;
        let addr = endpoint[2];
        let packet = u16::from_le_bytes([endpoint[4], endpoint[5]]);
        if addr & 0x70 != 0
            || addr & 15 == 0
            || pipes.contains(&addr)
            || endpoint[3] != 2
            || packet != if superspeed { 1024 } else { 512 }
        {
            return None;
        }
        let streams = if superspeed {
            let companion = take(&mut raw, 6, 0x30)?;
            if companion[2] > 15 || companion[4..] != [0, 0] {
                return None;
            }
            companion[3]
        } else {
            0
        };
        let usage = take(&mut raw, 4, 0x24)?;
        let id = usage[2];
        if !(1..=4).contains(&id) || usage[3] != 0 || (addr & 128 != 0) != matches!(id, 2 | 3) {
            return None;
        }
        let role = &mut pipes[id as usize - 1];
        if *role != 0 {
            return None;
        }
        *role = addr;
        if id == 1 {
            if streams != 0 {
                return None;
            }
        } else if superspeed {
            // The smallest primary stream array holds four contexts.
            if !(2..=16).contains(&streams) || exponent.is_some_and(|e| e != streams) {
                return None;
            }
            exponent = Some(streams);
        }
    }
    raw.is_empty().then_some(Pipes {
        command: pipes[0],
        status: pipes[1],
        input: pipes[2],
        output: pipes[3],
    })
}

pub fn command(cdb: [u8; 16]) -> [u8; 32] {
    let mut iu = [0; 32];
    iu[0] = 1;
    iu[3] = 1;
    iu[16..].copy_from_slice(&cdb);
    iu
}

#[derive(PartialEq, Debug)]
pub enum Reply {
    ReadReady,
    WriteReady,
    Complete(u8),
}

pub fn reply(iu: &[u8]) -> Option<Reply> {
    if iu.get(1..4)? != [0, 0, 1] {
        return None;
    }
    match iu[0] {
        6 if iu.len() == 4 => Some(Reply::ReadReady),
        7 if iu.len() == 4 => Some(Reply::WriteReady),
        3 if iu.len() >= 16
            && iu[4..6] == [0, 0]
            && u16::from_be_bytes([iu[14], iu[15]]) as usize == iu.len() - 16 =>
        {
            Some(Reply::Complete(iu[6]))
        }
        _ => None,
    }
}

/// Only a matching completion releases tag 1. An interrupted transfer leaves
/// it reserved until the device is detached, including a failed command send.
#[derive(Default)]
pub(super) struct CommandSlot {
    pending: bool,
}

impl CommandSlot {
    pub(super) fn pending(&self) -> bool {
        self.pending
    }

    pub(super) fn begin(&mut self, cdb: [u8; 16]) -> Result<[u8; 32], &'static str> {
        if self.pending {
            return Err("UAS previous command incomplete");
        }
        self.pending = true;
        Ok(command(cdb))
    }

    pub(super) fn ready(&mut self, response: Reply, input: bool) -> Result<(), &'static str> {
        match response {
            Reply::ReadReady if input => Ok(()),
            Reply::WriteReady if !input => Ok(()),
            Reply::Complete(_) => {
                self.pending = false;
                Err("UAS missing data phase")
            }
            _ => Err("UAS wrong data direction"),
        }
    }

    pub(super) fn finish(&mut self, response: Reply) -> Result<u32, &'static str> {
        let Reply::Complete(status) = response else {
            return Err("UAS missing completion");
        };
        self.pending = false;
        if status != 0 {
            return Err("UAS SCSI status");
        }
        Ok(0)
    }
}
