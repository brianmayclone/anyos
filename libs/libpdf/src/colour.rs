//! Colour spaces, functions and gradients.
use crate::object::{File, Value};
use alloc::vec::Vec;

/// x86 programs of anyOS have no `f64::powf` in `core`; this is exact enough for colours.
fn power(x: f64, n: f64) -> f64 {
    if n == 1. {
        return x;
    }
    if x <= 0. {
        return if n == 0. { 1. } else { 0. };
    }
    // x = m * 2^e with m around 1, then the series of the area tangent.
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits(bits & 0x000f_ffff_ffff_ffff | 1023 << 52);
    if m > 1.414 {
        m /= 2.;
        e += 1;
    }
    let t = (m - 1.) / (m + 1.);
    let (mut log, mut part) = (0., t);
    for k in 0..12 {
        log += part / (2 * k + 1) as f64;
        part *= t * t;
    }
    let y = (n * (2. * log + e as f64 * core::f64::consts::LN_2)).clamp(-700., 700.);
    let whole = (y / core::f64::consts::LN_2) as i64;
    let rest = y - whole as f64 * core::f64::consts::LN_2;
    let (mut sum, mut part) = (1., 1.);
    for k in 1..18 {
        part *= rest / k as f64;
        sum += part;
    }
    sum * f64::from_bits(((whole + 1023) as u64) << 52)
}

/// The results of a function of one number.
pub fn calculate(file: &File, function: &Value, x: f64, deep: usize) -> Vec<f64> {
    let function = file.follow(function);
    if deep > 8 {
        return Vec::new();
    }
    if let Value::Array(parts) = function {
        return parts.iter().take(32).map(|f| calculate(file, f, x, deep + 1).first().copied().unwrap_or(0.)).collect();
    }
    let pair = |key: &str| match file.numbers(file.entry(function, key), 2)[..] {
        [a, b] => (a, b),
        _ => (0., 1.),
    };
    let (low, high) = pair("Domain");
    let x = if x < low { low } else if x > high { high } else { x };
    match file.entry(function, "FunctionType").number().map(|n| n as i32) {
        Some(2) => {
            let list = |key, other| {
                let v = file.numbers(file.entry(function, key), 32);
                if v.is_empty() { Vec::from([other]) } else { v }
            };
            let (from, to) = (list("C0", 0.), list("C1", 1.));
            let p = power(x, file.entry(function, "N").number().unwrap_or(1.));
            from.iter().zip(&to).map(|(a, b)| a + p * (b - a)).collect()
        }
        Some(3) => {
            let parts = file.entry(function, "Functions").array();
            let (bounds, code) = (file.numbers(file.entry(function, "Bounds"), 256), file.numbers(file.entry(function, "Encode"), 514));
            if parts.is_empty() || bounds.len() + 1 < parts.len() || code.len() < 2 * parts.len() {
                return Vec::new();
            }
            let i = bounds[..parts.len() - 1].iter().take_while(|b| x >= **b).count();
            let a = if i > 0 { bounds[i - 1] } else { low };
            let b = if i + 1 < parts.len() { bounds[i] } else { high };
            let at = if b > a { (x - a) / (b - a) } else { 0. };
            calculate(file, &parts[i], code[2 * i] + at * (code[2 * i + 1] - code[2 * i]), deep + 1)
        }
        Some(0) => {
            let size = file.numbers(file.entry(function, "Size"), 1).first().copied().unwrap_or(0.) as usize;
            let range = file.numbers(file.entry(function, "Range"), 64);
            let bytes = file.limited(function, "BitsPerSample", 0., 32., 8.) as usize / 8;
            let (results, Some((data, None))) = (range.len() / 2, file.unpack(function)) else { return Vec::new() };
            if size == 0 || results == 0 || !(1..=2).contains(&bytes) || data.len() / (results * bytes) < size {
                return Vec::new();
            }
            let at = if high > low { (x - low) / (high - low) * (size - 1) as f64 } else { 0. };
            let i = (at as usize).min(size - 1);
            let sample = |i: usize, k: usize| {
                let p = (i * results + k) * bytes;
                if bytes == 1 { data[p] as f64 / 255. } else { u16::from_be_bytes([data[p], data[p + 1]]) as f64 / 65535. }
            };
            (0..results).map(|k| {
                let (a, b) = (sample(i, k), sample((i + 1).min(size - 1), k));
                range[2 * k] + (a + (at - i as f64) * (b - a)) * (range[2 * k + 1] - range[2 * k])
            }).collect()
        }
        _ => Vec::new(),
    }
}

