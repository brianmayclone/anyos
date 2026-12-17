//! Exercise the same HTTP response parser used by native WXE workers.
extern crate alloc;
#[path = "../../libs/libwxecore/src/http_response.rs"]
mod response;

fn parse(data: &[u8], head: bool, chunk: usize) -> Result<Vec<u8>, &'static str> {
    let mut blocks = data.chunks(chunk);
    let mut wire = Vec::new();
    let mut started = false;
    response::forward(
        &mut |out| {
            let Some(block) = blocks.next() else {
                return 0;
            };
            out[..block.len()].copy_from_slice(block);
            block.len() as i32
        },
        head,
        &mut |buf| {
            wire.extend_from_slice(buf);
            Ok(())
        },
        &mut started,
    )?;
    assert!(started);
    let mut next = wire.as_slice();
    fn word(data: &mut &[u8]) -> usize {
        let n = u32::from_le_bytes(data[..4].try_into().unwrap());
        *data = &data[4..];
        n as usize
    }
    assert_eq!(word(&mut next), 0);
    assert_eq!(word(&mut next), 200);
    let n = word(&mut next);
    assert!(next[..n].ends_with(b"\r\n\r\n"));
    next = &next[n..];
    let mut body = Vec::new();
    loop {
        let n = word(&mut next);
        if n == 0 {
            break;
        }
        body.extend_from_slice(&next[..n]);
        next = &next[n..];
    }
    assert!(next.is_empty());
    Ok(body)
}
#[test]
fn binary_and_chunked() {
    for chunk in [1, 2, 7, 128] {
        let data=b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=z\r\na\0b\r\n1\r\nc\r\n0\r\nTest: yes\r\n\r\n";
        assert_eq!(parse(data, false, chunk).unwrap(), b"a\0bc");
        assert_eq!(
            parse(b"HTTP/1.0 200 OK\r\n\r\nabc", false, chunk).unwrap(),
            b"abc"
        );
    }
}
#[test]
fn header_only_and_truncated() {
    let data = b"HTTP/1.1 200 OK\r\nContent-Length: 123\r\n\r\n";
    assert!(parse(data, true, 1).unwrap().is_empty());
    assert!(parse(data, false, 1).is_err());
    assert!(parse(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\na",
        false,
        4
    )
    .is_err());
}
#[test]
fn conflicting_lengths() {
    for data in [
        &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"[..],
        &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 4\r\n\r\nabcd"[..],
        &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: unsupported\r\n\r\n"[..],
    ] {
        assert!(parse(data, false, 3).is_err());
    }
}
