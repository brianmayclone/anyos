//! What each function does. The names are in `formula/names.rs`, in the same order.
mod bases;
mod chance;
mod conditional;
mod dates;
mod logic;
mod lookup;
mod math;
mod money;
mod stats;
mod text;

use crate::{calc::{compare, power, Answer, Arg, Machine}, formula::{Expr, Function}, value::{Error, Value}};
use core::{cmp::Ordering, f64::consts::PI};
use Run::{Each, Forced, Lazy, Raw, Whole};

/// How a function gets its arguments.
#[derive(Clone, Copy)]
pub(crate) enum Run {
    /// Single values without errors. With an array it runs once for each element
    Each(fn(&mut Machine, &[Value]) -> Answer),
    /// The same, errors come along
    Raw(fn(&mut Machine, &[Value]) -> Answer),
    /// Areas and arrays as they are
    Whole(fn(&mut Machine, &[Arg]) -> Answer<Arg>),
    /// The same, and inside its arguments areas always count with all cells
    Forced(fn(&mut Machine, &[Arg]) -> Answer<Arg>),
    /// Nothing is calculated yet
    Lazy(fn(&mut Machine, &[Expr]) -> Answer<Arg>),
}

pub(crate) fn run(function: Function) -> Run {
    RUN[function.0 as usize].1
}

/// `inside`: the value goes to a function that takes many values.
pub(crate) fn wants_array(tree: &Expr, inside: bool) -> bool {
    let is_area = |e: &Expr| e.area().is_some_and(|(_, a)| a.first != a.last);
    let single = |e: &Expr| inside && is_area(e) || wants_array(e, inside);
    match tree {
        Expr::Two(crate::formula::Operator::Common | crate::formula::Operator::Union | crate::formula::Operator::Range, one, other) => wants_array(one, inside) || wants_array(other, inside),
        Expr::Two(_, one, other) => single(one) || single(other),
        Expr::Minus(one) | Expr::Plus(one) | Expr::Percent(one) => single(one),
        Expr::Paren(one) => wants_array(one, inside),
        Expr::Call(function, list) => match (run(*function), function.definition().english) {
            (Run::Each(_) | Run::Raw(_), _) => list.iter().any(single),
            // Only the condition is one value, the branches go on
            (_, "IF") => list.first().is_some_and(single) || list[1..].iter().any(|e| wants_array(e, inside)),
            (_, "IFERROR" | "IFNA" | "CHOOSE" | "IFS" | "SWITCH") => list.iter().any(|e| wants_array(e, inside)),
            (Run::Forced(_), _) => false,
            (_, "ROW" | "COLUMN") => inside && list.iter().any(is_area),
            // The second part of COUNTIF is one value for each condition
            (_, name @ ("COUNTIF" | "COUNTIFS" | "SUMIF" | "AVERAGEIF")) => list.iter().enumerate().any(|(at, e)| if at % 2 == 1 && !(name != "COUNTIFS" && at > 1) { single(e) } else { wants_array(e, true) }),
            _ => list.iter().any(|e| wants_array(e, true)),
        },
        _ => false,
    }
}

fn num(number: f64) -> Answer {
    Ok(Value::number(number))
}

fn of(answer: Answer) -> Answer<Arg> {
    answer.map(Arg::One)
}

/// A function of one number that not every number has.
fn within(m: &mut Machine, v: &[Value], fits: fn(f64) -> bool, error: Error, result: fn(f64) -> f64) -> Answer {
    let x = m.number(&v[0])?;
    if fits(x) { num(result(x)) } else { Err(error.into()) }
}

fn log(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, base) = (m.number(&v[0])?, v.get(1).map_or(Ok(10.0), |v| m.number(v))?);
    if x <= 0.0 || base <= 0.0 {
        return Err(Error::Num.into());
    }
    if base == 1.0 {
        return Err(Error::Div0.into());
    }
    num(if base == 10.0 { libm::log10(x) } else if base == 2.0 { libm::log2(x) } else { libm::log(x) / libm::log(base) })
}

/// x comes first here, unlike in other languages.
fn atan2(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, y) = (m.number(&v[0])?, m.number(&v[1])?);
    if x == 0.0 && y == 0.0 { Err(Error::Div0.into()) } else { num(libm::atan2(y, x)) }
}

