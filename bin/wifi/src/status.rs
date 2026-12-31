pub(crate) fn intel_startup(phase: u8, checked: bool) -> &'static str {
    match phase {
        // A PCI preflight failure can reset the phase before the package is read.
        // The driver reports the specific error separately on the Intel WLAN line.
        0 if !checked => "not started",
        0 => "off (UEFI menu: Intel Wi-Fi client test)",
        1 => "hardware preflight blocked",
        2 => "firmware ALIVE failed",
        3 => "initialization or NVM failed",
        4 => "NVM read, scan pending",
        5 => "passive scan failed",
        6 => "firmware running, first scan complete",
        _ => "unknown phase",
    }
}

#[test]
fn unverified_package_does_not_identify_the_startup_failure() {
    assert_eq!(intel_startup(0, false), "not started");
    assert_eq!(
        intel_startup(0, true),
        "off (UEFI menu: Intel Wi-Fi client test)"
    );
    assert_eq!(intel_startup(1, false), "hardware preflight blocked");
}
