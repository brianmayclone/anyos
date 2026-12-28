//! Reads files as lines and writes them.

use anyos_std::{String, Vec};

fn read_file(path: &str) -> Option<Vec<u8>> {
    let fd = anyos_std::fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut content = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let n = anyos_std::fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        content.extend_from_slice(&buf[..n as usize]);
    }
    anyos_std::fs::close(fd);
    Some(content)
}

pub(crate) fn load_lines(path: &str) -> Vec<String> {
    match read_file(path) {
        Some(data) => {
            let text = core::str::from_utf8(&data).unwrap_or("");
            if text.is_empty() {
                Vec::new()
            } else {
                text.split('\n').map(String::from).collect()
            }
        }
        None => Vec::new(),
    }
}

pub(crate) fn save_file(path: &str, lines: &[String]) -> bool {
    let content = lines.join("\n");
    anyos_std::fs::write_bytes(path, content.as_bytes()).is_ok()
}
