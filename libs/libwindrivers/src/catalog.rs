//! Pages of the Microsoft Update Catalog. Only text is taken from them: names,
//! numbers and the address and digest of an archive.
extern crate alloc;
use alloc::{format, string::String, vec::Vec};

pub const SEARCH: &str = "https://www.catalog.update.microsoft.com/Search.aspx?q=";
pub const DOWNLOAD: &str = "https://www.catalog.update.microsoft.com/DownloadDialog.aspx";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    /// Earliest Windows version that it is for. Smaller is older.
    pub system: u32,
    /// Year, month and day as one number
    pub date: u32,
    pub bytes: usize,
    /// Empty if the page does not say
    pub version: String,
}
#[derive(Debug, PartialEq)]
pub struct Archive {
    pub url: String,
    pub sha256: [u8; 32],
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(&rest[..rest.find(end)?])
}
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn guid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() }
        })
}
/// The four numbers of a driver version, for comparing
pub fn numbers(version: &str) -> Option<[u32; 4]> {
    let mut out = [0; 4];
    let mut parts = version.trim().split('.');
    for n in &mut out {
        *n = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}
/// Version in its own column, or at the end of the title
fn version(column: &str, title: &str) -> String {
    let tail = title.rsplit([' ', '(']).next().unwrap_or("").trim_end_matches(')');
    let found = [column, tail].into_iter().find(|v| numbers(v).is_some());
    found.unwrap_or("").into()
}
/// Address of the search for a device
pub fn search(usb: bool, vendor: u16, device: u16) -> String {
    if usb {
        return format!("{SEARCH}USB%5CVID_{vendor:04X}%26PID_{device:04X}");
    }
    format!("{SEARCH}PCI%5CVEN_{vendor:04X}%26DEV_{device:04X}")
}
/// Address of the search for a board, as `[vendor, board]`. Makers of computers
/// have drivers for their boards alone.
pub fn search_board(vendor: u16, device: u16, board: [u16; 2]) -> String {
    format!("{}%26SUBSYS_{:04X}{:04X}", search(false, vendor, device), board[1], board[0])
}
/// Address of the page about an entry
pub fn details(id: &str) -> String {
    format!("https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid={id}")
}
/// What the page about an entry has where it lists the devices
pub const DEVICES: &str = "id=\"driverhwIDs\"";
/// Whether the page about an entry names this PCI device, either every board of
/// it or this one
pub fn names(page: &str, vendor: u16, device: u16, board: Option<[u16; 2]>) -> bool {
    let Some((_, list)) = page.split_once(DEVICES) else { return false };
    let list = list.to_ascii_lowercase().replace("&amp;", "&");
    let device = format!("pci\\ven_{vendor:04x}&dev_{device:04x}");
    let board = board.map(|[vendor, board]| format!("&subsys_{board:04x}{vendor:04x}"));
    list.match_indices(&device).any(|(at, _)| {
        let rest = list[at + device.len()..].split(|c: char| c.is_whitespace() || c == '<').next().unwrap_or("");
        !rest.contains("&subsys_") || board.as_ref().is_some_and(|b| rest.starts_with(b))
    })
}
/// Rows of the result, the most suitable first
pub fn entries(page: &str) -> Vec<Entry> {
    let mut found = Vec::new();
    for row in page.split("<tr id=\"").skip(1) {
        let Some(id) = row.get(..36).filter(|id| guid(id)) else { continue };
        let cell = |n: u32| between(row, &format!("{id}_C{n}_R"), "</td>")?.split_once('>');
        let text = |n| cell(n).map(|(_, t)| plain(t)).unwrap_or_default();
        if !text(3).starts_with("Drivers") {
            continue;
        }
        let title = between(row, "_link'", "</a>").and_then(|t| t.split_once('>'));
        let title = title.map(|(_, t)| plain(t)).unwrap_or_default();
        let mut date = [0u32; 3];
        for (out, part) in date.iter_mut().zip(text(4).split('/')) {
            *out = part.parse().unwrap_or(0);
        }
        let products = text(2);
        let order = ["Windows 10", "21H2", "22H2", "Windows 11", "24H2", "25H2", "26H1"];
        let named = |v: &&str| products.contains(*v);
        // A name without a number is Windows 11 in its first version, unless
        // a later version stands behind it.
        let late = order[4..].iter().position(named).map(|i| i + 4);
        let early = order[..3].iter().position(named);
        // Some makers name only their computer. Drivers for older systems
        // come last.
        let old = ["Windows 8", "Windows 7", "Vista", "XP", "Server"];
        let other = if old.iter().any(|v| products.contains(v)) { 9 } else { 3 };
        let system = early.or(late).or(order.iter().position(named)).unwrap_or(other);
        found.push(Entry {
            id: id.into(),
            version: version(&text(5), &title),
            title,
            system: system as u32,
            date: date[2] * 10_000 + date[0] * 100 + date[1],
            bytes: between(row, "_originalSize\">", "<").and_then(|n| n.parse().ok()).unwrap_or(0),
        });
    }
    found.sort_by(|a, b| a.system.cmp(&b.system).then(b.date.cmp(&a.date)));
    found
}
/// Form that asks for the archives of an entry
pub fn form(id: &str) -> String {
    let item = format!(
        "%5B%7B%22size%22%3A0%2C%22languages%22%3A%22%22%2C%22uidInfo%22%3A%22{id}%22%2C%22updateID%22%3A%22{id}%22%7D%5D"
    );
    format!("updateIDs={item}")
}
/// First archive in the answer. Only addresses of the update servers count.
pub fn archive(page: &str) -> Option<Archive> {
    let url = between(page, "files[0].url = '", "'")?;
    let host = url.strip_prefix("https://").or(url.strip_prefix("http://"))?.split('/').next()?;
    let known = host.ends_with(".windowsupdate.com") || host.ends_with(".update.microsoft.com");
    let clean = url.bytes().all(|c| c.is_ascii_graphic() && !b"\"'<>\\".contains(&c));
    if !known || !clean || !url.to_ascii_lowercase().ends_with(".cab") {
        return None;
    }
    let sha256 = base64(between(page, "files[0].sha256 = '", "'")?)?;
    Some(Archive { url: url.into(), sha256: sha256.try_into().ok()? })
}
fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, title: &str, products: &str, date: &str) -> String {
        format!(
            "<tr id=\"{id}_R0\" style=\"\"><td id=\"{id}_C1_R0\"><a id='{id}_link' class=\"x\">\n {title} </a></td>\
             <td id=\"{id}_C2_R0\">\n {products} </td><td id=\"{id}_C3_R0\"> Drivers (Networking) </td>\
             <td id=\"{id}_C4_R0\"> {date} </td><span id=\"{id}_originalSize\">123</span></tr>"
        )
    }
    #[test]
    fn finds_and_compares_versions() {
        assert_eq!(version("24.60.0.3", "Intel net"), "24.60.0.3");
        assert_eq!(version("n/a", "Realtek - Net - 1168.19.704.2024"), "1168.19.704.2024");
        assert_eq!(version("", "Intel Net Driver Update (12.19.2.66)"), "12.19.2.66");
        assert_eq!(version("n/a", "Intel - LAN - Gigabit CT"), "");
        assert!(numbers("12.19.2.66") > numbers("12.19.2.9"));
        assert_eq!(numbers("1.2.3"), None);
        assert_eq!(numbers("1.2.3.4.5"), None);
    }
    #[test]
    fn prefers_drivers_for_early_versions() {
        let id = |n: u8| format!("2a1b20b4-1f2c-4c0e-a46b-23e15fe0f2d{n}");
        let page = row(&id(4), "Older", "Windows 7, Windows Server 2008 R2", "1/2/2021")
            + &row(&id(5), "Maker", "Surface Hub 2S drivers", "4/4/2016")
            + &row(&id(1), "New", "Windows 11 Client, version 24H2 and later", "7/1/2026")
            + &row(&id(2), "Old", "Windows 10, Vibranium and later", "1/2/2020")
            + &row(&id(3), "Good", "Windows 10, Vibranium and later", "12/2/2024")
            + &row("not-a-guid", "Bad", "Windows 10", "1/1/2030");
        let all = entries(&page);
        let titles: Vec<_> = all.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Good", "Old", "Maker", "New", "Older"]);
        assert_eq!((all[0].date, all[0].bytes), (20241202, 123));
    }
    #[test]
    fn takes_archives_of_the_update_servers_only() {
        let page = |url: &str| {
            format!("x.files[0].url = '{url}';\nx.files[0].sha256 = 'WFeyAjcc16s0gXxQey54+55tGCKXXN8p/lkAWUJyrYk=';")
        };
        let good = archive(&page("https://catalog.s.download.windowsupdate.com/c/a.cab")).unwrap();
        assert_eq!((good.sha256[0], good.sha256[31]), (0x58, 0x89));
        for url in [
            "https://example.com/a.cab",
            "https://windowsupdate.com.example.com/a.cab",
            "https://a.windowsupdate.com/a.exe",
            "ftp://a.windowsupdate.com/a.cab",
        ] {
            assert_eq!(archive(&page(url)), None);
        }
    }
    /// Saved pages: search and download dialog
    #[test]
    fn reads_real_pages() {
        extern crate std;
        let Ok(folder) = std::env::var("CATALOG_PAGES") else { return };
        let read = |n: &str| std::fs::read_to_string(format!("{folder}/{n}")).unwrap();
        for e in entries(&read("s.html")) {
            std::println!("{} {} {} {}", e.system, e.date, e.bytes, e.title);
        }
        std::println!("{:?}", archive(&read("d.html")).unwrap().url);
    }
    #[test]
    fn details_name_the_boards() {
        let page = |id: &str| format!("<p>pci\\ven_10de&amp;dev_2b85</p><div id=\"driverhwIDs\"><div>\n {id}\n</div>");
        let gigabyte = Some([0x1458, 0x4199]);
        let acer = page("pci\\ven_10de&amp;dev_2b85&amp;subsys_a7611025");
        assert!(names(&acer, 0x10de, 0x2b85, Some([0x1025, 0xa761])));
        assert!(!names(&acer, 0x10de, 0x2b85, gigabyte));
        assert!(!names(&acer, 0x10de, 0x2b85, None));
        assert!(names(&page("PCI\\VEN_10DE&amp;DEV_2B85"), 0x10de, 0x2b85, gigabyte));
        assert!(!names(&page("pci\\ven_10de&amp;dev_2b8"), 0x10de, 0x2b85, gigabyte));
        assert!(search_board(0x10de, 0x2b85, [0x1458, 0x4199]).ends_with("DEV_2B85%26SUBSYS_41991458"));
    }
}
