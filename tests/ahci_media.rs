#[path = "../drivers/storage/ahci/media.rs"]
mod media;
#[path = "../kernel/src/drivers/storage/optical/sense.rs"]
mod sense;

#[test]
fn debounce_eject_and_fast_replacement() {
    let mut link = media::Link::default();
    assert!(!link.ready(true, false, false));
    assert!(!link.ready(false, false, false));
    assert!(!link.ready(true, false, false));
    assert!(link.ready(true, false, false));
    assert!(!link.ready(true, false, true));
    for _ in 0..10 {
        assert!(!link.ready(true, false, false));
    }
    assert!(!link.ready(true, true, false));
    assert!(!link.ready(true, false, false));
    assert!(link.ready(true, false, false));
}

#[test]
fn only_secondary_hotplug_sata_ports() {
    for cap in [1 << 18, 1 << 21] {
        assert!(media::eligible(cap, 0, 1, Some(2)));
        assert!(!media::eligible(cap, 0, 0, Some(2)));
        assert!(!media::eligible(cap, 0, 2, Some(2)));
    }
    assert!(!media::eligible(0, 0, 1, None));
    assert!(!media::eligible(u32::MAX, 0, 1, None));
    assert!(media::present(0x133));
    assert!(!media::present(0x131));
    assert_eq!(media::CHANGE, (1 << 16) | (1 << 26));
}

#[test]
fn reject_invalid_identify_and_non_512_logical_sector() {
    let mut data = [0; 512];
    assert_eq!(media::capacity(&data), None);
    data[200..208].copy_from_slice(&123456u64.to_le_bytes());
    assert_eq!(media::capacity(&data), None);
    data[167] = 4;
    assert_eq!(media::capacity(&data), Some(123456));
    data[213] = 0x50;
    assert_eq!(media::capacity(&data), None);
    data[213] = 0x60;
    assert_eq!(media::capacity(&data), Some(123456));
    data[1] = 0x80;
    assert_eq!(media::capacity(&data), None);
}

#[test]
fn repeated_link_cycles() {
    let mut link = media::Link::default();
    for i in 0..128 {
        assert!(!link.ready(true, false, false));
        assert!(link.ready(true, false, false));
        assert!(!link.ready(true, false, true));
        if i % 2 == 0 {
            for _ in 0..32 {
                assert!(!link.ready(true, false, false));
            }
        }
        match i % 3 {
            0 => assert!(!link.ready(false, false, false)),
            1 => assert!(!link.ready(true, true, true)),
            _ => assert!(!link.ready(false, true, true)),
        }
    }
}
#[test]
fn retry_delayed_signature() {
    let mut link = media::Link::default();
    let attempts: Vec<_> = (1..=34)
        .filter(|_| link.ready(true, false, false))
        .collect();
    assert_eq!(attempts, vec![2, 10, 18, 26, 34]);
}

const CMD_ST: u32 = 1;
const CMD_FRE: u32 = 1 << 4;
#[test]
fn command_list_must_be_idle_before_reusing_dma() {
    assert!(media::can_submit(0xc017, 0, 0));
    for cmd in [0, CMD_ST, CMD_FRE, 0xc010, u32::MAX] {
        assert!(!media::can_submit(cmd, 0, 0));
    }
    for tag in 0..32 {
        assert!(!media::can_submit(0xc017, 1 << tag, 0));
        assert!(!media::can_submit(0xc017, 0, 1 << tag));
    }
}

#[test]
fn secondary_dma_requires_all_requested_bytes_and_no_device_fault() {
    for size in [0, 512, 4096, 512 * 1024] {
        assert!(media::complete(0x50, size, size));
        for failed in [0x51, 0x70, u32::MAX] {
            assert!(!media::complete(failed, size, size));
        }
        assert!(!media::complete(0x50, size + 1, size));
        if size > 0 {
            assert!(!media::complete(0x50, 0, size));
            assert!(!media::complete(0x50, size - 1, size));
        }
    }
}

#[test]
fn short_identify_cannot_publish_the_previous_disks_capacity() {
    // First IDENTIFY leaves a valid capacity in the shared DMA page.
    let mut bounce = [0u8; 512];
    bounce[167] = 4;
    bounce[200..208].copy_from_slice(&123456u64.to_le_bytes());
    assert_eq!(media::capacity(&bounce), Some(123456));

    // A replacement transfers only its first 128 bytes before CI clears.
    bounce[..128].fill(0);
    assert_eq!(media::capacity(&bounce), Some(123456));
    assert!(!media::complete(0x50, 128, 512));
}

#[test]
fn optical_drives_may_report_a_disc_but_not_miss_one() {
    use sense::{judge, Sense};
    let sense = |key, code, detail| {
        let mut s = [0; 18];
        (s[0], s[2], s[12], s[13]) = (0x70, key, code, detail);
        judge(&s)
    };
    assert_eq!(sense(6, 0x28, 0), Sense::Changed); // disc changed
    assert_eq!(sense(6, 0x29, 0), Sense::Again); // switched on
    assert_eq!(sense(2, 4, 1), Sense::Wait); // becoming ready
    assert_eq!(sense(2, 0x3a, 0), Sense::Empty); // no disc
    assert_eq!(sense(2, 4, 2), Sense::Fail); // needs a start command
    assert_eq!(sense(3, 0x11, 0), Sense::Fail); // scratched
    assert_eq!(judge(&[0; 18]), Sense::Fail);
}

#[test]
fn a_device_fault_alone_is_a_failure_on_every_port() {
    assert!(!media::failed(0x50) && !media::failed(0x40));
    // Error, device fault, both, and a controller that is gone
    assert!([0x51, 0x70, 0x71, u32::MAX].iter().all(|&tfd| media::failed(tfd)));
    // The first port once looked at the error bit alone.
    let driver = include_str!("../drivers/storage/ahci/mod.rs");
    assert!(!driver.contains("tfd & 0x01"));
    assert_eq!(driver.matches("media::failed(tfd)").count(), 4);
}
