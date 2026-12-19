//! Compact vector pictograms shared by the tree and detail header.
use crate::model::{Binding, Class};
use alloc::{format, vec, vec::Vec};

pub fn pixels(class: Class, state: Binding, size: u32) -> Vec<u32> {
    use Class::*;
    let (color, symbol) = match class {
        Graphics => (
            "328bea",
            r##"<rect x="1" y="5" width="21" height="14" rx="2"/><circle cx="9" cy="12" r="5" fill="#173871"/><circle cx="9" cy="12" r="2" fill="#a5f4ff"/><path d="M16 9h4m-4 4h4M5 20h10" stroke="#bce9ff" stroke-width="2"/>"##,
        ),
        Monitor => (
            "3ca9ed",
            r##"<rect x="1" y="2" width="22" height="16" rx="2"/><path d="M3 4h18v11H3z" fill="#164581"/><path d="M3 14l9-8 9 8" fill="#5ed5fc"/><path d="M10 18h4v2h4v2H6v-2h4z"/>"##,
        ),
        Audio => (
            "9874ea",
            r##"<path d="M1 8h5l7-6v20l-7-6H1z"/><path d="M16 7q5 5 0 10m3-13q8 8 0 16" stroke="#bd9bfa" stroke-width="2" fill="none"/>"##,
        ),
        Camera => (
            "5c8fe1",
            r##"<path d="M1 6h6l2-3h6l2 3h6v15H1z"/><circle cx="12" cy="13" r="6" fill="#203d71"/><circle cx="12" cy="13" r="3" fill="#81e6ef"/>"##,
        ),
        Network => (
            "19ac99",
            r##"<path d="M12 5v8M5 19v-6h14v6" stroke="#25bbad" stroke-width="2" fill="none"/><rect x="6" y="1" width="12" height="8" rx="2"/><path d="M1 16h9v7H1zm13 0h9v7h-9z"/><path d="M9 5h6M3 19h4m10 0h4" stroke="#d4fff8" stroke-width="2"/>"##,
        ),
        Bluetooth => (
            "437df4",
            r##"<rect x="4" y="0" width="16" height="24" rx="7"/><path d="M8 7l9 9-5 5V3l5 5-9 9" stroke="#ffffff" stroke-width="2" fill="none"/>"##,
        ),
        Drive => (
            "899eb4",
            r##"<path d="M5 3h14l4 12v5H1v-5z"/><rect x="2" y="14" width="20" height="6" rx="2" fill="#39516c"/><circle cx="18" cy="17" r="1.5" fill="#69ffbc"/><path d="M5 17h8" stroke="#b7cde0" stroke-width="2"/>"##,
        ),
        Storage => (
            "448bce",
            r##"<rect x="1" y="4" width="22" height="15" rx="2"/><path d="M4 7h8v9H4zm11 0h5v3h-5zm0 6h5v3h-5z" fill="#133867"/><path d="M5 20h12" stroke="#f3bd55" stroke-width="2"/>"##,
        ),
        Usb => (
            "46b9cf",
            r##"<path d="M12 20V4m0 13-7-5V8m7 6 7-5V6" fill="none" stroke="#37afcc" stroke-width="2.5"/><path d="M8 6l4-6 4 6zm8-3h6v6h-6z"/><circle cx="5" cy="8" r="3"/><circle cx="12" cy="20" r="4"/>"##,
        ),
        Keyboard => (
            "839dbc",
            r##"<rect x="0" y="5" width="24" height="15" rx="3"/><path d="M3 9h3m2 0h3m2 0h3m2 0h3M3 13h3m2 0h3m2 0h3m2 0h3M7 17h10" stroke="#163353" stroke-width="2"/>"##,
        ),
        Mouse => (
            "67aef5",
            r##"<rect x="5" y="1" width="14" height="22" rx="7"/><path d="M12 1v9M5 10h14" stroke="#194173" stroke-width="1.5"/><rect x="10.5" y="3" width="3" height="6" rx="1" fill="#f3faff"/>"##,
        ),
        Input => (
            "ad79dc",
            r##"<path d="M3 6q9-4 18 0l3 13q-2 5-8-3H8q-6 8-8 3z"/><path d="M4 10h7M7.5 7v7" stroke="#fff" stroke-width="2"/><circle cx="17" cy="11" r="2" fill="#513080"/>"##,
        ),
        Printer => (
            "7e98b5",
            r##"<path d="M1 7h22v11H1z"/><path d="M5 1h14v5H5zm0 12h14v10H5z" fill="#b9defa"/><path d="M7 16h10M7 19h8" stroke="#304565" stroke-width="2"/>"##,
        ),
        Ports => (
            "738caa",
            r##"<path d="M1 5h22l-3 15H4z"/><path d="M4 8h16l-2 9H6z" fill="#213855"/><path d="M7 11h2m2 0h2m2 0h2M9 14h2m2 0h2" stroke="#ffc96b" stroke-width="2"/>"##,
        ),
        Processor => (
            "427cdc",
            r##"<path d="M7 1v22M12 1v22M17 1v22M1 7h22M1 12h22M1 17h22" stroke="#519ae1" stroke-width="2"/><rect x="4" y="4" width="16" height="16" rx="2"/><path d="M8 8h8v8H8z" fill="#c6f2ff"/>"##,
        ),
        Memory => (
            "32ad78",
            r##"<path d="M0 5h24v13H0z"/><path d="M2 8h5v7H2zm8 0h4v7h-4zm7 0h5v7h-5z" fill="#115049"/><path d="M2 19h8m3 0h9" stroke="#e6b355" stroke-width="2"/>"##,
        ),
        Security => (
            "41bc82",
            r##"<path d="M12 1l10 4v7q0 7-10 11Q2 19 2 12V5z"/><circle cx="12" cy="10" r="3" fill="#124b4a"/><path d="M12 10v7" stroke="#124b4a" stroke-width="3"/>"##,
        ),
        Sensors => (
            "f17b50",
            r##"<rect x="8" y="1" width="8" height="18" rx="4"/><circle cx="12" cy="17" r="6"/><path d="M12 5v13m6-12h5m-5 4h3" stroke="#ffd398" stroke-width="2"/>"##,
        ),
        Fans => (
            "4ba8dc",
            r##"<path d="M10 10Q-1 0 13 1q8 2 0 10Q24 0 23 14q-1 8-10 0 10 10-3 9-8-2 0-10Q0 24 1 10q1-8 9 0"/><circle cx="12" cy="12" r="3" fill="#253b68"/>"##,
        ),
        Power => (
            "62c764",
            r##"<path d="M0 5h21v4h3v6h-3v4H0z"/><path d="M13 6l-7 7h4l-1 5 7-8h-4z" fill="#173f46"/>"##,
        ),
        Smbus => (
            "dd9856",
            r##"<path d="M12 4v16M3 7h18M3 17h18" stroke="#de9a45" stroke-width="2"/><path d="M1 3h7v8H1zm15 10h7v8h-7zM1 14h6v6H1zm16-10h6v6h-6z"/>"##,
        ),
        System => (
            "5f95d7",
            r##"<rect x="2" y="1" width="20" height="22" rx="3"/><path d="M5 4h9v10H5zm11 0h3v15h-3z" fill="#1e456c"/><path d="M5 17h8m-8 3h8" stroke="#aeebff" stroke-width="2"/>"##,
        ),
        Other => (
            "8e9db5",
            r##"<path d="M2 7l10-6 10 6v11l-10 5-10-5z"/><path d="M2 7l10 5 10-5M12 12v11" fill="none" stroke="#42556c" stroke-width="2"/>"##,
        ),
    };
    let badge = match state {
        Binding::Missing => {
            r##"<circle cx="17" cy="17" r="7" fill="#ffc430"/><path d="M17 12v6m0 1.5v2" stroke="#402405" stroke-width="2.5"/>"##
        }
        Binding::Failed => {
            r##"<circle cx="17" cy="17" r="7" fill="#ef4444"/><path d="M14 14l6 6m0-6-6 6" stroke="white" stroke-width="2.5"/>"##
        }
        _ => "",
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><g fill="#{color}">{symbol}</g>{badge}</svg>"##
    );
    let mut pixels = vec![0; (size * size) as usize];
    libsvg_client::render_to_size(svg.as_bytes(), &mut pixels, size, size, 0);
    pixels
}
