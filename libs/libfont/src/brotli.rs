// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! WOFF2 requires a complete RFC 7932 decoder, including the static dictionary.
//! The table directory supplies a strict output length before any allocation.

use alloc::{vec, vec::Vec};
use brotli_decompressor::{
    Allocator, BrotliDecompressStream, BrotliResult, BrotliState, SliceWrapper, SliceWrapperMut,
};

struct Buffer<T>(Vec<T>);

impl<T> Default for Buffer<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> SliceWrapper<T> for Buffer<T> {
    fn slice(&self) -> &[T] {
        &self.0
    }
}

impl<T> SliceWrapperMut<T> for Buffer<T> {
    fn slice_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

struct Heap;

impl<T: Default + Clone> Allocator<T> for Heap {
    type AllocatedMemory = Buffer<T>;

    fn alloc_cell(&mut self, len: usize) -> Buffer<T> {
        Buffer(vec![T::default(); len])
    }

    fn free_cell(&mut self, _buffer: Buffer<T>) {}
}

pub fn decompress(data: &[u8], expected: usize) -> Option<Vec<u8>> {
    if data.is_empty() || expected == 0 || expected > 32 * 1024 * 1024 {
        return None;
    }
    let mut state = BrotliState::new_strict(Heap, Heap, Heap);
    let mut output = vec![0; expected];
    let mut available_in = data.len();
    let mut available_out = expected;
    let (mut input_offset, mut output_offset, mut total) = (0, 0, 0);
    let result = BrotliDecompressStream(
        &mut available_in,
        &mut input_offset,
        data,
        &mut available_out,
        &mut output_offset,
        &mut output,
        &mut total,
        &mut state,
    );
    if !matches!(result, BrotliResult::ResultSuccess) || available_in != 0 || total != expected {
        return None;
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_length_and_full_stream_are_required() {
        // RFC 7932 reference encoder, quality 11, window 22.
        let compressed = [
            27, 179, 0, 136, 44, 14, 120, 211, 208, 149, 93, 151, 16, 187, 23, 43, 169, 202, 208,
            146, 204, 140, 173, 65, 92, 230, 242, 54, 200, 25, 158, 158, 10, 123, 131, 13, 56, 112,
            72, 32, 111, 36, 187, 65, 167, 21, 206, 28, 30, 39, 170, 41, 56, 194, 9, 246, 105, 48,
        ];
        let original = b"The quick brown fox jumps over the lazy dog. ".repeat(4);
        let len = original.len();
        assert_eq!(decompress(&compressed, len).unwrap(), original);
        assert!(decompress(&compressed, len - 1).is_none());
        assert!(decompress(&compressed, len + 1).is_none());
        assert!(decompress(&compressed, usize::MAX).is_none());
        assert!(decompress(&compressed[..compressed.len() - 1], len).is_none());
        let mut extra = compressed.to_vec();
        extra.push(0);
        assert!(decompress(&extra, len).is_none());
    }
}
