// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/usb_hub.rs
#[derive(Debug, Clone, Copy, PartialEq)]
enum UsbSpeed {
    Low,
    Full,
    High,
    Super,
}

#[path = "../../drivers/usb/hub/protocol.rs"]
mod protocol;
#[path = "../../drivers/usb/xhci/topology.rs"]
mod topology;
#[path = "../../drivers/usb/xhci/link.rs"]
mod link;
