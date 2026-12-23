//! The time zones that Windows itself lists in the registry. Programs look up
//! the current zone there and offer the others for appointments.
use crate::rootfs::{ensure_dir, path_exists};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs;

/// Month, week (5 is the last one) and hour of a change on a Sunday, first
/// back to standard time, then to daylight time.
type Rule = Option<[[u16; 3]; 2]>;
const NONE: Rule = None;
const US: Rule = Some([[11, 1, 2], [3, 2, 2]]);
const AZORES: Rule = Some([[10, 5, 1], [3, 5, 0]]);
const BRITAIN: Rule = Some([[10, 5, 2], [3, 5, 1]]);
const EUROPE: Rule = Some([[10, 5, 3], [3, 5, 2]]);
const EAST_EUROPE: Rule = Some([[10, 5, 4], [3, 5, 3]]);
const AUSTRALIA: Rule = Some([[4, 1, 3], [10, 1, 2]]);
const NEW_ZEALAND: Rule = Some([[4, 1, 3], [9, 5, 2]]);

/// Name, minutes from local time to UTC, places, and rule.
const ZONES: [(&str, i32, &str, Rule); 59] = [
    ("Dateline Standard Time", 720, "International Date Line West", NONE),
    ("UTC-11", 660, "Coordinated Universal Time-11", NONE),
    ("Hawaiian Standard Time", 600, "Hawaii", NONE),
    ("Alaskan Standard Time", 540, "Alaska", US),
    ("Pacific Standard Time", 480, "Pacific Time (US & Canada)", US),
    ("US Mountain Standard Time", 420, "Arizona", NONE),
    ("Mountain Standard Time", 420, "Mountain Time (US & Canada)", US),
    ("Central Standard Time", 360, "Central Time (US & Canada)", US),
    ("Canada Central Standard Time", 360, "Saskatchewan", NONE),
    ("Central Standard Time (Mexico)", 360, "Guadalajara, Mexico City, Monterrey", NONE),
    ("Eastern Standard Time", 300, "Eastern Time (US & Canada)", US),
    ("SA Pacific Standard Time", 300, "Bogota, Lima, Quito", NONE),
    ("Atlantic Standard Time", 240, "Atlantic Time (Canada)", US),
    ("Newfoundland Standard Time", 210, "Newfoundland", US),
    ("E. South America Standard Time", 180, "Brasilia", NONE),
    ("Argentina Standard Time", 180, "City of Buenos Aires", NONE),
    ("UTC-02", 120, "Coordinated Universal Time-02", NONE),
    ("Azores Standard Time", 60, "Azores", AZORES),
    ("Cape Verde Standard Time", 60, "Cabo Verde Is.", NONE),
    ("UTC", 0, "Coordinated Universal Time", NONE),
    ("GMT Standard Time", 0, "Dublin, Edinburgh, Lisbon, London", BRITAIN),
    ("Greenwich Standard Time", 0, "Monrovia, Reykjavik", NONE),
    ("W. Europe Standard Time", -60, "Amsterdam, Berlin, Bern, Rome, Stockholm, Vienna", EUROPE),
    ("Central Europe Standard Time", -60, "Belgrade, Bratislava, Budapest, Ljubljana, Prague", EUROPE),
    ("Romance Standard Time", -60, "Brussels, Copenhagen, Madrid, Paris", EUROPE),
    ("Central European Standard Time", -60, "Sarajevo, Skopje, Warsaw, Zagreb", EUROPE),
    ("W. Central Africa Standard Time", -60, "West Central Africa", NONE),
    ("GTB Standard Time", -120, "Athens, Bucharest", EAST_EUROPE),
    ("FLE Standard Time", -120, "Helsinki, Kyiv, Riga, Sofia, Tallinn, Vilnius", EAST_EUROPE),
    ("South Africa Standard Time", -120, "Harare, Pretoria", NONE),
    ("Turkey Standard Time", -180, "Istanbul", NONE),
    ("Russian Standard Time", -180, "Moscow, St. Petersburg", NONE),
    ("Arab Standard Time", -180, "Kuwait, Riyadh", NONE),
    ("E. Africa Standard Time", -180, "Nairobi", NONE),
    ("Iran Standard Time", -210, "Tehran", NONE),
    ("Arabian Standard Time", -240, "Abu Dhabi, Muscat", NONE),
    ("Afghanistan Standard Time", -270, "Kabul", NONE),
    ("Pakistan Standard Time", -300, "Islamabad, Karachi", NONE),
    ("India Standard Time", -330, "Chennai, Kolkata, Mumbai, New Delhi", NONE),
    ("Sri Lanka Standard Time", -330, "Sri Jayawardenepura", NONE),
    ("Nepal Standard Time", -345, "Kathmandu", NONE),
    ("Bangladesh Standard Time", -360, "Dhaka", NONE),
    ("Myanmar Standard Time", -390, "Yangon (Rangoon)", NONE),
    ("SE Asia Standard Time", -420, "Bangkok, Hanoi, Jakarta", NONE),
    ("China Standard Time", -480, "Beijing, Chongqing, Hong Kong, Urumqi", NONE),
    ("Singapore Standard Time", -480, "Kuala Lumpur, Singapore", NONE),
    ("Taipei Standard Time", -480, "Taipei", NONE),
    ("W. Australia Standard Time", -480, "Perth", NONE),
    ("Tokyo Standard Time", -540, "Osaka, Sapporo, Tokyo", NONE),
    ("Korea Standard Time", -540, "Seoul", NONE),
    ("AUS Central Standard Time", -570, "Darwin", NONE),
    ("Cen. Australia Standard Time", -570, "Adelaide", AUSTRALIA),
    ("E. Australia Standard Time", -600, "Brisbane", NONE),
    ("AUS Eastern Standard Time", -600, "Canberra, Melbourne, Sydney", AUSTRALIA),
    ("Central Pacific Standard Time", -660, "Solomon Is., New Caledonia", NONE),
    ("New Zealand Standard Time", -720, "Auckland, Wellington", NEW_ZEALAND),
    ("UTC+12", -720, "Coordinated Universal Time+12", NONE),
    ("Tonga Standard Time", -780, "Nuku'alofa", NONE),
    ("Line Islands Standard Time", -840, "Kiritimati Island", NONE),
];
const UTC: &str = "Coordinated Universal Time";
const VERSION: &str = "KSOFTWARE/KMICROSOFT/KWINDOWS~0020NT/KCURRENTVERSION";

