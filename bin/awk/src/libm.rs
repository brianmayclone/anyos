//! Square root, logarithm, exponential function, sine and cosine for a program
//! without a C library.

pub fn sqrt(x: f64) -> f64 {
    if x < 0.0 {
        return 0.0;
    }
    if x == 0.0 {
        return 0.0;
    }
    let mut guess = x / 2.0;
    for _ in 0..64 {
        guess = (guess + x / guess) / 2.0;
    }
    guess
}

pub fn sin(x: f64) -> f64 {
    // Taylor series: sin(x) = x - x^3/3! + x^5/5! - ...
    let x = normalize_angle(x);
    let mut result = 0.0;
    let mut term = x;
    let mut n = 1i32;
    for _ in 0..12 {
        result += term;
        n += 2;
        term *= -x * x / ((n - 1) as f64 * n as f64);
    }
    result
}

pub fn cos(x: f64) -> f64 {
    let x = normalize_angle(x);
    let mut result = 0.0;
    let mut term = 1.0;
    let mut n = 0i32;
    for _ in 0..12 {
        result += term;
        n += 2;
        term *= -x * x / ((n - 1) as f64 * n as f64);
    }
    result
}

pub fn log(x: f64) -> f64 {
    if x <= 0.0 {
        return f64::NEG_INFINITY;
    }
    // ln(x) using series: ln(1+u) = 2*(u + u^3/3 + u^5/5 + ...)
    // where u = (x-1)/(x+1)
    let mut mantissa = x;
    let mut exp = 0i32;
    while mantissa > 2.0 {
        mantissa /= 2.0;
        exp += 1;
    }
    while mantissa < 0.5 {
        mantissa *= 2.0;
        exp -= 1;
    }
    let u = (mantissa - 1.0) / (mantissa + 1.0);
    let u2 = u * u;
    let mut sum = u;
    let mut term = u;
    for k in 1..20 {
        term *= u2;
        sum += term / (2 * k + 1) as f64;
    }
    2.0 * sum + exp as f64 * 0.6931471805599453 // ln(2)
}

pub fn exp(x: f64) -> f64 {
    // e^x using Taylor series
    if x > 700.0 {
        return f64::INFINITY;
    }
    if x < -700.0 {
        return 0.0;
    }
    let mut result = 1.0;
    let mut term = 1.0;
    for n in 1..30 {
        term *= x / n as f64;
        result += term;
    }
    result
}

fn normalize_angle(x: f64) -> f64 {
    const TWO_PI: f64 = 6.283185307179586;
    let mut r = x % TWO_PI;
    if r > core::f64::consts::PI {
        r -= TWO_PI;
    }
    if r < -core::f64::consts::PI {
        r += TWO_PI;
    }
    r
}
