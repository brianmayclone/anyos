//! Run only in a fresh English test session with desktop.asl.
#![no_std]
#![no_main]

use anyos_std::{format, fs, json::Value, process, sys, user_dirs};
anyos_std::entry!(main);

fn main() {
    // Require 12 consecutive charging snapshots before checking the newest entries first.
    let mut charging = 0;
    for _ in 0..180 {
        if let Some(p) = sys::power_sources() {
            if p.plugged_in == Some(true) && p.state == Some(2) && p.percent == Some(70) {
                charging += 1;
                if charging == 12 {
                    break;
                }
            } else {
                charging = 0;
            }
        } else {
            charging = 0;
        }
        process::sleep(500);
    }
    assert_eq!(charging, 12);
    let path = format!("{}/notifications.json", user_dirs::private_temp().unwrap());
    let text = fs::read_to_string(&path).unwrap();
    let history = Value::parse(&text).unwrap();
    let expected = [("Battery critically low", "4%"), ("Low battery", "14%")];
    let mut found = 0;
    for entry in history["notifications"].as_array().unwrap() {
        let title = entry["title"].as_str().unwrap_or("");
        if expected.iter().any(|&(name, _)| title == name) {
            let (name, percent) = expected[found];
            assert_eq!(title, name);
            let message = format!("{} · Connect the power adapter.", percent);
            assert_eq!(entry["message"].as_str(), Some(message.as_str()));
            found += 1;
        }
    }
    assert_eq!(found, 2);
    anyos_std::println!("PASS battery history 14%, 4%, charging 70%");
}
