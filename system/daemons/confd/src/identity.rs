//! Validate the thread and reply channel of a ConfD client.
//! The byte-stream protocol carries the TID of the caller. The kernel refuses a
//! request that names a thread of another process, and only lets confd answer
//! (kernel/src/ipc/pipe.rs). The lookup here verifies liveness and UID.
//! Host tests: rustc --edition 2021 --test system/daemons/confd/src/identity.rs

pub const THREAD_ENTRY_SIZE: usize = 80;

/// SYS_SYSINFO(1) reports the UID at offset 56. Bit 1 at offset 7 is set for
/// every thread of a program and never for a kernel worker. The page count at
/// offset 32 says nothing about that: one thread may free what another one
/// allocated, so it can be zero in a running program.
/// The snapshot has to be complete. Never infer a UID from a kernel worker or a
/// dead thread.
pub fn live_uid(snapshot: &[u8], tid: u32) -> Option<u16> {
    if tid == 0 || tid == u32::MAX || snapshot.len() % THREAD_ENTRY_SIZE != 0 {
        return None;
    }
    let mut uid = None;
    for row in snapshot.chunks_exact(THREAD_ENTRY_SIZE) {
        if row[..4] != tid.to_le_bytes() {
            continue;
        }
        if uid.is_some() || row[5] > 2 || row[7] & 2 == 0 {
            return None;
        }
        uid = Some(u16::from_le_bytes([row[56], row[57]]));
    }
    uid
}

/// libconf uses confd-<tid>-<sequence>. The original wire format used
/// confd-<tid>, implicitly when the second tab was absent.
pub fn valid_reply_name(tid: u32, name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    let Some(rest) = name.strip_prefix("confd-") else {
        return false;
    };
    let (id, seq) = rest.split_once('-').unwrap_or((rest, "0"));
    [id, seq]
        .iter()
        .all(|n| n.len() <= 10 && n.bytes().all(|b| b.is_ascii_digit()))
        && id.parse::<u32>() == Ok(tid)
        && seq.parse::<u32>().is_ok()
}

pub fn matches_registration(
    registered_uid: u16,
    registered_pipe: u32,
    uid: Option<u16>,
    pipe: u32,
) -> bool {
    pipe != 0 && pipe != u32::MAX && registered_pipe == pipe && uid == Some(registered_uid)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn thread(id: u32, uid: u16) -> [u8; THREAD_ENTRY_SIZE] {
        let mut row = [0; THREAD_ENTRY_SIZE];
        row[..4].copy_from_slice(&id.to_le_bytes());
        row[5] = 2;
        row[7] = 2;
        row[32] = 1;
        row[56..58].copy_from_slice(&uid.to_le_bytes());
        row
    }

    #[test]
    fn only_a_known_active_client_can_be_root() {
        let mut row = thread(82, 0);
        assert_eq!(live_uid(&row, 82), Some(0));
        assert_eq!(live_uid(&row, 83), None);
        assert_eq!(live_uid(&row, 0), None);
        for state in [3, 4, u8::MAX] {
            row[5] = state;
            assert_eq!(live_uid(&row, 82), None);
        }
        // A kernel worker, whatever else its record says
        row[5] = 1;
        row[7] = 1;
        assert_eq!(live_uid(&row, 82), None);
    }

    #[test]
    fn a_program_without_counted_pages_is_a_client() {
        let mut row = thread(83, 1000);
        row[32] = 0;
        assert_eq!(live_uid(&row, 83), Some(1000));
        // One of its further threads
        row[7] = 3;
        assert_eq!(live_uid(&row, 83), Some(1000));
        row[5] = 3;
        assert_eq!(live_uid(&row, 83), None);
    }

    #[test]
    fn incomplete_or_ambiguous_snapshot_is_rejected() {
        let row = thread(27, 1000);
        assert_eq!(live_uid(&row, 27), Some(1000));
        assert_eq!(live_uid(&[], 27), None);
        assert_eq!(live_uid(&row[..79], 27), None);
        assert_eq!(live_uid(&[row, thread(27, 0)].concat(), 27), None);
    }

    #[test]
    fn a_client_is_found_behind_hundreds_of_threads() {
        let mut rows: Vec<u8> = (1000..1700).flat_map(|tid| thread(tid, 0)).collect();
        rows.extend(thread(27, 1000));
        assert_eq!(live_uid(&rows, 27), Some(1000));
    }

    #[test]
    fn both_live_uid_and_reply_pipe_must_match_hello() {
        assert!(matches_registration(0, 12, Some(0), 12));
        assert!(matches_registration(10, 12, Some(10), 12));
        assert!(!matches_registration(0, 12, None, 12));
        assert!(!matches_registration(0, 12, Some(10), 12));
        assert!(!matches_registration(10, 12, Some(0), 12));
        for pipe in [0, u32::MAX, 13] {
            assert!(!matches_registration(0, 12, Some(0), pipe));
        }
    }

    #[test]
    fn current_and_legacy_reply_names() {
        for name in ["", "confd-7", "confd-7-1234"] {
            assert!(valid_reply_name(7, name));
        }
        for name in [
            "other",
            "confd-77-1",
            "confd-7-",
            "confd-7-xyz",
            "confd-7-1-2",
        ] {
            assert!(!valid_reply_name(7, name));
        }
    }
}
