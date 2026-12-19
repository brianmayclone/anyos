//! Desktop storage artwork. Geometry is in a 256-unit square, sampled at
//! the actual display scale. No bitmap enlargement or per-machine assets.
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Case {
    Metal,
    Portable,
    Card,
    Optical,
    Network,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    None,
    Any,
    Windows,
    Linux,
    Usb,
    Network,
}

pub fn style(root: bool, fs: &str, bus: u8, removable: bool) -> (Case, Mark) {
    if fs.eq_ignore_ascii_case("iso9660") {
        return (Case::Optical, Mark::None);
    }
    if fs.eq_ignore_ascii_case("smb") {
        return (Case::Network, Mark::Network);
    }
    let body = match bus {
        4 => Case::Card,
        3 => Case::Portable,
        _ if removable => Case::Portable,
        _ => Case::Metal,
    };
    let mark = if root || fs.eq_ignore_ascii_case("corefs") {
        Mark::Any
    } else if fs.eq_ignore_ascii_case("ntfs") {
        Mark::Windows
    } else if ["ext2", "ext3", "ext4", "btrfs", "xfs"]
        .iter()
        .any(|v| fs.eq_ignore_ascii_case(v))
    {
        Mark::Linux
    } else if bus == 3 {
        Mark::Usb
    } else {
        Mark::None
    };
    (body, mark)
}

fn rect(x: i32, y: i32, w: i32, h: i32, r: i32) -> bool {
    let a = (x.abs() - w + r).max(0);
    let b = (y.abs() - h + r).max(0);
    a * a + b * b <= r * r
}

fn steel(t: i32) -> u32 {
    let t = t.clamp(0, 255) as u32;
    0xff000000 | (t.saturating_sub(6) << 16) | (t << 8) | (t + 9).min(255)
}

// Front face with an inset seam, chamfer, and a narrow recessed status light.
fn chassis(x: i32, y: i32, portable: bool) -> u32 {
    let w = if portable { 82 } else { 113 };
    let u = x.abs();
    let top = if portable { 20 } else { 38 };
    let height = if portable { 177 } else { 136 };
    let f = y - top;
    let a = u * 256 / (w - ((height - f).max(0) / 8)).max(1);
    let mut color = 0;
    if rect(x, y - 202, w - 3, 13, 13) {
        color = 0x42061320;
    }
    if rect(x, y - 180, w, 28, 21) || (y >= 155 && y <= 184 && u < w - 4) {
        let bevel = (w - u).clamp(0, 15);
        color = steel(70 + bevel * 5 - (y - 177).abs() / 2 + (50 - (x + 55).abs()).max(0) / 3);
        if !portable && y > 184 && y < 194 && (-17..=28).contains(&x) && x.rem_euclid(8) < 4 {
            color = steel(72);
        }
        if y >= 205 {
            color = steel(55);
        }
        if y < 202 && y >= 199 {
            color = steel(85 + bevel * 4);
        }
        if rect(x + 55, y - 189, 13, 4, 4) {
            color = 0xff252d33;
        }
        if rect(x + 55, y - 189, 10, 2, 2) {
            color = 0xff91ffe2;
        }
    }
    if rect(a * w / 256, f - height / 2, w, height / 2, 20) {
        let grain = ((y * 83 + (x / 15) * 13) & 7) - 4;
        let shine = (95 - (x + f / 2 + 12).abs()).max(0);
        let shade = if portable { 100 } else { 0 };
        color = steel(182 + (height - f) * 45 / height + shine / 3 + grain - shade);
        if !rect(a * w / 256, f - height / 2, w - 3, height / 2 - 3, 18) {
            color = steel(if f < height / 2 { 249 } else { 129 });
        } else if !rect(a * w / 256, f - height / 2, w - 5, height / 2 - 5, 17) {
            color = steel(240 - shade / 2);
        }
        // A narrow, satin inset at the rear edge.
        if rect(x, f - 17, w / 2, 2, 2) {
            color = steel(174 - shade);
        }
    }
    color
}

