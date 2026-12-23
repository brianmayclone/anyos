// Test-only inputs shared by the host driver and allocation tests.
use wpa_core::{Cipher, Mode, Pmk};

pub const STA: [u8; 6] = [0x02, 0xca, 0x11, 0xab, 0x1e, 0x01];
pub const AP: [u8; 6] = [0x06, 0xde, 0xca, 0xfb, 0xad, 0x02];
pub const CCMP: Mode = Mode::Wpa2(Cipher::Ccmp128);
pub const MODES: [Mode; 4] = [
    CCMP,
    Mode::Wpa1(Cipher::Tkip),
    Mode::Wpa1(Cipher::Ccmp128),
    Mode::Wpa2(Cipher::Tkip),
];

pub fn psk_modes() -> impl Iterator<Item = Mode> {
    let modes = MODES.into_iter();
    #[cfg(feature = "pmf")]
    let modes = modes.chain([Mode::Wpa2Pmf, Mode::Wpa2PmfSha256]);
    modes
}

pub fn vector(name: &str) -> Vec<u8> {
    let value = include_str!("../vectors.txt")
        .lines()
        .filter_map(|s| s.split_once(' '))
        .find(|(label, _)| *label == name)
        .unwrap_or_else(|| panic!("unknown vector {name}"))
        .1;
    hex::decode(value).unwrap()
}

pub fn prefix(mode: Mode) -> &'static str {
    match mode {
        CCMP => "ccmp",
        Mode::Wpa1(Cipher::Tkip) => "wpa_tkip",
        Mode::Wpa1(Cipher::Ccmp128) => "wpa_ccmp",
        Mode::Wpa2(Cipher::Tkip) => "rsn_tkip",
        #[cfg(feature = "pmf")]
        Mode::Wpa2Pmf => "pmf",
        #[cfg(feature = "pmf")]
        Mode::Wpa2PmfSha256 => "psk256",
        #[cfg(feature = "wpa3")]
        Mode::Wpa3(wpa_core::PweMethod::Loop) => "sae",
        #[cfg(feature = "wpa3")]
        Mode::Wpa3(wpa_core::PweMethod::Direct) => "h2e",
        #[cfg(feature = "owe")]
        Mode::Owe => "owe",
        _ => panic!("missing fixture for {mode:?}"),
    }
}

pub fn fixture(mode: Mode, field: &str) -> Vec<u8> {
    vector(&format!("{}_{field}", prefix(mode)))
}

pub fn raw_pmk() -> Pmk {
    Pmk::new(vector("pmk").try_into().unwrap())
}

pub fn roam_ap() -> [u8; 6] {
    vector("roam_ap").try_into().unwrap()
}
