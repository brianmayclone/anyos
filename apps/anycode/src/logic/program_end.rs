//! What to say about the end of a program.
use alloc::string::String;
use anyos_std::i18n::{t, tf};

/// Exit code of a shell for a program that a signal has ended.
pub fn signal_code(name: &str) -> Option<u32> {
    let number = match name {
        "SIGILL" => 4,
        "SIGABRT" => 6,
        "SIGBUS" => 7,
        "SIGFPE" => 8,
        "SIGSEGV" => 11,
        _ => return None,
    };
    Some(128 + number)
}

fn crash(code: u32) -> Option<&'static str> {
    // Behind the numbers of Linux are those of Windows.
    Some(match code {
        132 | 0xC000_001D => "Invalid instruction",
        135 | 139 | 0xC000_0005 => "Invalid memory access",
        136 | 0xC000_0094 => "Arithmetic error",
        0xC000_00FD => "Stack overflow",
        _ => return None,
    })
}

pub fn text(code: u32) -> String {
    match crash(code) {
        Some(reason) => tf("The program crashed: {}", &[&t(reason)]),
        None if code == 134 => String::from(t("The program aborted")),
        None => tf("The program ended with code {}", &[&code]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crashes_have_a_reason() {
        assert_eq!(text(signal_code("SIGSEGV").unwrap()), "The program crashed: Invalid memory access");
        assert_eq!(text(0xC000_0005), "The program crashed: Invalid memory access");
        assert_eq!(text(signal_code("SIGABRT").unwrap()), "The program aborted");
        assert_eq!(text(0), "The program ended with code 0");
        assert_eq!(text(3), "The program ended with code 3");
    }
}
