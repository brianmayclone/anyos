//! Cuts a stream of bytes into messages.
use crate::Broken;
use alloc::vec::Vec;

/// Length, kind, flags, view and task, the smallest byte first.
pub const HEADER: usize = 16;
/// The longest content. Larger things come in parts with the same task.
pub const LONGEST: usize = 1 << 20;
/// Flag: answers the task of the other side with this number.
pub const ANSWER: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: u16,
    pub flags: u16,
    pub view: u32,
    pub task: u32,
    pub content: Vec<u8>,
}

impl Frame {
    /// None if the content is too long for one message.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        if self.content.len() > LONGEST {
            return None;
        }
        let mut out = Vec::with_capacity(HEADER + self.content.len());
        out.extend((self.content.len() as u32).to_le_bytes());
        out.extend(self.kind.to_le_bytes());
        out.extend(self.flags.to_le_bytes());
        out.extend(self.view.to_le_bytes());
        out.extend(self.task.to_le_bytes());
        out.extend(&self.content);
        Some(out)
    }
}

/// Collects what arrives until a message is complete.
#[derive(Default)]
pub struct Frames {
    waiting: Vec<u8>,
    read: usize,
}

impl Frames {
    pub fn add(&mut self, bytes: &[u8]) {
        self.waiting.drain(..self.read);
        self.read = 0;
        self.waiting.extend(bytes);
    }

    /// The next complete message. After an error the connection is lost,
    /// because nobody knows where the next message begins.
    pub fn next(&mut self) -> Result<Option<Frame>, Broken> {
        let rest = &self.waiting[self.read..];
        let Some(head) = rest.first_chunk::<HEADER>() else { return Ok(None) };
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let length = number(0) as usize;
        if length > LONGEST {
            return Err(Broken);
        }
        let Some(content) = rest.get(HEADER..HEADER + length) else { return Ok(None) };
        let frame = Frame {
            kind: number(4) as u16,
            flags: (number(4) >> 16) as u16,
            view: number(8),
            task: number(12),
            content: content.to_vec(),
        };
        self.read += HEADER + length;
        Ok(Some(frame))
    }
}
