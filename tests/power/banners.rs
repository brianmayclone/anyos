//! Run only in a fresh English test session with desktop.asl or rearm.asl.
#![no_std]
#![no_main]

use anyos_std::{format, fs, json::Value, process, sys, user_dirs};
anyos_std::entry!(main);

fn main() {
    let mut args = [0; 64];
    let rearm = process::args(&mut args)
        .split_whitespace()
        .any(|a| a == "rearm");
    let levels = [15, 19, 14, 5, 8, 4, 9, 3, 20, 13, 5];
    let mut seen = 0;
    let mut last = None;
    // Require 12 consecutive charging snapshots before checking the newest entries first.
    let mut charging = 0;
    for _ in 0..360 {
        if let Some(p) = sys::power_sources() {
            if rearm && p.plugged_in == Some(false) && p.percent != last {
                last = p.percent;
                if last != Some(63) {
                    assert_eq!(last, levels.get(seen).copied());
                    anyos_std::println!("Battery step {}%", levels[seen]);
                    seen += 1;
                }
            }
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
    const LOW: &str = "Low battery";
    const CRITICAL: &str = "Battery critically low";
    let expected: &[(&str, &str)] = if rearm {
        assert_eq!(seen, levels.len());
        &[
            (CRITICAL, "5%"),
            (LOW, "13%"),
            (CRITICAL, "3%"),
            (CRITICAL, "5%"),
            (LOW, "15%"),
        ]
    } else {
        &[(CRITICAL, "4%"), (LOW, "14%")]
    };
    let mut found = 0;
    for entry in history["notifications"].as_array().unwrap() {
        let title = entry["title"].as_str().unwrap_or("");
        if expected.iter().any(|&(name, _)| title == name) {
            let &(name, percent) = expected.get(found).expect("extra battery warning");
            assert_eq!(title, name);
            let message = format!("{} · Connect the power adapter.", percent);
            assert_eq!(entry["message"].as_str(), Some(message.as_str()));
            found += 1;
        }
    }
    assert_eq!(found, expected.len());
    if rearm {
        anyos_std::println!("PASS battery history rearmed");
        return;
    }
    anyos_std::println!("PASS battery history 14%, 4%, charging 70%");
}
