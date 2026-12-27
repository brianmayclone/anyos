//! screensize WIDTH HEIGHT: changes the resolution as the Settings do, through
//! displayd. Without numbers it lists the sizes. For desktop_copy.py.
#![no_std]
#![no_main]

use anyos_std::{args, display, println, process};
use libdisplay_client::{DisplaydClient, OutputConfig};

anyos_std::entry!(main);

fn change(width: u32, height: u32) -> Option<u32> {
    let output = display::list(16).into_iter().find(|o| o.is_primary() && o.is_connected())?;
    let client = DisplaydClient::connect()?;
    let config = OutputConfig {
        edid_hash: output.edid_hash,
        mode_w: width,
        mode_h: height,
        ..OutputConfig::default()
    };
    let status = client.set_output_config(&config);
    client.disconnect();
    status
}

fn main() {
    let mut buffer = [0u8; 64];
    let words = args::parse(process::args(&mut buffer), b"");
    let number = |i: usize| words.positional.get(i).and_then(|w| w.parse::<u32>().ok());
    if let (Some(width), Some(height)) = (number(0), number(1)) {
        let status = change(width, height);
        let now = display::list(16).into_iter().find(|o| o.is_primary()).map(|o| (o.current_w, o.current_h));
        println!("SIZE {}x{} answer {:?} now {:?}", width, height, status, now);
    } else {
        for (width, height) in display::modes(0) {
            println!("SIZE offered {}x{}", width, height);
        }
        println!("SIZE end");
    }
}
