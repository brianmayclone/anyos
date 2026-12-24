#![no_std]
#![no_main]

anyos_std::entry!(main);

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_val(c: u8) -> u8 {
    match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => 0xFF, // invalid
    }
}

/// Streaming encoder: 76-column lines, any input size.
fn base64_encode(fd: u32) {
    let mut reader = anyos_std::lines::LineReader::new(fd);
    let mut out = anyos_std::lines::OutBuf::new(1);
    let mut chunk = [0u8; 3 * 4096];
    let mut carry = [0u8; 3];
    let mut carry_len = 0usize;
    let mut col = 0usize;
    let mut enc: anyos_std::Vec<u8> = anyos_std::Vec::with_capacity(4 * 4096 + 8);

    loop {
        // Fill `chunk` after any carried bytes so groups never straddle reads.
        chunk[..carry_len].copy_from_slice(&carry[..carry_len]);
        let n = reader.read_raw(&mut chunk[carry_len..]);
        let total = carry_len + n;
        if n == 0 {
            carry_len = total;
            carry[..carry_len].copy_from_slice(&chunk[..carry_len]);
            break;
        }
        let full = total - total % 3;
        enc.clear();
        let mut i = 0;
        while i < full {
            let triple =
                ((chunk[i] as u32) << 16) | ((chunk[i + 1] as u32) << 8) | chunk[i + 2] as u32;
            for sh in [18u32, 12, 6, 0] {
                enc.push(B64_CHARS[((triple >> sh) & 0x3F) as usize]);
                col += 1;
                if col == 76 {
                    enc.push(b'\n');
                    col = 0;
                }
            }
            i += 3;
        }
        out.write(&enc);
        carry_len = total - full;
        carry[..carry_len].copy_from_slice(&chunk[full..total]);
    }

    // Final 1-2 bytes with padding.
    enc.clear();
    if carry_len == 1 {
        let b0 = carry[0] as u32;
        enc.push(B64_CHARS[((b0 >> 2) & 0x3F) as usize]);
        enc.push(B64_CHARS[((b0 << 4) & 0x3F) as usize]);
        enc.extend_from_slice(b"==");
        col += 4;
    } else if carry_len == 2 {
        let b0 = carry[0] as u32;
        let b1 = carry[1] as u32;
        enc.push(B64_CHARS[((b0 >> 2) & 0x3F) as usize]);
        enc.push(B64_CHARS[(((b0 << 4) | (b1 >> 4)) & 0x3F) as usize]);
        enc.push(B64_CHARS[((b1 << 2) & 0x3F) as usize]);
        enc.push(b'=');
        col += 4;
    }
    out.write(&enc);
    if col > 0 {
        out.write(b"\n");
    }
}

/// Streaming decoder: raw bytes out (not UTF-8), any input size.
fn base64_decode(fd: u32) {
    let mut reader = anyos_std::lines::LineReader::new(fd);
    let mut out = anyos_std::lines::OutBuf::new(1);
    let mut chunk = [0u8; 4096];
    let mut buf = [0u8; 4];
    let mut buf_len = 0usize;
    let mut done = false;

    while !done {
        let n = reader.read_raw(&mut chunk);
        if n == 0 {
            break;
        }
        for &c in &chunk[..n] {
            if c == b'\n' || c == b'\r' || c == b' ' {
                continue;
            }
            if c == b'=' {
                done = true;
                break;
            }
            let v = b64_val(c);
            if v == 0xFF {
                continue;
            }
            buf[buf_len] = v;
            buf_len += 1;
            if buf_len == 4 {
                out.write(&[
                    (buf[0] << 2) | (buf[1] >> 4),
                    (buf[1] << 4) | (buf[2] >> 2),
                    (buf[2] << 6) | buf[3],
                ]);
                buf_len = 0;
            }
        }
    }

    if buf_len == 2 {
        out.write(&[(buf[0] << 2) | (buf[1] >> 4)]);
    } else if buf_len == 3 {
        out.write(&[(buf[0] << 2) | (buf[1] >> 4), (buf[1] << 4) | (buf[2] >> 2)]);
    }
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("base64 - Encode or decode base64\n\nUsage: base64 [FILE]\n\nOptions:\n  -d             Decode instead of encode");
        return;
    }

    let decode = args.has(b'd');

    let fd = if args.pos_count > 0 {
        let path = args.positional[0];
        let f = anyos_std::fs::open(path, 0);
        if f == u32::MAX {
            anyos_std::println!("base64: cannot open '{}'", path);
            return;
        }
        f
    } else {
        0 // stdin
    };

    if decode {
        base64_decode(fd);
    } else {
        base64_encode(fd);
    }
    if fd != 0 {
        anyos_std::fs::close(fd);
    }
}