fn body(kind: Case, x: i32, y: i32) -> u32 {
    match kind {
        Case::Metal | Case::Portable => chassis(x, y, kind == Case::Portable),
        Case::Optical => {
            let y = y - 125;
            let r = x * x + y * y;
            if !(265..=11900).contains(&r) {
                return 0;
            }
            if r > 11500 || r < 430 {
                return steel(92);
            }
            if r < 1120 {
                return steel(210);
            }
            let band = |v: i32| (158 + (100 - v.abs()).max(0)).min(255) as u32;
            0xff000000 | (band(x - y / 2) << 16) | (band(y + x / 2) << 8) | band(x + y)
        }
        Case::Network => {
            for top in [33, 95, 157] {
                let v = y - top;
                if rect(x, v - 28, 106, 28, 12) {
                    if rect(x + 78, v - 28, 6, 6, 6) {
                        return 0xff75f3c6;
                    }
                    if rect(x - 17, v - 28, 57, 6, 5) {
                        return 0xff1a212d;
                    }
                    return steel(124 - v + (102 - x.abs()).min(15) * 3);
                }
            }
            0
        }
        Case::Card => {
            if !rect(x, y - 127, 81, 106, 12) || y - x < -13 {
                return 0;
            }
            if y < 71 && x.abs() < 54 && (x + 56) % 16 < 11 {
                return 0xffe6c27c;
            }
            if rect(x, y - 146, 70, 62, 7) {
                return if y < 117 {
                    0xff4076bc
                } else {
                    steel(241 - y / 4)
                };
            }
            steel(65 - y / 11)
        }
    }
}

fn badge(mark: Mark, x: i32, y: i32) -> Option<u32> {
    let r = x * x + y * y;
    if mark == Mark::None || r > 2025 {
        return None;
    }
    if r > 1764 {
        return Some(0xfff3f6fb);
    }
    let black = 0xff172232;
    let white = 0xffffffff;
    let color = match mark {
        Mark::Any => {
            let dot = rect(x + 21, y - 13, 5, 5, 5);
            let a = rect(x - 6, y - 5, 16, 13, 10) && !rect(x - 6, y - 5, 7, 5, 4)
                || rect(x - 18, y, 5, 18, 4)
                || rect(x - 6, y + 11, 16, 9, 9) && !rect(x - 4, y + 8, 10, 4, 4);
            if dot || a {
                white
            } else {
                steel(46 - y / 3)
            }
        }
        Mark::Windows => {
            if x.abs() > 2 && y.abs() > 2 && x.abs() < 24 && y.abs() < 24 {
                white
            } else {
                0xff0869c9
            }
        }
        Mark::Linux => {
            if rect(x, y + 7, 7, 4, 4) || rect(x.abs() - 13, y - 22, 10, 5, 4) {
                0xffffb426
            } else if rect(x, y - 9, 15, 12, 10) || rect(x.abs() - 7, y + 16, 4, 5, 4) {
                white
            } else if rect(x, y + 12, 15, 18, 14) || rect(x, y - 7, 24, 17, 14) {
                black
            } else {
                0xffd5e0ec
            }
        }
        Mark::Usb => {
            if rect(x, y, 3, 24, 2)
                || rect(x, y - 22, 7, 7, 7)
                || y < -13 && y >= -30 && 2 * x.abs() <= y + 30
                || rect(x + 17, y + 8, 5, 5, 5)
                || rect(x - 17, y + 14, 5, 5, 0)
                || x.abs() <= 19 && (x.abs() + y - 11).abs() < 4
                || rect(x.abs() - 17, y + 7, 3, 5, 1)
            {
                white
            } else {
                0xff226bb4
            }
        }
        Mark::Network => {
            if rect(x, y + 16, 9, 7, 3)
                || rect(x.abs() - 17, y - 15, 9, 7, 3)
                || rect(x, y - 1, 20, 3, 2)
                || rect(x, y + 7, 3, 7, 1)
                || rect(x.abs() - 17, y - 8, 3, 7, 1)
            {
                white
            } else {
                0xff277c85
            }
        }
        Mark::None => return None,
    };
    Some(color)
}

pub fn render(size: u32, kind: Case, mark: Mark) -> Vec<u32> {
    let mut out = vec![0; (size * size) as usize];
    let samples = if size < 80 { 4 } else { 2 };
    for (i, pixel) in out.iter_mut().enumerate() {
        let mut sum = [0u32; 4];
        for v in 0..samples {
            for u in 0..samples {
                let coord = |p: u32, s: u32| {
                    ((p * samples * 2 + 2 * s + 1) * 128 / (size * samples)) as i32
                };
                let x = coord(i as u32 % size, u) - 128;
                let y = coord(i as u32 / size, v);
                let rgba = badge(mark, x - 74, y - 188).unwrap_or_else(|| body(kind, x, y));
                let alpha = rgba >> 24;
                sum[3] += alpha;
                for c in 0..3 {
                    sum[c] += alpha * ((rgba >> (c * 8)) & 255);
                }
            }
        }
        if sum[3] > 0 {
            *pixel = (sum[3] / (samples * samples)) << 24;
            for c in 0..3 {
                *pixel |= (sum[c] / sum[3]) << (c * 8);
            }
        }
    }
    out
}
