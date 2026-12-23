// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use core::mem::size_of;
use zerocopy::{FromBytes, Immutable, KnownLayout, Ref, SplitByteSlice, Unaligned};

pub struct BufferReader<B> {
    buffer: Option<B>,
    #[cfg(feature = "owe")]
    bytes_read: usize,
}

impl<B: SplitByteSlice> BufferReader<B> {
    pub fn new(bytes: B) -> Self {
        BufferReader {
            buffer: Some(bytes),
            #[cfg(feature = "owe")]
            bytes_read: 0,
        }
    }

    pub fn read<T>(&mut self) -> Option<Ref<B, T>>
    where
        T: Unaligned + KnownLayout + Immutable + FromBytes,
    {
        Ref::from_bytes(self.read_bytes(size_of::<T>())?).ok()
    }

    #[cfg(feature = "owe")]
    pub fn peek<T>(&self) -> Option<Ref<&[u8], T>>
    where
        T: Unaligned + Immutable + KnownLayout + FromBytes,
    {
        Ref::from_bytes(self.peek_bytes(size_of::<T>())?).ok()
    }

    #[cfg(feature = "owe")]
    pub fn read_byte(&mut self) -> Option<u8> {
        self.read_bytes(1)?.first().copied()
    }

    /// Copy a value from the wire without requiring aligned input.
    #[cfg(any(feature = "wpa3", feature = "owe", test))]
    pub fn read_value<T>(&mut self) -> Option<T>
    where
        T: FromBytes + Immutable + Copy,
    {
        T::read_from_bytes(&self.read_bytes(size_of::<T>())?).ok()
    }

    pub fn read_bytes(&mut self, len: usize) -> Option<B> {
        if self.bytes_remaining() >= len {
            let (head, tail) = self.buffer.take()?.split_at(len).ok()?;
            self.buffer = Some(tail);
            #[cfg(feature = "owe")]
            {
                self.bytes_read += len;
            }
            Some(head)
        } else {
            None
        }
    }

    #[cfg(feature = "owe")]
    pub fn peek_bytes(&self, len: usize) -> Option<&[u8]> {
        self.buffer.as_ref()?.get(..len)
    }

    #[cfg(feature = "owe")]
    pub fn bytes_read(&self) -> usize {
        self.bytes_read
    }

    pub fn bytes_remaining(&self) -> usize {
        self.buffer.as_ref().map_or(0, |b| b.len())
    }

    pub fn into_remaining(self) -> B {
        self.buffer.expect("the reader retains the unconsumed slice")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zerocopy::{Immutable, IntoBytes};

    #[repr(C, packed)]
    #[derive(IntoBytes, KnownLayout, FromBytes, Immutable, Unaligned)]
    struct Foo {
        x: u8,
        y: u16,
    }

    #[test]
    pub fn read() {
        let mut data = [1u8, 2, 3, 4, 5, 6, 7];
        let mut reader = BufferReader::new(&mut data[..]);
        let foo = reader.read::<Foo>().expect("expected a Foo to be read");
        assert_eq!(1, foo.x);
        let y = foo.y;
        assert_eq!(u16::from_ne_bytes([2, 3]), y);

        assert_eq!(4, reader.bytes_remaining());

        let bytes = reader.read_bytes(2).expect("expected 2 bytes to be read");
        assert_eq!(&[4, 5], bytes);

        assert_eq!(2, reader.bytes_remaining());

        assert!(reader.read::<Foo>().is_none());

        let rest = reader.into_remaining();
        assert_eq!(&[6, 7], rest);
    }

    #[cfg(feature = "owe")]
    #[test]
    pub fn peek() {
        let mut data = [1u8, 2, 3, 4, 5, 6, 7];
        let mut reader = BufferReader::new(&mut data[..]);

        let foo = reader.peek::<Foo>().expect("expected a Foo (1)");
        assert_eq!(1, foo.x);

        let foo = reader.peek::<Foo>().expect("expected a Foo (2)");
        assert_eq!(1, foo.x);

        assert_eq!(0, reader.bytes_read());
        assert_eq!(7, reader.bytes_remaining());

        reader.read_bytes(5);

        let bytes = reader.peek_bytes(2).expect("expected a slice of 2 bytes");
        assert_eq!(&[6, 7], bytes);

        assert!(reader.peek_bytes(3).is_none());

        assert_eq!(Some(6), reader.read_byte());
        assert_eq!(6, reader.bytes_read());
    }

    #[test]
    pub fn read_value() {
        let mut data = [1u8, 2, 3, 4];
        let mut reader = BufferReader::new(&mut data[1..]);

        assert_eq!(Some(u16::from_ne_bytes([2, 3])), reader.read_value::<u16>());
        assert_eq!(1, reader.bytes_remaining());
        assert_eq!(None, reader.read_value::<u16>());
        assert_eq!(reader.into_remaining(), &[4]);
    }
}