fn combina(m: &mut Machine, v: &[Value]) -> Answer {
    let (n, k) = (libm::trunc(m.number(&v[0])?), libm::trunc(m.number(&v[1])?));
    if n == 0.0 && k == 0.0 {
        return num(1.0);
    }
    num(math::combinations(n + k - 1.0, k)?)
}

fn permutationa(m: &mut Machine, v: &[Value]) -> Answer {
    let (n, k) = (libm::trunc(m.number(&v[0])?), libm::trunc(m.number(&v[1])?));
    if n < 0.0 || k < 0.0 { Err(Error::Num.into()) } else { num(libm::pow(n, k)) }
}

fn random_between(m: &mut Machine, v: &[Value]) -> Answer {
    let (low, high) = (libm::ceil(m.number(&v[0])?), libm::floor(m.number(&v[1])?));
    if low > high { Err(Error::Num.into()) } else { num(low + libm::floor(m.random() * (high - low + 1.0))) }
}

fn standardize(m: &mut Machine, v: &[Value]) -> Answer {
    let deviation = m.number(&v[2])?;
    if deviation <= 0.0 { Err(Error::Num.into()) } else { num((m.number(&v[0])? - m.number(&v[1])?) / deviation) }
}

fn erf(m: &mut Machine, v: &[Value]) -> Answer {
    let first = libm::erf(m.number(&v[0])?);
    match v.get(1) {
        Some(second) => num(libm::erf(m.number(second)?) - first),
        None => num(first),
    }
}

pub(crate) use math::Sum;
pub(crate) use stats::part;

pub(crate) fn sum(list: &[f64]) -> f64 {
    math::Sum::of(list.iter().copied())
}

/// Numbers, texts, FALSE and TRUE, errors. Empty cells are always last.
pub(crate) fn sort_order(one: &Value, other: &Value, down: bool) -> Ordering {
    match (one.is_empty(), other.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ if down => compare(other, one),
        _ => compare(one, other),
    }
}

