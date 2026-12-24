//! Run from the repository root with rustc --edition 2021 --test.
#[path = "../../drivers/usb/xhci/poll.rs"]
mod poll;
#[path = "../../drivers/usb/cdc_ecm/layout.rs"]
mod ecm;
#[path = "../../libs/libwifi/src/iwl_firmware.rs"]
mod iwl;

#[test]
fn installed_intel_tlv_files() {
    let mut tested = 0;
    for (name, api) in iwl::FILES {
        // The build downloads some files. A plain checkout has only the others.
        let file = format!("sysroot/System/Drivers/wifi/{name}");
        let Ok(mut bytes) = std::fs::read(&file).or_else(|_| std::fs::read(format!("build/{file}"))) else {
            println!("not staged: {name}");
            continue;
        };
        tested += 1;
        let image = iwl::inspect(&bytes, api).unwrap();
        assert!(image.cpu_sections.iter().all(|n| *n > 0));
        assert!(iwl::inspect(&bytes, api + 1).is_err());
        assert!(iwl::inspect(&bytes[..bytes.len() - 1], api).is_err());
        for n in 0..96 {
            assert!(iwl::inspect(&bytes[..n], api).is_err());
        }
        bytes[92..96].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(iwl::inspect(&bytes, api).is_err());
        bytes[7] = 0;
        assert_eq!(iwl::inspect(&bytes, api), Err("wrong TLV magic"));
    }
    assert!(tested >= 4);
}

#[path = "../../kernel/src/drivers/input/pointer.rs"]
mod pointer;
