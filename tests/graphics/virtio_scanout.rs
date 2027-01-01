//! rustc --edition 2021 --test tests/graphics/virtio_scanout.rs
#[path = "../../kernel/src/drivers/gpu/virtio_gpu/scanout.rs"]
mod scanout;
use scanout::Scanout;

// First detailed timing for 1280x800. The host can keep returning this
// same EDID even after GET_DISPLAY_INFO no longer reports a display.
fn panel() -> [u8; 128] {
    let mut edid = [0; 128];
    edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    edid[18..20].copy_from_slice(&[1, 4]);
    edid[54..72].copy_from_slice(&[
        0xbc, 0x1b, 0x00, 0xa0, 0x50, 0x20, 0x17, 0x30, 0x30, 0x20, 0x36, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x1a,
    ]);
    edid[127] = edid[..127].iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
    edid
}

#[test]
fn cold_output_can_use_edid_before_its_first_host_mode() {
    let mut port = Scanout::default();
    assert_eq!(port.mode(), None);
    assert_eq!(port.preferred(None), None);
    assert_eq!(port.preferred(Some(&panel())), Some((1280, 800)));

    port.update(0, 0, false);
    assert_eq!(port.mode(), Some((0, 0, false)));
    assert_eq!(port.preferred(None), None);
    assert_eq!(port.preferred(Some(&panel())), Some((1280, 800)));
    assert_eq!(port.preferred(Some(&[0; 128])), None);
}

#[test]
fn retained_edid_does_not_reconnect_a_removed_output() {
    let mut port = Scanout::default();
    let edid = panel();
    port.update(1920, 1080, true);
    assert_eq!(port.mode(), Some((1920, 1080, true)));
    assert_eq!(port.preferred(Some(&edid)), Some((1920, 1080)));

    for _ in 0..3 {
        port.update(0, 0, false);
        assert_eq!(port.mode(), Some((0, 0, false)));
        assert_eq!(port.preferred(Some(&edid)), None);
    }

    port.update(1024, 768, true);
    assert_eq!(port.preferred(Some(&edid)), Some((1024, 768)));
    port.update(0, 0, false);
    assert_eq!(port.preferred(Some(&edid)), None);
}

#[test]
fn host_dimensions_count_even_before_a_resource_is_enabled() {
    let mut port = Scanout::default();
    port.update(1600, 900, false);
    assert_eq!(port.mode(), Some((1600, 900, false)));
    assert_eq!(port.preferred(Some(&panel())), Some((1600, 900)));
    assert_eq!(port.preferred(None), Some((1600, 900)));
    port.update(0, 0, true);
    assert_eq!(port.mode(), Some((0, 0, false)));
    assert_eq!(port.preferred(Some(&panel())), None);
}

#[test]
fn identical_edids_do_not_share_connection_history() {
    let (mut a, mut b) = (Scanout::default(), Scanout::default());
    let edid = panel();
    a.update(1280, 800, true);
    a.update(0, 0, false);
    b.update(0, 0, false);
    assert_eq!(a.preferred(Some(&edid)), None);
    assert_eq!(b.preferred(Some(&edid)), Some((1280, 800)));
    b.update(1280, 800, true);
    a.update(1920, 1080, true);
    b.update(0, 0, false);
    assert_eq!(a.preferred(Some(&edid)), Some((1920, 1080)));
    assert_eq!(b.preferred(Some(&edid)), None);
}