static RUN: &[(&str, Run)] = &[
    ("ABS", Each(|m, v| num(libm::fabs(m.number(&v[0])?)))),
    ("ACOS", Each(|m, v| within(m, v, |x| libm::fabs(x) <= 1.0, Error::Num, |x| libm::acos(x)))),
    ("ACOSH", Each(|m, v| within(m, v, |x| x >= 1.0, Error::Num, |x| libm::acosh(x)))),
    ("ACOT", Each(|m, v| num(PI / 2.0 - libm::atan(m.number(&v[0])?)))),
    ("ACOTH", Each(|m, v| within(m, v, |x| libm::fabs(x) > 1.0, Error::Num, |x| libm::atanh(1.0 / x)))),
    ("ADDRESS", Each(lookup::address)),
    ("AGGREGATE", Forced(math::aggregate)),
    ("AND", Whole(logic::and)),
    ("ARABIC", Each(text::arabic)),
    ("AREAS", Whole(lookup::areas)),
    ("ASIN", Each(|m, v| within(m, v, |x| libm::fabs(x) <= 1.0, Error::Num, |x| libm::asin(x)))),
    ("ASINH", Each(|m, v| num(libm::asinh(m.number(&v[0])?)))),
    ("ATAN", Each(|m, v| num(libm::atan(m.number(&v[0])?)))),
    ("ATAN2", Each(atan2)),
    ("ATANH", Each(|m, v| within(m, v, |x| libm::fabs(x) < 1.0, Error::Num, |x| libm::atanh(x)))),
    ("AVEDEV", Whole(stats::avedev)),
    ("AVERAGE", Whole(stats::average)),
    ("AVERAGEA", Whole(stats::average_a)),
    ("AVERAGEIF", Whole(conditional::averageif)),
    ("AVERAGEIFS", Whole(conditional::averageifs)),
    ("BASE", Each(bases::base)),
    ("BIN2DEC", Each(|m, v| bases::convert(m, v, 2, 10))),
    ("BIN2HEX", Each(|m, v| bases::convert(m, v, 2, 16))),
    ("BIN2OCT", Each(|m, v| bases::convert(m, v, 2, 8))),
    ("BINOM.DIST", Each(chance::binomial)),
    ("BINOMDIST", Each(chance::binomial)),
    ("BITAND", Each(|m, v| bases::two(m, v, |a, b| a & b))),
    ("BITLSHIFT", Each(|m, v| bases::shift(m, v, true))),
    ("BITOR", Each(|m, v| bases::two(m, v, |a, b| a | b))),
    ("BITRSHIFT", Each(|m, v| bases::shift(m, v, false))),
    ("BITXOR", Each(|m, v| bases::two(m, v, |a, b| a ^ b))),
    ("CEILING", Each(math::ceiling)),
    ("CEILING.MATH", Each(math::ceiling_math)),
    ("CHAR", Each(text::char_)),
    ("CHOOSE", Lazy(lookup::choose)),
    ("CLEAN", Each(text::clean)),
    ("CODE", Each(text::code)),
    ("COLUMN", Whole(lookup::column)),
    ("COLUMNS", Whole(lookup::columns)),
    ("COMBIN", Each(|m, v| num(math::combinations(m.number(&v[0])?, m.number(&v[1])?)?))),
    ("COMBINA", Each(|m, v| combina(m, v))),
    ("CONCAT", Whole(text::concat)),
    ("CONCATENATE", Each(text::concatenate)),
    ("CONFIDENCE", Each(chance::confidence)),
    ("CONFIDENCE.NORM", Each(chance::confidence)),
    ("CORREL", Forced(stats::correl)),
    ("COS", Each(|m, v| num(libm::cos(m.number(&v[0])?)))),
    ("COSH", Each(|m, v| num(libm::cosh(m.number(&v[0])?)))),
    ("COT", Each(|m, v| within(m, v, |x| x != 0.0, Error::Div0, |x| 1.0 / libm::tan(x)))),
    ("COTH", Each(|m, v| within(m, v, |x| x != 0.0, Error::Div0, |x| 1.0 / libm::tanh(x)))),
    ("COUNT", Whole(stats::count)),
    ("COUNTA", Whole(stats::count_a)),
    ("COUNTBLANK", Whole(stats::count_blank)),
    ("COUNTIF", Whole(conditional::countifs)),
    ("COUNTIFS", Whole(conditional::countifs)),
    ("COVAR", Forced(stats::covar)),
    ("COVARIANCE.P", Forced(stats::covar)),
    ("COVARIANCE.S", Forced(stats::covar_s)),
    ("CSC", Each(|m, v| within(m, v, |x| x != 0.0, Error::Div0, |x| 1.0 / libm::sin(x)))),
    ("CSCH", Each(|m, v| within(m, v, |x| x != 0.0, Error::Div0, |x| 1.0 / libm::sinh(x)))),
    ("CUMIPMT", Each(money::cumipmt)),
    ("CUMPRINC", Each(money::cumprinc)),
    ("DATE", Each(dates::date_)),
    ("DATEDIF", Each(dates::datedif)),
    ("DATEVALUE", Each(dates::date_value)),
    ("DAVERAGE", Whole(conditional::daverage)),
    ("DAY", Each(|m, v| dates::part(m, v, |d| d.day as i64))),
    ("DAYS", Each(dates::days)),
    ("DAYS360", Each(dates::days360)),
    ("DB", Each(money::db)),
    ("DCOUNT", Whole(conditional::dcount)),
    ("DCOUNTA", Whole(conditional::dcounta)),
    ("DDB", Each(money::ddb)),
    ("DEC2BIN", Each(|m, v| bases::convert(m, v, 10, 2))),
    ("DEC2HEX", Each(|m, v| bases::convert(m, v, 10, 16))),
    ("DEC2OCT", Each(|m, v| bases::convert(m, v, 10, 8))),
    ("DECIMAL", Each(bases::decimal)),
    ("DEGREES", Each(|m, v| num(m.number(&v[0])? * (180.0 / PI)))),
    ("DELTA", Each(|m, v| num((m.number(&v[0])? == v.get(1).map_or(Ok(0.0), |v| m.number(v))?) as u8 as f64))),
    ("DEVSQ", Whole(stats::devsq)),
    ("DGET", Whole(conditional::dget)),
    ("DMAX", Whole(|m, a| conditional::database(m, a, |l| num(l.iter().copied().reduce(f64::max).unwrap_or(0.0))))),
    ("DMIN", Whole(|m, a| conditional::database(m, a, |l| num(l.iter().copied().reduce(f64::min).unwrap_or(0.0))))),
    ("DOLLAR", Each(text::dollar)),
    ("DOLLARDE", Each(money::dollarde)),
    ("DOLLARFR", Each(money::dollarfr)),
    ("DPRODUCT", Whole(|m, a| conditional::database(m, a, |l| num(l.iter().copied().reduce(|a, b| a * b).unwrap_or(0.0))))),
    ("DSUM", Whole(conditional::dsum)),
    ("EDATE", Each(dates::edate)),
    ("EFFECT", Each(money::effect)),
    ("EOMONTH", Each(dates::eomonth)),
    ("ERF", Each(erf)),
    ("ERFC", Each(|m, v| num(libm::erfc(m.number(&v[0])?)))),
    ("ERROR.TYPE", Raw(logic::error_type)),
    ("EVEN", Each(|m, v| num(math::even(m.number(&v[0])?)))),
    ("EXACT", Each(text::exact)),
    ("EXP", Each(|m, v| num(libm::exp(m.number(&v[0])?)))),
    ("EXPON.DIST", Each(chance::exponential)),
    ("EXPONDIST", Each(chance::exponential)),
    ("FACT", Each(|m, v| num(math::factorial(m.number(&v[0])?, 1.0)?))),
    ("FACTDOUBLE", Each(|m, v| num(math::factorial(m.number(&v[0])?, 2.0)?))),
    ("FALSE", Whole(|_, _| of(logic::yes(false)))),
    ("FILTER", Forced(lookup::filter)),
    ("FIND", Each(text::find)),
    ("FISHER", Each(|m, v| within(m, v, |x| libm::fabs(x) < 1.0, Error::Num, |x| libm::atanh(x)))),
    ("FISHERINV", Each(|m, v| num(libm::tanh(m.number(&v[0])?)))),
    ("FIXED", Each(text::fixed)),
    ("FLOOR", Each(math::floor)),
    ("FLOOR.MATH", Each(math::floor_math)),
    ("FORECAST", Whole(stats::forecast)),
    ("FORECAST.LINEAR", Whole(stats::forecast)),
    ("FORMULATEXT", Whole(logic::formula_text)),
    ("FREQUENCY", Forced(stats::frequency)),
    ("FV", Each(money::fv)),
    ("FVSCHEDULE", Whole(money::fvschedule)),
    ("GAMMA", Each(chance::gamma)),
    ("GAMMALN", Each(|m, v| within(m, v, |x| x > 0.0, Error::Num, |x| libm::lgamma(x)))),
    ("GAUSS", Each(|m, v| num(0.5 * libm::erf(m.number(&v[0])? / core::f64::consts::SQRT_2)))),
    ("GCD", Whole(math::gcd)),
    ("GEOMEAN", Whole(stats::geomean)),
    ("GESTEP", Each(|m, v| num((m.number(&v[0])? >= v.get(1).map_or(Ok(0.0), |v| m.number(v))?) as u8 as f64))),
    ("HARMEAN", Whole(stats::harmean)),
    ("HEX2BIN", Each(|m, v| bases::convert(m, v, 16, 2))),
    ("HEX2DEC", Each(|m, v| bases::convert(m, v, 16, 10))),
    ("HEX2OCT", Each(|m, v| bases::convert(m, v, 16, 8))),
    ("HLOOKUP", Whole(lookup::hlookup)),
    ("HOUR", Each(|m, v| dates::clock(m, v, |t| t.0))),
    ("HYPERLINK", Each(|_, v| Ok(v.last().cloned().unwrap_or_default()))),
    ("IF", Lazy(logic::if_)),
    ("IFERROR", Lazy(logic::iferror)),
    ("IFNA", Lazy(logic::ifna)),
    ("IFS", Lazy(logic::ifs)),
    ("INDEX", Whole(lookup::index)),
    ("INDIRECT", Whole(lookup::indirect)),
    ("INT", Each(|m, v| num(libm::floor(m.number(&v[0])?)))),
    ("INTERCEPT", Forced(stats::intercept)),
    ("IPMT", Each(money::ipmt)),
    ("IRR", Whole(money::irr)),
    ("ISBLANK", Raw(|_, v| logic::yes(matches!(v[0], Value::Empty)))),
    ("ISERR", Raw(|_, v| logic::yes(matches!(v[0], Value::Error(e) if e != Error::NotAvailable)))),
    ("ISERROR", Raw(|_, v| logic::yes(matches!(v[0], Value::Error(_))))),
    ("ISEVEN", Each(|m, v| logic::yes(libm::fmod(libm::trunc(m.number(&v[0])?), 2.0) == 0.0))),
    ("ISFORMULA", Whole(logic::is_formula)),
    ("ISLOGICAL", Raw(|_, v| logic::yes(matches!(v[0], Value::Bool(_))))),
    ("ISNA", Raw(|_, v| logic::yes(matches!(v[0], Value::Error(Error::NotAvailable))))),
    ("ISNONTEXT", Raw(|_, v| logic::yes(!matches!(v[0], Value::Text(_))))),
    ("ISNUMBER", Raw(|_, v| logic::yes(matches!(v[0], Value::Number(_))))),
    ("ISODD", Each(|m, v| logic::yes(libm::fmod(libm::trunc(m.number(&v[0])?), 2.0) != 0.0))),
    ("ISOWEEKNUM", Each(dates::iso_week)),
    ("ISPMT", Each(money::ispmt)),
    ("ISREF", Whole(|_, a| of(logic::yes(matches!(a[0], Arg::Area(..) | Arg::Areas(_)))))),
    ("ISTEXT", Raw(|_, v| logic::yes(matches!(v[0], Value::Text(_))))),
    ("KURT", Whole(stats::kurt)),
    ("LARGE", Whole(stats::large)),
    ("LCM", Whole(math::lcm)),
    ("LEFT", Each(text::left)),
    ("LEN", Each(|m, v| num(m.text(&v[0])?.chars().count() as f64))),
    ("LN", Each(|m, v| within(m, v, |x| x > 0.0, Error::Num, |x| libm::log(x)))),
    ("LOG", Each(log)),
    ("LOG10", Each(|m, v| within(m, v, |x| x > 0.0, Error::Num, |x| libm::log10(x)))),
    ("LOOKUP", Forced(lookup::lookup)),
    ("LOWER", Each(|m, v| text::say(&text::with_case(&m.text(&v[0])?, false)))),
    ("MATCH", Whole(lookup::match_)),
    ("MAX", Whole(stats::max)),
    ("MAXA", Whole(stats::max_a)),
    ("MAXIFS", Whole(conditional::maxifs)),
    ("MDETERM", Forced(math::mdeterm)),
    ("MEDIAN", Whole(stats::median)),
    ("MID", Each(text::mid)),
    ("MIN", Whole(stats::min)),
    ("MINA", Whole(stats::min_a)),
    ("MINIFS", Whole(conditional::minifs)),
    ("MINUTE", Each(|m, v| dates::clock(m, v, |t| t.1))),
    ("MINVERSE", Forced(math::minverse)),
    ("MIRR", Whole(money::mirr)),
    ("MMULT", Forced(math::mmult)),
    ("MOD", Each(math::modulo)),
    ("MODE", Whole(stats::mode)),
    ("MODE.SNGL", Whole(stats::mode)),
    ("MONTH", Each(|m, v| dates::part(m, v, |d| d.month as i64))),
    ("MROUND", Each(math::mround)),
    ("MULTINOMIAL", Whole(math::multinomial)),
    ("N", Each(|_, v| num(match v[0] { Value::Number(n) => n, Value::Bool(b) => b as u8 as f64, _ => 0.0 }))),
    ("NA", Whole(|_, _| Err(Error::NotAvailable.into()))),
    ("NETWORKDAYS", Whole(dates::networkdays)),
    ("NETWORKDAYS.INTL", Whole(dates::networkdays_intl)),
    ("NOMINAL", Each(money::nominal)),
    ("NORM.DIST", Each(chance::norm_dist)),
    ("NORM.INV", Each(chance::norm_inv)),
    ("NORM.S.DIST", Each(|m, v| num(if m.truth(&v[1])? { chance::normal(m.number(&v[0])?) } else { chance::density(m.number(&v[0])?) }))),
    ("NORM.S.INV", Each(|m, v| num(chance::normal_inverse(m.number(&v[0])?)?))),
    ("NORMDIST", Each(chance::norm_dist)),
    ("NORMINV", Each(chance::norm_inv)),
    ("NORMSDIST", Each(|m, v| num(chance::normal(m.number(&v[0])?)))),
    ("NORMSINV", Each(|m, v| num(chance::normal_inverse(m.number(&v[0])?)?))),
    ("NOT", Each(|m, v| logic::yes(!m.truth(&v[0])?))),
    ("NOW", Whole(|m, _| of(num(m.book.now)))),
    ("NPER", Each(money::nper)),
    ("NPV", Whole(money::npv)),
    ("NUMBERVALUE", Each(text::number_value)),
    ("OCT2BIN", Each(|m, v| bases::convert(m, v, 8, 2))),
    ("OCT2DEC", Each(|m, v| bases::convert(m, v, 8, 10))),
    ("OCT2HEX", Each(|m, v| bases::convert(m, v, 8, 16))),
    ("ODD", Each(|m, v| num(math::odd(m.number(&v[0])?)))),
    ("OFFSET", Whole(lookup::offset)),
    ("OR", Whole(logic::or)),
    ("PDURATION", Each(money::pduration)),
    ("PEARSON", Forced(stats::correl)),
    ("PERCENTILE", Whole(stats::percentile)),
    ("PERCENTILE.EXC", Whole(stats::percentile_exc)),
    ("PERCENTILE.INC", Whole(stats::percentile)),
    ("PERCENTRANK", Whole(stats::percentrank)),
    ("PERCENTRANK.INC", Whole(stats::percentrank)),
    ("PERMUT", Each(|m, v| num(math::permutations(m.number(&v[0])?, m.number(&v[1])?)?))),
    ("PERMUTATIONA", Each(permutationa)),
    ("PHI", Each(|m, v| num(chance::density(m.number(&v[0])?)))),
    ("PI", Whole(|_, _| of(num(PI)))),
    ("PMT", Each(money::pmt)),
    ("POISSON", Each(chance::poisson)),
    ("POISSON.DIST", Each(chance::poisson)),
    ("POWER", Each(|m, v| num(power(m.number(&v[0])?, m.number(&v[1])?)?))),
    ("PPMT", Each(money::ppmt)),
    ("PRODUCT", Whole(math::product)),
    ("PROPER", Each(text::proper)),
    ("PV", Each(money::pv)),
    ("QUARTILE", Whole(stats::quartile)),
    ("QUARTILE.EXC", Whole(stats::quartile_exc)),
    ("QUARTILE.INC", Whole(stats::quartile)),
    ("QUOTIENT", Each(math::quotient)),
    ("RADIANS", Each(|m, v| num(m.number(&v[0])? * (PI / 180.0)))),
    ("RAND", Whole(|m, _| of(num(m.random())))),
    ("RANDBETWEEN", Each(random_between)),
    ("RANK", Whole(stats::rank_eq)),
    ("RANK.AVG", Whole(stats::rank_avg)),
    ("RANK.EQ", Whole(stats::rank_eq)),
    ("RATE", Each(money::rate)),
    ("REPLACE", Each(text::replace)),
    ("REPT", Each(text::repeat)),
    ("RIGHT", Each(text::right)),
    ("ROMAN", Each(text::roman)),
    ("ROUND", Each(math::round)),
    ("ROUNDDOWN", Each(math::round_down)),
    ("ROUNDUP", Each(math::round_up)),
    ("ROW", Whole(lookup::row)),
    ("ROWS", Whole(lookup::rows)),
    ("RRI", Each(money::rri)),
    ("RSQ", Forced(stats::rsq)),
    ("SEARCH", Each(text::search)),
    ("SEC", Each(|m, v| num(1.0 / libm::cos(m.number(&v[0])?)))),
    ("SECH", Each(|m, v| num(1.0 / libm::cosh(m.number(&v[0])?)))),
    ("SECOND", Each(|m, v| dates::clock(m, v, |t| t.2))),
    ("SEQUENCE", Whole(math::sequence)),
    ("SERIESSUM", Whole(math::series)),
    ("SHEET", Whole(lookup::sheet)),
    ("SHEETS", Whole(lookup::sheets)),
    ("SIGN", Each(|m, v| num(m.number(&v[0]).map(|x| if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 })?))),
    ("SIN", Each(|m, v| num(libm::sin(m.number(&v[0])?)))),
    ("SINH", Each(|m, v| num(libm::sinh(m.number(&v[0])?)))),
    ("SKEW", Whole(stats::skew)),
    ("SLN", Each(money::sln)),
    ("SLOPE", Forced(stats::slope)),
    ("SMALL", Whole(stats::small)),
    ("SORT", Forced(lookup::sort)),
    ("SQRT", Each(|m, v| within(m, v, |x| x >= 0.0, Error::Num, |x| libm::sqrt(x)))),
    ("SQRTPI", Each(|m, v| within(m, v, |x| x >= 0.0, Error::Num, |x| libm::sqrt(x * PI)))),
    ("STANDARDIZE", Each(standardize)),
    ("STDEV", Whole(stats::stdev_s)),
    ("STDEV.P", Whole(stats::stdev_p)),
    ("STDEV.S", Whole(stats::stdev_s)),
    ("STDEVA", Whole(stats::stdev_a)),
    ("STDEVP", Whole(stats::stdev_p)),
    ("STDEVPA", Whole(stats::stdev_pa)),
    ("STEYX", Forced(stats::steyx)),
    ("SUBSTITUTE", Each(text::substitute)),
    ("SUBTOTAL", Whole(math::subtotal)),
    ("SUM", Whole(math::sum)),
    ("SUMIF", Whole(conditional::sumif)),
    ("SUMIFS", Whole(conditional::sumifs)),
    ("SUMPRODUCT", Forced(math::sumproduct)),
    ("SUMSQ", Whole(math::sumsq)),
    ("SUMX2MY2", Forced(|m, a| math::of_pairs(m, a, |x, y| x * x - y * y))),
    ("SUMX2PY2", Forced(|m, a| math::of_pairs(m, a, |x, y| x * x + y * y))),
    ("SUMXMY2", Forced(|m, a| math::of_pairs(m, a, |x, y| (x - y) * (x - y)))),
    ("SWITCH", Lazy(logic::switch)),
    ("SYD", Each(money::syd)),
    ("T", Each(|_, v| Ok(if let Value::Text(_) = v[0] { v[0].clone() } else { Value::text("") }))),
    ("TAN", Each(|m, v| num(libm::tan(m.number(&v[0])?)))),
    ("TANH", Each(|m, v| num(libm::tanh(m.number(&v[0])?)))),
    ("TEXT", Each(text::text)),
    ("TEXTJOIN", Whole(text::join)),
    ("TIME", Each(dates::time)),
    ("TIMEVALUE", Each(dates::time_value)),
    ("TODAY", Whole(|m, _| of(num(libm::floor(m.book.now))))),
    ("TRANSPOSE", Forced(math::transpose)),
    ("TRIM", Each(text::trim)),
    ("TRIMMEAN", Whole(stats::trimmean)),
    ("TRUE", Whole(|_, _| of(logic::yes(true)))),
    ("TRUNC", Each(math::round_down)),
    ("TYPE", Whole(logic::type_)),
    ("UNICHAR", Each(text::unichar)),
    ("UNICODE", Each(text::unicode)),
    ("UNIQUE", Forced(lookup::unique)),
    ("UPPER", Each(|m, v| text::say(&text::with_case(&m.text(&v[0])?, true)))),
    ("VALUE", Each(text::value)),
    ("VAR", Whole(stats::var_s)),
    ("VAR.P", Whole(stats::var_p)),
    ("VAR.S", Whole(stats::var_s)),
    ("VARA", Whole(stats::var_a)),
    ("VARP", Whole(stats::var_p)),
    ("VARPA", Whole(stats::var_pa)),
    ("VLOOKUP", Whole(lookup::vlookup)),
    ("WEEKDAY", Each(dates::weekday)),
    ("WEEKNUM", Each(dates::weeknum)),
    ("WORKDAY", Whole(dates::workday)),
    ("WORKDAY.INTL", Whole(dates::workday_intl)),
    ("XIRR", Whole(money::xirr)),
    ("XLOOKUP", Lazy(lookup::xlookup)),
    ("XMATCH", Whole(lookup::xmatch)),
    ("XNPV", Whole(money::xnpv)),
    ("XOR", Whole(logic::xor)),
    ("YEAR", Each(|m, v| dates::part(m, v, |d| d.year as i64))),
    ("YEARFRAC", Each(dates::yearfrac)),
];

#[cfg(test)]
mod tests {
    #[test]
    fn same_order_as_the_names() {
        let names: alloc::vec::Vec<&str> = crate::formula::names::FUNCTIONS.iter().map(|d| d.english).collect();
        assert_eq!(super::RUN.iter().map(|r| r.0).collect::<alloc::vec::Vec<_>>(), names);
    }
}
