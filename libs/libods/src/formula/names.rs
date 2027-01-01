//! Names of functions. Most are the same in both forms, this lists the others.
//!
//! LibreOffice writes these names, checked with version 26.2.

/// The function of ODF, that of Excel.
///
/// `FDIST` and `FINV` are the traps: ODF counts from the left, Excel from the right.
const OTHER: [(&str, &str); 11] = [
    ("FDIST", "F.DIST"),
    ("FINV", "F.INV"),
    ("CHISQDIST", "CHISQ.DIST"),
    ("CHISQINV", "CHISQ.INV"),
    ("CEILING", "CEILING.MATH"),
    ("FLOOR", "FLOOR.MATH"),
    ("SKEWP", "SKEW.P"),
    ("FORMULA", "FORMULATEXT"),
    ("B", "BINOM.DIST.RANGE"),
    ("JIS", "DBCS"),
    ("ORG.OPENOFFICE.ERRORTYPE", "ERROR.TYPE"),
];

/// Old functions of Excel that ODF calls `LEGACY.`.
const LEGACY: [&str; 8] =
    ["CHIDIST", "CHIINV", "CHITEST", "FDIST", "FINV", "NORMSDIST", "NORMSINV", "TDIST"];

/// Functions of Excel that ODF calls `COM.MICROSOFT.`.
const MICROSOFT: &[&str] = &[
    "AGGREGATE", "ARRAYTOTEXT", "BAHTTEXT", "BETA.DIST", "BETA.INV", "BINOM.DIST", "BINOM.INV",
    "BYCOL", "BYROW", "CEILING", "CEILING.MATH", "CEILING.PRECISE", "CHISQ.DIST", "CHISQ.DIST.RT",
    "CHISQ.INV", "CHISQ.INV.RT", "CHISQ.TEST", "CHOOSECOLS", "CHOOSEROWS", "CONCAT",
    "CONFIDENCE.NORM", "CONFIDENCE.T", "COVARIANCE.P", "COVARIANCE.S", "DROP", "ENCODEURL",
    "ERF.PRECISE", "ERFC.PRECISE", "EXPAND", "EXPON.DIST", "F.DIST.RT", "F.INV.RT", "F.TEST",
    "FILTER", "FILTERXML", "FLOOR", "FLOOR.MATH", "FLOOR.PRECISE", "FORECAST.ETS",
    "FORECAST.ETS.CONFINT", "FORECAST.ETS.SEASONALITY", "FORECAST.ETS.STAT", "FORECAST.LINEAR",
    "GAMMA.DIST", "GAMMA.INV", "GAMMALN.PRECISE", "GROUPBY", "HSTACK", "HYPGEOM.DIST", "IFS",
    "ISO.CEILING", "ISOMITTED", "LAMBDA", "LET", "LOGNORM.DIST", "LOGNORM.INV", "MAKEARRAY", "MAP",
    "MAXIFS", "MINIFS", "MODE.MULT", "MODE.SNGL", "NEGBINOM.DIST", "NETWORKDAYS.INTL", "NORM.DIST",
    "NORM.INV", "NORM.S.DIST", "NORM.S.INV", "PERCENTILE.EXC", "PERCENTILE.INC", "PERCENTRANK.EXC",
    "PERCENTRANK.INC", "PIVOTBY", "POISSON.DIST", "QUARTILE.EXC", "QUARTILE.INC", "RANDARRAY",
    "RANK.AVG", "RANK.EQ", "REDUCE", "REGEXEXTRACT", "REGEXREPLACE", "REGEXTEST", "SCAN",
    "SEQUENCE", "SORT", "SORTBY", "STDEV.P", "STDEV.S", "SWITCH", "T.DIST", "T.DIST.2T",
    "T.DIST.RT", "T.INV", "T.INV.2T", "T.TEST", "TAKE", "TEXTAFTER", "TEXTBEFORE", "TEXTJOIN",
    "TEXTSPLIT", "TOCOL", "TOROW", "TRIMRANGE", "UNIQUE", "VALUETOTEXT", "VAR.P", "VAR.S", "VSTACK",
    "WEBSERVICE", "WEIBULL.DIST", "WORKDAY.INTL", "WRAPCOLS", "WRAPROWS", "XLOOKUP", "XMATCH",
    "Z.TEST",
];

/// The name in Excel. An unknown one stays as it is, so it can go back into the file.
pub fn excel(odf: &str) -> &str {
    if let Some(name) = odf.strip_prefix("COM.MICROSOFT.").filter(|name| MICROSOFT.contains(name)) {
        return name;
    }
    if let Some(name) = odf.strip_prefix("LEGACY.").filter(|name| LEGACY.contains(name)) {
        return name;
    }
    OTHER.iter().find(|(name, _)| *name == odf).map_or(odf, |(_, excel)| excel)
}

/// The prefix and the name in ODF.
pub fn odf(excel: &str) -> (&'static str, &str) {
    if LEGACY.contains(&excel) {
        ("LEGACY.", excel)
    } else if MICROSOFT.contains(&excel) {
        ("COM.MICROSOFT.", excel)
    } else {
        ("", OTHER.iter().find(|(_, name)| *name == excel).map_or(excel, |(odf, _)| odf))
    }
}

/// What to do with a function of ODF that has more optional arguments than that of Excel.
#[derive(Debug, PartialEq, Eq)]
pub enum Arguments {
    Same,
    /// ODF assumes that the curve is cumulative, Excel wants to be told.
    AddTrue,
    /// Excel has the longer form under another name.
    Rename(&'static str),
    /// Another order, or something that Excel cannot do.
    Unknown,
}

pub fn arguments(odf: &str, count: usize) -> Arguments {
    match (odf, count) {
        ("FDIST" | "NORMDIST" | "GAMMADIST", 3) | ("CHISQDIST" | "POISSON", 2) => Arguments::AddTrue,
        ("LOGNORMDIST", 4) => Arguments::Rename("LOGNORM.DIST"),
        ("HYPGEOMDIST", 5) => Arguments::Rename("HYPGEOM.DIST"),
        ("LOGNORMDIST", 1 | 2) | ("BETADIST", 6) => Arguments::Unknown,
        _ => Arguments::Same,
    }
}