/// Both registry views share the list, see registry.c. It lives in the
/// 64-bit one, the other only has the keys above it.
fn version(drive: &str, view: char) -> String {
    format!("{drive}/Windows/WXERegistry/80000002{view}/{VERSION}")
}

fn list(drive: &str) -> String {
    format!("{}/KTIME~0020ZONES", version(drive, '6'))
}

fn text(value: &str) -> Vec<u8> {
    let mut record = 1u32.to_le_bytes().to_vec();
    for unit in value.encode_utf16().chain(core::iter::once(0)) {
        record.extend_from_slice(&unit.to_le_bytes());
    }
    record
}

/// REG_TZI_FORMAT: bias, standard bias, daylight bias, and the two changes.
fn format_rule(bias: i32, rule: Rule) -> Vec<u8> {
    let mut record = 3u32.to_le_bytes().to_vec();
    for value in [bias, 0, if rule.is_some() { -60 } else { 0 }] {
        record.extend_from_slice(&value.to_le_bytes());
    }
    for [month, week, hour] in rule.unwrap_or_default() {
        for value in [0, month, 0, week, hour, 0, 0, 0] {
            record.extend_from_slice(&value.to_le_bytes());
        }
    }
    record
}

fn names(name: &str, bias: i32, places: &str) -> (String, String, String) {
    let offset = match bias {
        0 => String::from("(UTC)"),
        _ => format!("(UTC{}{:02}:{:02})", if bias > 0 { '-' } else { '+' }, bias.abs() / 60, bias.abs() % 60),
    };
    let standard = if name == "UTC" { UTC } else { name };
    (format!("{offset} {places}"), String::from(standard), standard.replace(" Standard Time", " Daylight Time"))
}

/// Registry file name of a key, see component() in registry.c.
fn component(name: &str) -> String {
    let mut out = String::from("K");
    for c in name.chars().map(|c| c.to_ascii_uppercase()) {
        match c {
            'A'..='Z' | '0'..='9' | '_' | '-' => out.push(c),
            _ => out.push_str(&format!("~{:04X}", c as u32)),
        }
    }
    out
}

fn create(drive: &str, key: &str) -> bool {
    key.match_indices('/').filter(|(at, _)| *at > drive.len()).all(|(end, _)| ensure_dir(&key[..end])) && ensure_dir(key)
}

/// The last zone is complete, and so are those before it.
pub(crate) fn present(drive: &str) -> bool {
    let last = component(ZONES[ZONES.len() - 1].0);
    path_exists(&format!("{}/{last}/VTZI", list(drive)))
}

/// Existing zones stay as they are. The rule is written last, so an
/// interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    if present(drive) {
        return true;
    }
    let list = list(drive);
    create(drive, &version(drive, '3'))
        && create(drive, &list)
        && ZONES.iter().all(|(name, bias, places, rule)| {
            let key = format!("{list}/{}", component(name));
            if path_exists(&format!("{key}/VTZI")) {
                return true;
            }
            let (display, standard, daylight) = names(name, *bias, places);
            ensure_dir(&key)
                && fs::write_bytes(&format!("{key}/VDISPLAY"), &text(&display)).is_ok()
                && fs::write_bytes(&format!("{key}/VSTD"), &text(&standard)).is_ok()
                && fs::write_bytes(&format!("{key}/VDLT"), &text(&daylight)).is_ok()
                && fs::write_bytes(&format!("{key}/VTZI"), &format_rule(*bias, *rule)).is_ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_entries() {
        let berlin = ZONES.iter().find(|zone| zone.0 == "W. Europe Standard Time").unwrap();
        let rule = format_rule(berlin.1, berlin.3);
        assert_eq!(rule.len(), 4 + 44);
        assert_eq!(rule[4..8], (-60i32).to_le_bytes());
        assert_eq!(rule[12..16], (-60i32).to_le_bytes());
        assert_eq!(rule[18..26], [10, 0, 0, 0, 5, 0, 3, 0]);
        assert_eq!(rule[34..42], [3, 0, 0, 0, 5, 0, 2, 0]);
        assert_eq!(names(berlin.0, berlin.1, "Berlin").0, "(UTC+01:00) Berlin");
        assert_eq!(names(berlin.0, berlin.1, "").2, "W. Europe Daylight Time");
        assert_eq!(names("UTC", 0, UTC).1, UTC);
        assert_eq!(component(berlin.0), "KW~002E~0020EUROPE~0020STANDARD~0020TIME");
    }
}
