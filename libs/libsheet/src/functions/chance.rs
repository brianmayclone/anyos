//! Distributions of probability.
use super::num;
use crate::{calc::{Answer, Machine}, value::{Error, Value}};

const ROOT_2: f64 = core::f64::consts::SQRT_2;

/// The part below `x` of the normal distribution.
pub(super) fn normal(x: f64) -> f64 {
    0.5 * libm::erfc(-x / ROOT_2)
}

pub(super) fn density(x: f64) -> f64 {
    libm::exp(-x * x / 2.0) / libm::sqrt(2.0 * core::f64::consts::PI)
}

/// The other way round. A first guess from the logarithm, then Newton until nothing changes.
pub(super) fn normal_inverse(p: f64) -> Answer<f64> {
    if !(p > 0.0 && p < 1.0) {
        return Err(Error::Num.into());
    }
    // Only the lower half, there the numbers are exact
    let low = p.min(1.0 - p);
    let t = libm::sqrt(-2.0 * libm::log(low));
    let mut x = -(t - (2.30753 + 0.27061 * t) / (1.0 + 0.99229 * t + 0.04481 * t * t));
    for _ in 0..60 {
        let step = (normal(x) - low) / density(x);
        // Halley's correction keeps it stable far outside
        let step = step / (1.0 + x * step / 2.0);
        x -= step;
        if libm::fabs(step) < 1e-16 * libm::fabs(x).max(1e-300) {
            break;
        }
    }
    Ok(if p > 0.5 { -x } else if p == 0.5 { 0.0 } else { x })
}

pub(super) fn norm_dist(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, mean, deviation) = (m.number(&v[0])?, m.number(&v[1])?, m.number(&v[2])?);
    if deviation <= 0.0 {
        return Err(Error::Num.into());
    }
    let z = (x - mean) / deviation;
    num(if m.truth(&v[3])? { normal(z) } else { density(z) / deviation })
}

pub(super) fn norm_inv(m: &mut Machine, v: &[Value]) -> Answer {
    let (p, mean, deviation) = (m.number(&v[0])?, m.number(&v[1])?, m.number(&v[2])?);
    if deviation <= 0.0 {
        return Err(Error::Num.into());
    }
    num(normal_inverse(p)? * deviation + mean)
}

pub(super) fn confidence(m: &mut Machine, v: &[Value]) -> Answer {
    let (alpha, deviation, count) = (m.number(&v[0])?, m.number(&v[1])?, libm::trunc(m.number(&v[2])?));
    if alpha <= 0.0 || alpha >= 1.0 || deviation <= 0.0 || count < 1.0 {
        return Err(Error::Num.into());
    }
    num(-normal_inverse(alpha / 2.0)? * deviation / libm::sqrt(count))
}

pub(super) fn exponential(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, rate) = (m.number(&v[0])?, m.number(&v[1])?);
    if x < 0.0 || rate <= 0.0 {
        return Err(Error::Num.into());
    }
    num(if m.truth(&v[2])? { -libm::expm1(-rate * x) } else { rate * libm::exp(-rate * x) })
}

fn poisson_at(k: f64, mean: f64) -> f64 {
    if mean == 0.0 {
        return (k == 0.0) as u8 as f64;
    }
    libm::exp(k * libm::log(mean) - mean - libm::lgamma(k + 1.0))
}

/// Up to this many steps are added one by one.
const MOST: f64 = 1_000_000.0;

pub(super) fn poisson(m: &mut Machine, v: &[Value]) -> Answer {
    let (k, mean) = (libm::trunc(m.number(&v[0])?), m.number(&v[1])?);
    if k < 0.0 || mean < 0.0 || k > MOST {
        return Err(Error::Num.into());
    }
    if !m.truth(&v[2])? {
        return num(if k <= 20.0 && mean < 100.0 { libm::pow(mean, k) * libm::exp(-mean) / super::math::factorial(k, 1.0)? } else { poisson_at(k, mean) });
    }
    num(super::math::Sum::of((0..=k as u32).map(|i| poisson_at(i as f64, mean))).min(1.0))
}

fn binomial_at(k: f64, n: f64, p: f64) -> Answer<f64> {
    if p == 0.0 || p == 1.0 {
        return Ok((k == n * p) as u8 as f64);
    }
    if n <= 60.0 {
        return Ok(super::math::combinations(n, k)? * libm::pow(p, k) * libm::pow(1.0 - p, n - k));
    }
    let ways = libm::lgamma(n + 1.0) - libm::lgamma(k + 1.0) - libm::lgamma(n - k + 1.0);
    Ok(libm::exp(ways + k * libm::log(p) + (n - k) * libm::log1p(-p)))
}

pub(super) fn binomial(m: &mut Machine, v: &[Value]) -> Answer {
    let (k, n, p) = (libm::trunc(m.number(&v[0])?), libm::trunc(m.number(&v[1])?), m.number(&v[2])?);
    if k < 0.0 || k > n || !(0.0..=1.0).contains(&p) || k > MOST {
        return Err(Error::Num.into());
    }
    if !m.truth(&v[3])? {
        return num(binomial_at(k, n, p)?);
    }
    let mut sum = super::math::Sum::default();
    for i in 0..=k as u32 {
        sum.add(binomial_at(i as f64, n, p)?, 1);
    }
    num(sum.value().min(1.0))
}

pub(super) fn gamma(m: &mut Machine, v: &[Value]) -> Answer {
    let x = m.number(&v[0])?;
    if x == 0.0 || x < 0.0 && x == libm::floor(x) {
        return Err(Error::Num.into());
    }
    // Whole numbers are exact
    num(if x == libm::floor(x) && x < 171.0 { super::math::factorial(x - 1.0, 1.0)? } else { libm::tgamma(x) })
}
