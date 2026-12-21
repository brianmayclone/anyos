//! Network status at menu-bar size. Coordinates below are eighth-pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Link {
    Offline,
    Ethernet,
    Wireless,
}

pub(super) fn select(wifi_connected: bool, selected_wifi: bool, link: bool) -> Link {
    if wifi_connected || (selected_wifi && link) {
        Link::Wireless
    } else if link {
        Link::Ethernet
    } else {
        Link::Offline
    }
}

fn inside(link: Link, x: i32, y: i32) -> bool {
    let square = |v: i32| v * v;
    match link {
        Link::Wireless => {
            let up = 42 - y;
            let radius = square(x) + square(up);
            radius <= square(12)
                || (up > 0
                    && x.abs() * 4 <= up * 5
                    && matches!(radius, 676..=1764 | 2916..=4900 | 6724..=9604))
        }
        Link::Ethernet => {
            let dx = (x.abs() - 44).max(0);
            let dy = ((y + 10).abs() - 26).max(0);
            (36..=256).contains(&(square(dx) + square(dy)))
                || (x.abs() <= 9 && (32..=50).contains(&y))
                || (x.abs() <= 33 && (45..=55).contains(&y))
        }
        Link::Offline => {
            // A diagonal break distinguishes this from a weak Wi-Fi link.
            let r = square(x) + square(y);
            let diagonal = (x - y).abs();
            if diagonal <= 9 {
                return r <= square(69);
            }
            if diagonal < 19 {
                return false;
            }
            (square(45)..=square(56)).contains(&r)
                || (y.abs() <= 5 && x.abs() <= 49)
                || (square(40)..=square(60)).contains(&(square(2 * x) + square(y)))
        }
    }
}

pub(super) fn render(link: Link, color: u32) -> [u32; 256] {
    let mut pixels = [0; 256];
    for (i, dst) in pixels.iter_mut().enumerate() {
        let x = (i as i32 % 16 - 8) * 8;
        let y = (i as i32 / 16 - 8) * 8;
        let mut coverage = 0u32;
        for dy in [1, 3, 5, 7] {
            for dx in [1, 3, 5, 7] {
                coverage += inside(link, x + dx, y + dy) as u32;
            }
        }
        if coverage != 0 {
            *dst = (((coverage * 255 + 8) / 16) << 24) | (color & 0x00ff_ffff);
        }
    }
    pixels
}
