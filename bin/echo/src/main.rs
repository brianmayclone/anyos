#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("echo - Print text to stdout\n\nUsage: echo [TEXT...]");
        return;
    }

    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut buf);

    // Expand $VAR references in the arguments
    let bytes = args.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() {
            // Extract variable name (alphanumeric + underscore)
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if end > start {
                let var_name = core::str::from_utf8(&bytes[start..end]).unwrap_or("");
                let mut val_buf = [0u8; 256];
                let val_len = anyos_std::env::get(var_name, &mut val_buf);
                if val_len != u32::MAX && val_len > 0 {
                    let vlen = (val_len as usize).min(255);
                    let val = core::str::from_utf8(&val_buf[..vlen]).unwrap_or("");
                    anyos_std::print!("{}", val);
                }
                // else: undefined variable → print nothing (like bash)
                i = end;
            } else {
                anyos_std::print!("$");
                i += 1;
            }
        } else {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'$' {
                i += 1;
            }
            anyos_std::fs::write(1, &bytes[start..i]);
        }
    }
    anyos_std::println!();
}
