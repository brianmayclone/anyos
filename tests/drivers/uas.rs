// SPDX-License-Identifier: MIT
//! Host-side UAS descriptor and information unit tests.
#[path = "../../drivers/usb/uas.rs"]
mod uas;

use uas::{layout, reply, Pipes, Reply};

fn fixture(ss: bool) -> Vec<u8> {
    let mut raw = vec![9, 2, 0, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 4, 8, 6, 0x62, 0];
    for (role, addr) in [(3, 0x85), (1, 4), (2, 0x82), (4, 1)] {
        raw.extend([7, 5, addr, 2, 0, if ss { 4 } else { 2 }, 0]);
        if ss {
            raw.extend([6, 0x30, 15, if role == 1 { 0 } else { 4 }, 0, 0]);
        }
        raw.extend([4, 0x24, role, 0]);
    }
    raw[2] = raw.len() as u8;
    raw
}

#[test]
fn usage_descriptors_choose_correct_pipes_at_both_speeds() {
    for ss in [true, false] {
        let config = fixture(ss);
        assert_eq!(
            layout(&config, ss),
            Some(Pipes {
                command: 4,
                status: 0x82,
                input: 0x85,
                output: 1
            })
        );
        assert_eq!(layout(&config, !ss), None);
        for n in 0..config.len() {
            let mut short = config[..n].to_vec();
            if n > 2 {
                short[2] = n as u8;
            }
            assert_eq!(layout(&short, ss), None);
        }
    }
}

#[test]
fn reject_invalid_roles_directions_streams_and_alternates() {
    let raw = fixture(true);
    for (index, value) in [
        (4, 2),
        (12, 1),
        (13, 3),
        (16, 0x50),
        (20, 0x82),
        (20, 5),
        (20, 0x80),
        (20, 0xf5),
        (21, 3),
        (23, 2),
        (27, 16),
        (28, 0),
        (28, 1),
        (28, 17),
        (28, 5),
        (33, 0),
        (33, 2),
        (33, 5),
        (34, 1),
        (45, 4),
        (50, 4),
    ] {
        let mut bad = raw.clone();
        bad[index] = value;
        assert_eq!(layout(&bad, true), None, "descriptor byte {index}");
    }
}

#[test]
fn command_is_lun_zero_and_uses_stream_one() {
    let mut cdb = [0; 16];
    cdb[0] = 0x28;
    cdb[8] = 16;
    let iu = uas::command(cdb);
    assert_eq!(&iu[..4], &[1, 0, 0, 1]);
    assert_eq!(&iu[4..16], &[0; 12]);
    assert_eq!(&iu[16..], &cdb);
}

#[test]
fn validate_status_tag_direction_and_sense_length() {
    assert_eq!(reply(&[6, 0, 0, 1]), Some(Reply::ReadReady));
    assert_eq!(reply(&[7, 0, 0, 1]), Some(Reply::WriteReady));
    assert_eq!(reply(&[7, 0, 0, 1, 0]), None);
    let mut iu = [0; 34];
    iu[0] = 3;
    iu[3] = 1;
    assert_eq!(reply(&iu[..16]), Some(Reply::Complete(0)));
    iu[6] = 2;
    iu[15] = 18;
    assert_eq!(reply(&iu), Some(Reply::Complete(2)));
    for n in 0..iu.len() {
        assert_eq!(reply(&iu[..n]), None);
    }
    for index in [0, 1, 2, 3, 4, 5, 14, 15] {
        let mut invalid = iu;
        invalid[index] ^= 1;
        assert_eq!(reply(&invalid), None);
    }
}

fn completion(status: u8) -> [u8; 16] {
    let mut iu = [0; 16];
    iu[0] = 3;
    iu[3] = 1;
    iu[6] = status;
    iu
}

#[test]
fn incomplete_flush_keeps_tag_reserved_until_detach() {
    let mut flush = [0; 16];
    flush[0] = 0x35;
    let mut foreign = completion(0);
    foreign[3] = 2;
    for bytes in [&[][..], &foreign, &[6, 0, 0, 1], &[7, 0, 0, 1]] {
        let mut slot = uas::CommandSlot::default();
        assert_eq!(slot.begin(flush).unwrap()[16..], flush);
        if let Some(response) = reply(bytes) {
            assert!(slot.finish(response).is_err());
        }
        assert!(slot.pending());
        assert!(slot.begin(flush).is_err());
    }
}

#[test]
fn failed_scsi_status_releases_tag_without_confirming_success() {
    let mut slot = uas::CommandSlot::default();
    for status in [2, 8, 0] {
        slot.begin([0; 16]).unwrap();
        let result = slot.finish(reply(&completion(status)).unwrap());
        assert_eq!(result.is_ok(), status == 0);
        assert!(!slot.pending());
    }
}

#[test]
fn high_speed_data_phase_needs_matching_direction() {
    for input in [true, false] {
        let mut slot = uas::CommandSlot::default();
        let good = if input { 6 } else { 7 };
        let ready = || reply(&[good, 0, 0, 1]).unwrap();
        slot.begin([0; 16]).unwrap();
        assert!(slot.ready(reply(&completion(0)).unwrap(), input).is_err());
        assert!(!slot.pending());
        slot.begin([0; 16]).unwrap();
        slot.ready(ready(), input).unwrap();
        assert!(slot.begin([0; 16]).is_err());
        assert_eq!(slot.finish(reply(&completion(0)).unwrap()), Ok(0));
        slot.begin([0; 16]).unwrap();
        assert!(slot.ready(ready(), !input).is_err());
        assert!(slot.begin([0; 16]).is_err());
    }
}
