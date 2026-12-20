extern crate alloc;
use alloc::{borrow::Cow, string::String, vec::Vec};

// HTTP headers are byte-oriented. Invalid UTF-8 in an unrelated field must
// not discard the ASCII status line or Content-Type.
pub(crate) fn response_headers(bytes: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

#[derive(Default)]
pub(crate) struct ChunkDecoder {
    remaining: usize,
    terminator: bool,
}
impl ChunkDecoder {
    pub(crate) fn consume(
        &mut self,
        incoming: &mut Vec<u8>,
        emit: &mut impl FnMut(Vec<u8>) -> bool,
    ) -> Result<bool, ()> {
        loop {
            if self.terminator {
                if incoming.len() < 2 {
                    return Ok(true);
                }
                if &incoming[..2] != b"\r\n" {
                    return Err(());
                }
                incoming.drain(..2);
                self.terminator = false;
            }
            if self.remaining == 0 {
                let Some(end) = incoming.windows(2).position(|pair| pair == b"\r\n") else {
                    return if incoming.len() > 8192 {
                        Err(())
                    } else {
                        Ok(true)
                    };
                };
                let line = core::str::from_utf8(&incoming[..end]).map_err(|_| ())?;
                let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                    .map_err(|_| ())?;
                if size == 0 {
                    return Ok(false);
                }
                self.remaining = size;
                incoming.drain(..end + 2);
            }
            let len = self.remaining.min(incoming.len());
            if len == 0 {
                return Ok(true);
            }
            let bytes = incoming.drain(..len).collect();
            if !emit(bytes) {
                return Err(());
            }
            self.remaining -= len;
            self.terminator = self.remaining == 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streams_fragmented_chunk_data_and_extensions() {
        let mut decoder = ChunkDecoder::default();
        let mut pending = Vec::new();
        let mut output = Vec::new();
        for input in [
            b"5;foo=".as_slice(),
            b"bar\r\nhe",
            b"llo\r",
            b"\n2\r\n",
            b"!!\r\n0\r\n\r\n",
        ] {
            pending.extend_from_slice(input);
            let more = decoder
                .consume(&mut pending, &mut |bytes| {
                    output.extend(bytes);
                    true
                })
                .unwrap();
            assert_eq!(more, input != b"!!\r\n0\r\n\r\n");
        }
        assert_eq!(output, b"hello!!");
    }

    #[test]
    fn non_utf8_header_keeps_status_and_content_type() {
        let headers = response_headers(
            b"HTTP/1.1 200 OK\r\nX-Device: Caf\xe9\r\nContent-Type: text/event-stream\r\n\r\n",
        );
        assert!(headers.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(headers.contains("Content-Type: text/event-stream\r\n"));
    }

    #[test]
    fn rejects_malformed_chunk_terminator_and_size() {
        let mut decoder = ChunkDecoder::default();
        assert!(decoder
            .consume(&mut b"1\r\nXYY".to_vec(), &mut |_| true)
            .is_err());
        let mut decoder = ChunkDecoder::default();
        assert!(decoder
            .consume(&mut b"oops\r\n".to_vec(), &mut |_| true)
            .is_err());
    }
}
