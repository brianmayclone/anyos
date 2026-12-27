//! Text to other programs and from them. Without it the menu shows no button.

#[cfg(any(target_os = "none", feature = "clipboard"))]
mod place {
    use alloc::string::String;

    pub const THERE: bool = true;

    pub fn copy(text: &str) {
        libanyui_client::clipboard_set(text);
    }

    pub fn paste() -> String {
        let mut buf = [0u8; 1024];
        let len = (libanyui_client::clipboard_get(&mut buf) as usize).min(buf.len());
        String::from_utf8_lossy(&buf[..len]).trim().chars().filter(|c| !c.is_control()).collect()
    }
}

#[cfg(not(any(target_os = "none", feature = "clipboard")))]
mod place {
    use alloc::string::String;

    pub const THERE: bool = false;

    pub fn copy(_: &str) {}

    pub fn paste() -> String {
        String::new()
    }
}

pub use place::*;
