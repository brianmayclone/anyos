//! What the certificate check needs from anyOS. It uses system calls only,
//! because some users of this library have no standard library.

#[cfg(target_os = "none")]
mod anyos {
    use alloc::{format, string::String, vec::Vec};
    use core::sync::atomic::{AtomicU32, Ordering};
    use libsyscall::*;

    const SYS_WAITPID: u32 = 12;
    const SYS_SPAWN: u32 = 27;
    const SYS_TIME: u32 = 30;
    const FAILED: u32 = u32::MAX;

    /// Seconds since 1970 in UTC, 0 without a usable clock.
    pub fn now() -> u64 {
        let mut t = [0u8; 8];
        syscall1(SYS_TIME, t.as_mut_ptr() as u64);
        let year = u64::from(u16::from_le_bytes([t[0], t[1]]));
        let (month, day) = (u64::from(t[2]), u64::from(t[3]));
        if year < 1970 || !(1..=12).contains(&month) || day == 0 {
            return 0;
        }
        super::days(year, month, day) * 86400 + u64::from(t[4]) * 3600 + u64::from(t[5]) * 60 + u64::from(t[6])
    }

    fn terminated(text: &str) -> Vec<u8> {
        let mut out: Vec<u8> = text.bytes().filter(|&b| b != 0).collect();
        out.push(0);
        out
    }

    /// Whether the user trusts exactly this certificate for this server.
    pub fn trusted(host: &str, fingerprint: &str) -> bool {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let service = syscall1(SYS_PIPE_OPEN, terminated("keyringd").as_ptr() as u64) as u32;
        if service == 0 || service == FAILED {
            return false;
        }
        let tid = get_tid();
        let name = format!("keyring-{}-t{}", tid, NEXT.fetch_add(1, Ordering::Relaxed));
        let reply = syscall1(SYS_PIPE_CREATE, terminated(&name).as_ptr() as u64) as u32;
        if reply == 0 || reply == FAILED {
            return false;
        }
        let request = format!("{tid}\t{name}\tTRUSTED\t{}\t{fingerprint}\n", super::record_name(host));
        let sent = syscall3(SYS_PIPE_WRITE, service.into(), request.as_ptr() as u64, request.len() as u64) as u32;
        let mut answer = String::new();
        let start = uptime_ms();
        while sent != FAILED && !answer.contains('\n') && uptime_ms().wrapping_sub(start) < 3000 {
            let mut part = [0u8; 64];
            let n = syscall3(SYS_PIPE_READ, reply.into(), part.as_mut_ptr() as u64, part.len() as u64) as u32;
            if n == 0 || n == FAILED {
                sleep(2);
                continue;
            }
            answer.push_str(core::str::from_utf8(&part[..n as usize]).unwrap_or("\n"));
        }
        syscall1(SYS_PIPE_CLOSE, reply.into());
        answer == "OK\n"
    }

    /// Apps have an identifier like org.example.app, other programs a name.
    pub fn is_app() -> bool {
        const SYS_SYSINFO: u32 = 32;
        const IDENTITY: u64 = 9;
        let mut id = [0u8; 72];
        id[..4].copy_from_slice(&get_tid().to_le_bytes());
        let result = syscall3(SYS_SYSINFO, IDENTITY, id.as_mut_ptr() as u64, id.len() as u64) as u32;
        result != FAILED && id[..64].split(|&b| b == 0).next().is_some_and(|name| name.contains(&b'.'))
    }

    /// A whole file, None if it is missing or larger than `limit`.
    pub fn read(path: &str, limit: usize) -> Option<Vec<u8>> {
        let fd = open(path, 0);
        if fd == FAILED {
            return None;
        }
        let mut data = Vec::new();
        let mut part = alloc::vec![0u8; 16 * 1024];
        let complete = loop {
            let n = libsyscall::read(fd, &mut part) as usize;
            match part.get(..n) {
                Some([]) => break true,
                Some(bytes) if data.len() + n <= limit => data.extend_from_slice(bytes),
                _ => break false,
            }
        };
        close(fd);
        complete.then_some(data)
    }

    /// Show the dialog of the system and wait for the decision.
    pub fn ask(arguments: &str) -> bool {
        let (path, arguments) = (terminated("/System/certdialog"), terminated(arguments));
        let tid = syscall4(SYS_SPAWN, path.as_ptr() as u64, 0, arguments.as_ptr() as u64, 0) as u32;
        tid != 0 && tid != FAILED && syscall3(SYS_WAITPID, tid.into(), 0, 0) as u32 == 0
    }
}

#[cfg(target_os = "none")]
pub use anyos::*;

#[cfg(not(target_os = "none"))]
mod other {
    extern crate std;

    pub fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs())
    }
    pub fn trusted(_host: &str, _fingerprint: &str) -> bool {
        false
    }
    pub fn ask(_arguments: &str) -> bool {
        false
    }
    pub fn is_app() -> bool {
        false
    }
    pub fn read(_path: &str, _limit: usize) -> Option<alloc::vec::Vec<u8>> {
        None
    }
}

#[cfg(not(target_os = "none"))]
pub use other::*;

/// The keyring names a server with its name or address in small letters.
#[allow(dead_code)]
pub fn record_name(host: &str) -> alloc::string::String {
    host.trim_end_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || ".-_:".contains(*c))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Days from 1970-01-01 to a date of the Gregorian calendar.
pub fn days(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let (era, of_era) = (year / 400, year % 400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_names() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 2, 29), 11016);
        assert_eq!(days(2026, 12, 25), 20812);
        assert_eq!(record_name("NAS.Local."), "nas.local");
        assert_eq!(record_name("[fe80::1]"), "fe80::1");
    }
}