/// How many numbers a colour has. Nothing for patterns.
pub fn parts(file: &File, space: &Value) -> usize {
    let one = |v: &Value| match v {
        Value::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"G" | b"CalGray" | b"Indexed" | b"I" | b"Separation" => 1,
            b"DeviceRGB" | b"RGB" | b"CalRGB" | b"Lab" => 3,
            b"DeviceCMYK" | b"CMYK" => 4,
            _ => 0,
        },
        _ => 0,
    };
    let Value::Array(list) = space else { return one(space) };
    let (Some(kind), second) = (list.first().map(|v| file.follow(v)), list.get(1).unwrap_or(&Value::Null)) else { return 0 };
    if kind.is("ICCBased") {
        file.limited(second, "N", 1., 4., 3.) as usize
    } else if kind.is("DeviceN") {
        file.follow(second).array().len().min(32)
    } else {
        one(kind)
    }
}

/// Profiles are not applied: spaces with three parts count as sRGB.
pub fn to_rgb(file: &File, space: &Value, v: &[f64], deep: usize) -> [f64; 3] {
    let list = space.array();
    let kind = list.first().map_or(&Value::Null, |k| file.follow(k));
    if deep < 4 && list.len() > 3 && (kind.is("Separation") || (kind.is("DeviceN") && v.len() == 1)) {
        // Ink of its own, given by a function to colours of the space behind it.
        let ink = v.first().copied().unwrap_or(0.);
        let other = calculate(file, &list[3], ink, 0);
        return if other.is_empty() { [1. - ink.clamp(0., 1.); 3] } else { to_rgb(file, file.follow(&list[2]), &other, deep + 1) };
    }
    let u = |i: usize| v[i].clamp(0., 1.);
    match v.len() {
        1 => [u(0); 3],
        3 if kind.is("Lab") => [(v[0] / 100.).clamp(0., 1.); 3],
        3 => [u(0), u(1), u(2)],
        4 => {
            // Printed inks are not as pure as light. Between their mixtures the
            // colour is interpolated.
            const INKS: [[f64; 3]; 8] = [[1., 1., 1.], [0., 0.68, 0.94], [0.93, 0., 0.55], [0.18, 0.19, 0.57],
                [1., 0.95, 0.], [0., 0.65, 0.31], [0.93, 0.11, 0.14], [0.21, 0.21, 0.22]];
            let share = |n: usize| (0..3).map(|i| if n >> i & 1 == 1 { u(i) } else { 1. - u(i) }).product::<f64>();
            core::array::from_fn(|k| (0..8).map(|n| share(n) * INKS[n][k]).sum::<f64>() * (1. - u(3)))
        }
        _ => [0.; 3],
    }
}

/// The colours of a gradient at equal distances from 0 to 1.
pub fn ramp(file: &File, shading: &Value) -> Vec<[f64; 3]> {
    const STEPS: usize = 64;
    let (space, function) = (file.entry(shading, "ColorSpace"), file.entry(shading, "Function"));
    let domain = file.numbers(file.entry(shading, "Domain"), 2);
    let (low, high) = if let [a, b] = domain[..] { (a, b) } else { (0., 1.) };
    let colours: Vec<_> = (0..=STEPS).map(|i| calculate(file, function, low + (high - low) * i as f64 / STEPS as f64, 0)).collect();
    if colours.iter().any(|c| c.is_empty()) {
        return Vec::new();
    }
    colours.iter().map(|c| to_rgb(file, space, c, 0)).collect()
}
