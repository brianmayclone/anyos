//! Network status at menu-bar size.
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

/// Whether a point belongs to the symbol. Its centre is the origin, and the
/// unit is a sixteenth of a logical pixel.
pub(super) fn inside(link: Link, x: i32, y: i32) -> bool {
    let square = |v: i32| v * v;
    match link {
        Link::Wireless => {
            let up = 84 - y;
            let radius = square(x) + square(up);
            radius <= square(24)
                || (up > 0
                    && x.abs() * 4 <= up * 5
                    && matches!(radius, 2704..=7056 | 11664..=19600 | 26896..=38416))
        }
        Link::Ethernet => {
            let dx = (x.abs() - 88).max(0);
            let dy = ((y + 20).abs() - 52).max(0);
            (144..=1024).contains(&(square(dx) + square(dy)))
                || (x.abs() <= 18 && (64..=100).contains(&y))
                || (x.abs() <= 66 && (90..=110).contains(&y))
        }
        Link::Offline => {
            // A diagonal break distinguishes this from a weak Wi-Fi link.
            let r = square(x) + square(y);
            let diagonal = (x - y).abs();
            if diagonal <= 18 {
                return r <= square(138);
            }
            if diagonal < 38 {
                return false;
            }
            (square(90)..=square(112)).contains(&r)
                || (y.abs() <= 10 && x.abs() <= 98)
                || (square(80)..=square(120)).contains(&(square(2 * x) + square(y)))
        }
    }
}
