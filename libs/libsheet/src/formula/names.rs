//! Names of functions, errors and TRUE and FALSE in the languages of formulas.
use super::{File, Grammar, Words};
use crate::value::Error;
use alloc::string::String;

/// Can be a reference, so `:` and spaces may follow and OFFSET accepts it
const R: u8 = 1;
/// Calculated each time, also when nothing changed
const V: u8 = 2;
/// Newer than the format of XLSX files, needs `_xlfn.` there
const N: u8 = 4;
/// `_xlfn._xlws.`
const X: u8 = 8;

pub struct Definition {
    pub english: &'static str,
    pub german: &'static str,
    /// Fewest and most arguments
    pub least: u8,
    pub most: u8,
    flags: u8,
}

impl Definition {
    pub fn gives_reference(&self) -> bool {
        self.flags & R != 0
    }
    pub fn volatile(&self) -> bool {
        self.flags & V != 0
    }
}

const fn f(english: &'static str, german: &'static str, least: u8, most: u8, flags: u8) -> Definition {
    Definition { english, german, least, most, flags }
}

/// By English name, sorted.
pub static FUNCTIONS: &[Definition] = &[
    f("ABS", "ABS", 1, 1, 0),
    f("ACCRINT", "AUFGELZINS", 6, 8, 0),
    f("ACOS", "ARCCOS", 1, 1, 0),
    f("ACOSH", "ARCCOSHYP", 1, 1, 0),
    f("ACOT", "ARCCOT", 1, 1, N),
    f("ACOTH", "ARCCOTHYP", 1, 1, N),
    f("ADDRESS", "ADRESSE", 2, 5, 0),
    f("AGGREGATE", "AGGREGAT", 3, 255, N),
    f("AND", "UND", 1, 255, 0),
    f("ARABIC", "ARABISCH", 1, 1, N),
    f("AREAS", "BEREICHE", 1, 1, 0),
    f("ASIN", "ARCSIN", 1, 1, 0),
    f("ASINH", "ARCSINHYP", 1, 1, 0),
    f("ATAN", "ARCTAN", 1, 1, 0),
    f("ATAN2", "ARCTAN2", 2, 2, 0),
    f("ATANH", "ARCTANHYP", 1, 1, 0),
    f("AVEDEV", "MITTELABW", 1, 255, 0),
    f("AVERAGE", "MITTELWERT", 1, 255, 0),
    f("AVERAGEA", "MITTELWERTA", 1, 255, 0),
    f("AVERAGEIF", "MITTELWERTWENN", 2, 3, 0),
    f("AVERAGEIFS", "MITTELWERTWENNS", 3, 255, 0),
    f("BASE", "BASIS", 2, 3, N),
    f("BIN2DEC", "BININDEZ", 1, 1, 0),
    f("BIN2HEX", "BININHEX", 1, 2, 0),
    f("BIN2OCT", "BININOKT", 1, 2, 0),
    f("BINOM.DIST", "BINOM.VERT", 4, 4, N),
    f("BINOMDIST", "BINOMVERT", 4, 4, 0),
    f("BITAND", "BITUND", 2, 2, N),
    f("BITLSHIFT", "BITLVERSCHIEB", 2, 2, N),
    f("BITOR", "BITODER", 2, 2, N),
    f("BITRSHIFT", "BITRVERSCHIEB", 2, 2, N),
    f("BITXOR", "BITXODER", 2, 2, N),
    f("CEILING", "OBERGRENZE", 2, 2, 0),
    f("CEILING.MATH", "OBERGRENZE.MATHEMATIK", 1, 3, N),
    f("CHAR", "ZEICHEN", 1, 1, 0),
    f("CHOOSE", "WAHL", 2, 255, R),
    f("CLEAN", "SÄUBERN", 1, 1, 0),
    f("CODE", "CODE", 1, 1, 0),
    f("COLUMN", "SPALTE", 0, 1, 0),
    f("COLUMNS", "SPALTEN", 1, 1, 0),
    f("COMBIN", "KOMBINATIONEN", 2, 2, 0),
    f("COMBINA", "KOMBINATIONEN2", 2, 2, N),
    f("CONCAT", "TEXTKETTE", 1, 255, N),
    f("CONCATENATE", "VERKETTEN", 1, 255, 0),
    f("CONFIDENCE", "KONFIDENZ", 3, 3, 0),
    f("CONFIDENCE.NORM", "KONFIDENZ.NORM", 3, 3, N),
    f("CORREL", "KORREL", 2, 2, 0),
    f("COS", "COS", 1, 1, 0),
    f("COSH", "COSHYP", 1, 1, 0),
    f("COT", "COT", 1, 1, N),
    f("COTH", "COTHYP", 1, 1, N),
    f("COUNT", "ANZAHL", 1, 255, 0),
    f("COUNTA", "ANZAHL2", 1, 255, 0),
    f("COUNTBLANK", "ANZAHLLEEREZELLEN", 1, 1, 0),
    f("COUNTIF", "ZÄHLENWENN", 2, 2, 0),
    f("COUNTIFS", "ZÄHLENWENNS", 2, 255, 0),
    f("COVAR", "KOVAR", 2, 2, 0),
    f("COVARIANCE.P", "KOVARIANZ.P", 2, 2, N),
    f("COVARIANCE.S", "KOVARIANZ.S", 2, 2, N),
    f("CSC", "COSEC", 1, 1, N),
    f("CSCH", "COSECHYP", 1, 1, N),
    f("CUMIPMT", "KUMZINSZ", 6, 6, 0),
    f("CUMPRINC", "KUMKAPITAL", 6, 6, 0),
    f("DATE", "DATUM", 3, 3, 0),
    f("DATEDIF", "DATEDIF", 3, 3, 0),
    f("DATEVALUE", "DATWERT", 1, 1, 0),
    f("DAVERAGE", "DBMITTELWERT", 3, 3, 0),
    f("DAY", "TAG", 1, 1, 0),
    f("DAYS", "TAGE", 2, 2, N),
    f("DAYS360", "TAGE360", 2, 3, 0),
    f("DB", "GDA2", 4, 5, 0),
    f("DCOUNT", "DBANZAHL", 3, 3, 0),
    f("DCOUNTA", "DBANZAHL2", 3, 3, 0),
    f("DDB", "GDA", 4, 5, 0),
    f("DEC2BIN", "DEZINBIN", 1, 2, 0),
    f("DEC2HEX", "DEZINHEX", 1, 2, 0),
    f("DEC2OCT", "DEZINOKT", 1, 2, 0),
    f("DECIMAL", "DEZIMAL", 2, 2, N),
    f("DEGREES", "GRAD", 1, 1, 0),
    f("DELTA", "DELTA", 1, 2, 0),
    f("DEVSQ", "SUMQUADABW", 1, 255, 0),
    f("DGET", "DBAUSZUG", 3, 3, 0),
    f("DMAX", "DBMAX", 3, 3, 0),
    f("DMIN", "DBMIN", 3, 3, 0),
    f("DOLLARDE", "NOTIERUNGDEZ", 2, 2, 0),
    f("DOLLARFR", "NOTIERUNGBRU", 2, 2, 0),
    f("DPRODUCT", "DBPRODUKT", 3, 3, 0),
    f("DSUM", "DBSUMME", 3, 3, 0),
    f("EDATE", "EDATUM", 2, 2, 0),
    f("EFFECT", "EFFEKTIV", 2, 2, 0),
    f("EOMONTH", "MONATSENDE", 2, 2, 0),
    f("ERF", "GAUSSFEHLER", 1, 2, 0),
    f("ERFC", "GAUSSFKOMPL", 1, 1, 0),
    f("ERROR.TYPE", "FEHLER.TYP", 1, 1, 0),
    f("EVEN", "GERADE", 1, 1, 0),
    f("EXACT", "IDENTISCH", 2, 2, 0),
    f("EXP", "EXP", 1, 1, 0),
    f("EXPON.DIST", "EXPON.VERT", 3, 3, N),
    f("EXPONDIST", "EXPONVERT", 3, 3, 0),
    f("FACT", "FAKULTÄT", 1, 1, 0),
    f("FACTDOUBLE", "ZWEIFAKULTÄT", 1, 1, 0),
    f("FALSE", "FALSCH", 0, 0, 0),
    f("FILTER", "FILTER", 2, 3, X),
    f("FIND", "FINDEN", 2, 3, 0),
    f("FISHER", "FISHER", 1, 1, 0),
    f("FISHERINV", "FISHERINV", 1, 1, 0),
    f("FIXED", "FEST", 1, 3, 0),
    f("FLOOR", "UNTERGRENZE", 2, 2, 0),
    f("FLOOR.MATH", "UNTERGRENZE.MATHEMATIK", 1, 3, N),
    f("FORECAST", "SCHÄTZER", 3, 3, 0),
    f("FORECAST.LINEAR", "PROGNOSE.LINEAR", 3, 3, N),
    f("FORMULATEXT", "FORMELTEXT", 1, 1, N),
    f("FREQUENCY", "HÄUFIGKEIT", 2, 2, 0),
    f("FV", "ZW", 3, 5, 0),
    f("FVSCHEDULE", "ZW2", 2, 2, 0),
    f("GAMMA", "GAMMA", 1, 1, N),
    f("GAMMALN", "GAMMALN", 1, 1, 0),
    f("GAUSS", "GAUSS", 1, 1, N),
    f("GCD", "GGT", 1, 255, 0),
    f("GEOMEAN", "GEOMITTEL", 1, 255, 0),
    f("GESTEP", "GGANZZAHL", 1, 2, 0),
    f("HARMEAN", "HARMITTEL", 1, 255, 0),
    f("HEX2BIN", "HEXINBIN", 1, 2, 0),
    f("HEX2DEC", "HEXINDEZ", 1, 1, 0),
    f("HEX2OCT", "HEXINOKT", 1, 2, 0),
    f("HLOOKUP", "WVERWEIS", 3, 4, 0),
    f("HOUR", "STUNDE", 1, 1, 0),
    f("HYPERLINK", "HYPERLINK", 1, 2, 0),
    f("IF", "WENN", 1, 3, R),
    f("IFERROR", "WENNFEHLER", 2, 2, 0),
    f("IFNA", "WENNNV", 2, 2, N),
    f("IFS", "WENNS", 2, 254, N | R),
    f("INDEX", "INDEX", 2, 4, R),
    f("INDIRECT", "INDIREKT", 1, 2, R | V),
    f("INT", "GANZZAHL", 1, 1, 0),
    f("INTERCEPT", "ACHSENABSCHNITT", 2, 2, 0),
    f("IPMT", "ZINSZ", 4, 6, 0),
    f("IRR", "IKV", 1, 2, 0),
    f("ISBLANK", "ISTLEER", 1, 1, 0),
    f("ISERR", "ISTFEHL", 1, 1, 0),
    f("ISERROR", "ISTFEHLER", 1, 1, 0),
    f("ISEVEN", "ISTGERADE", 1, 1, 0),
    f("ISFORMULA", "ISTFORMEL", 1, 1, N),
    f("ISLOGICAL", "ISTLOG", 1, 1, 0),
    f("ISNA", "ISTNV", 1, 1, 0),
    f("ISNONTEXT", "ISTKTEXT", 1, 1, 0),
    f("ISNUMBER", "ISTZAHL", 1, 1, 0),
    f("ISODD", "ISTUNGERADE", 1, 1, 0),
    f("ISOWEEKNUM", "ISOKALENDERWOCHE", 1, 1, N),
    f("ISPMT", "ISPMT", 4, 4, 0),
    f("ISREF", "ISTBEZUG", 1, 1, 0),
    f("ISTEXT", "ISTTEXT", 1, 1, 0),
    f("KURT", "KURT", 1, 255, 0),
    f("LARGE", "KGRÖSSTE", 2, 2, 0),
    f("LCM", "KGV", 1, 255, 0),
    f("LEFT", "LINKS", 1, 2, 0),
    f("LEN", "LÄNGE", 1, 1, 0),
    f("LN", "LN", 1, 1, 0),
    f("LOG", "LOG", 1, 2, 0),
    f("LOG10", "LOG10", 1, 1, 0),
    f("LOOKUP", "VERWEIS", 2, 3, 0),
    f("LOWER", "KLEIN", 1, 1, 0),
    f("MATCH", "VERGLEICH", 2, 3, 0),
    f("MAX", "MAX", 1, 255, 0),
    f("MAXA", "MAXA", 1, 255, 0),
    f("MAXIFS", "MAXWENNS", 3, 255, N),
    f("MDETERM", "MDET", 1, 1, 0),
    f("MEDIAN", "MEDIAN", 1, 255, 0),
    f("MID", "TEIL", 3, 3, 0),
    f("MIN", "MIN", 1, 255, 0),
    f("MINA", "MINA", 1, 255, 0),
    f("MINIFS", "MINWENNS", 3, 255, N),
    f("MINUTE", "MINUTE", 1, 1, 0),
    f("MINVERSE", "MINV", 1, 1, 0),
    f("MIRR", "QIKV", 3, 3, 0),
    f("MMULT", "MMULT", 2, 2, 0),
    f("MOD", "REST", 2, 2, 0),
    f("MODE", "MODALWERT", 1, 255, 0),
    f("MODE.SNGL", "MODUS.EINF", 1, 255, N),
    f("MONTH", "MONAT", 1, 1, 0),
    f("MROUND", "VRUNDEN", 2, 2, 0),
    f("MULTINOMIAL", "POLYNOMIAL", 1, 255, 0),
    f("N", "N", 1, 1, 0),
    f("NA", "NV", 0, 0, 0),
    f("NETWORKDAYS", "NETTOARBEITSTAGE", 2, 3, 0),
    f("NETWORKDAYS.INTL", "NETTOARBEITSTAGE.INTL", 2, 4, 0),
    f("NOMINAL", "NOMINAL", 2, 2, 0),
    f("NORM.DIST", "NORM.VERT", 4, 4, N),
    f("NORM.INV", "NORM.INV", 3, 3, N),
    f("NORM.S.DIST", "NORM.S.VERT", 2, 2, N),
    f("NORM.S.INV", "NORM.S.INV", 1, 1, N),
    f("NORMDIST", "NORMVERT", 4, 4, 0),
    f("NORMINV", "NORMINV", 3, 3, 0),
    f("NORMSDIST", "STANDNORMVERT", 1, 1, 0),
    f("NORMSINV", "STANDNORMINV", 1, 1, 0),
    f("NOT", "NICHT", 1, 1, 0),
    f("NOW", "JETZT", 0, 0, V),
    f("NPER", "ZZR", 3, 5, 0),
    f("NPV", "NBW", 2, 255, 0),
    f("NUMBERVALUE", "ZAHLENWERT", 1, 3, N),
    f("OCT2BIN", "OKTINBIN", 1, 2, 0),
    f("OCT2DEC", "OKTINDEZ", 1, 1, 0),
    f("OCT2HEX", "OKTINHEX", 1, 2, 0),
    f("ODD", "UNGERADE", 1, 1, 0),
    f("OFFSET", "BEREICH.VERSCHIEBEN", 3, 5, R | V),
    f("OR", "ODER", 1, 255, 0),
    f("PDURATION", "PDURATION", 3, 3, N),
    f("PEARSON", "PEARSON", 2, 2, 0),
    f("PERCENTILE", "QUANTIL", 2, 2, 0),
    f("PERCENTILE.EXC", "QUANTIL.EXKL", 2, 2, N),
    f("PERCENTILE.INC", "QUANTIL.INKL", 2, 2, N),
    f("PERCENTRANK", "QUANTILSRANG", 2, 3, 0),
    f("PERCENTRANK.INC", "QUANTILSRANG.INKL", 2, 3, N),
    f("PERMUT", "VARIATIONEN", 2, 2, 0),
    f("PERMUTATIONA", "VARIATIONEN2", 2, 2, N),
    f("PHI", "PHI", 1, 1, N),
    f("PI", "PI", 0, 0, 0),
    f("PMT", "RMZ", 3, 5, 0),
    f("POISSON", "POISSON", 3, 3, 0),
    f("POISSON.DIST", "POISSON.VERT", 3, 3, N),
    f("POWER", "POTENZ", 2, 2, 0),
    f("PPMT", "KAPZ", 4, 6, 0),
    f("PRODUCT", "PRODUKT", 1, 255, 0),
    f("PROPER", "GROSS2", 1, 1, 0),
    f("PV", "BW", 3, 5, 0),
    f("QUARTILE", "QUARTILE", 2, 2, 0),
    f("QUARTILE.EXC", "QUARTILE.EXKL", 2, 2, N),
    f("QUARTILE.INC", "QUARTILE.INKL", 2, 2, N),
    f("QUOTIENT", "QUOTIENT", 2, 2, 0),
    f("RADIANS", "BOGENMASS", 1, 1, 0),
    f("RAND", "ZUFALLSZAHL", 0, 0, V),
    f("RANDBETWEEN", "ZUFALLSBEREICH", 2, 2, V),
    f("RANK", "RANG", 2, 3, 0),
    f("RANK.AVG", "RANG.MITTELW", 2, 3, N),
    f("RANK.EQ", "RANG.GLEICH", 2, 3, N),
    f("RATE", "ZINS", 3, 6, 0),
    f("REPLACE", "ERSETZEN", 4, 4, 0),
    f("REPT", "WIEDERHOLEN", 2, 2, 0),
    f("RIGHT", "RECHTS", 1, 2, 0),
    f("ROMAN", "RÖMISCH", 1, 2, 0),
    f("ROUND", "RUNDEN", 2, 2, 0),
    f("ROUNDDOWN", "ABRUNDEN", 2, 2, 0),
    f("ROUNDUP", "AUFRUNDEN", 2, 2, 0),
    f("ROW", "ZEILE", 0, 1, 0),
    f("ROWS", "ZEILEN", 1, 1, 0),
    f("RRI", "ZSATZINVEST", 3, 3, N),
    f("RSQ", "BESTIMMTHEITSMASS", 2, 2, 0),
    f("SEARCH", "SUCHEN", 2, 3, 0),
    f("SEC", "SEC", 1, 1, N),
    f("SECH", "SECHYP", 1, 1, N),
    f("SECOND", "SEKUNDE", 1, 1, 0),
    f("SEQUENCE", "SEQUENZ", 1, 4, N),
    f("SERIESSUM", "POTENZREIHE", 4, 4, 0),
    f("SHEET", "BLATT", 0, 1, N),
    f("SHEETS", "BLÄTTER", 0, 1, N),
    f("SIGN", "VORZEICHEN", 1, 1, 0),
    f("SIN", "SIN", 1, 1, 0),
    f("SINH", "SINHYP", 1, 1, 0),
    f("SKEW", "SCHIEFE", 1, 255, 0),
    f("SLN", "LIA", 3, 3, 0),
    f("SLOPE", "STEIGUNG", 2, 2, 0),
    f("SMALL", "KKLEINSTE", 2, 2, 0),
    f("SORT", "SORTIEREN", 1, 4, X),
    f("SQRT", "WURZEL", 1, 1, 0),
    f("SQRTPI", "WURZELPI", 1, 1, 0),
    f("STANDARDIZE", "STANDARDISIERUNG", 3, 3, 0),
    f("STDEV", "STABW", 1, 255, 0),
    f("STDEV.P", "STABW.N", 1, 255, N),
    f("STDEV.S", "STABW.S", 1, 255, N),
    f("STDEVA", "STABWA", 1, 255, 0),
    f("STDEVP", "STABWN", 1, 255, 0),
    f("STDEVPA", "STABWNA", 1, 255, 0),
    f("STEYX", "STFEHLERYX", 2, 2, 0),
    f("SUBSTITUTE", "WECHSELN", 3, 4, 0),
    f("SUBTOTAL", "TEILERGEBNIS", 2, 255, 0),
    f("SUM", "SUMME", 1, 255, 0),
    f("SUMIF", "SUMMEWENN", 2, 3, 0),
    f("SUMIFS", "SUMMEWENNS", 3, 255, 0),
    f("SUMPRODUCT", "SUMMENPRODUKT", 1, 255, 0),
    f("SUMSQ", "QUADRATESUMME", 1, 255, 0),
    f("SUMX2MY2", "SUMMEX2MY2", 2, 2, 0),
    f("SUMX2PY2", "SUMMEX2PY2", 2, 2, 0),
    f("SUMXMY2", "SUMMEXMY2", 2, 2, 0),
    f("SWITCH", "ERSTERWERT", 3, 254, N),
    f("SYD", "DIA", 4, 4, 0),
    f("T", "T", 1, 1, 0),
    f("TAN", "TAN", 1, 1, 0),
    f("TANH", "TANHYP", 1, 1, 0),
    f("TEXT", "TEXT", 2, 2, 0),
    f("TEXTJOIN", "TEXTVERKETTEN", 3, 255, N),
    f("TIME", "ZEIT", 3, 3, 0),
    f("TIMEVALUE", "ZEITWERT", 1, 1, 0),
    f("TODAY", "HEUTE", 0, 0, V),
    f("TRANSPOSE", "MTRANS", 1, 1, 0),
    f("TRIM", "GLÄTTEN", 1, 1, 0),
    f("TRIMMEAN", "GESTUTZTMITTEL", 2, 2, 0),
    f("TRUE", "WAHR", 0, 0, 0),
    f("TRUNC", "KÜRZEN", 1, 2, 0),
    f("TYPE", "TYP", 1, 1, 0),
    f("UNICHAR", "UNIZEICHEN", 1, 1, N),
    f("UNICODE", "UNICODE", 1, 1, N),
    f("UNIQUE", "EINDEUTIG", 1, 3, N),
    f("UPPER", "GROSS", 1, 1, 0),
    f("VALUE", "WERT", 1, 1, 0),
    f("VAR", "VARIANZ", 1, 255, 0),
    f("VAR.P", "VAR.P", 1, 255, N),
    f("VAR.S", "VAR.S", 1, 255, N),
    f("VARA", "VARIANZA", 1, 255, 0),
    f("VARP", "VARIANZEN", 1, 255, 0),
    f("VARPA", "VARIANZENA", 1, 255, 0),
    f("VLOOKUP", "SVERWEIS", 3, 4, 0),
    f("WEEKDAY", "WOCHENTAG", 1, 2, 0),
    f("WEEKNUM", "KALENDERWOCHE", 1, 2, 0),
    f("WORKDAY", "ARBEITSTAG", 2, 3, 0),
    f("WORKDAY.INTL", "ARBEITSTAG.INTL", 2, 4, 0),
    f("XIRR", "XINTZINSFUSS", 2, 3, 0),
    f("XLOOKUP", "XVERWEIS", 3, 6, N | R),
    f("XMATCH", "XVERGLEICH", 2, 4, N),
    f("XNPV", "XKAPITALWERT", 3, 3, 0),
    f("XOR", "XODER", 1, 255, N),
    f("YEAR", "JAHR", 1, 1, 0),
    f("YEARFRAC", "BRTEILJAHRE", 2, 3, 0),
];

/// A function, as its place in [`FUNCTIONS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Function(pub(crate) u16);

/// Names in ODS files that differ from the English ones. The rest of the newer ones
/// that OpenFormula does not have begins with `COM.MICROSOFT.`.
const ODS: &[(&str, &str)] = &[
    ("CEILING", "COM.MICROSOFT.CEILING"),
    ("FLOOR", "COM.MICROSOFT.FLOOR"),
    ("FORMULATEXT", "FORMULA"),
    ("ERROR.TYPE", "ERROR.TYPE"),
    ("NORMSDIST", "LEGACY.NORMSDIST"),
    ("NORMSINV", "LEGACY.NORMSINV"),
    ("NETWORKDAYS.INTL", "COM.MICROSOFT.NETWORKDAYS.INTL"),
    ("WORKDAY.INTL", "COM.MICROSOFT.WORKDAY.INTL"),
];

/// Newer in Excel, but known to OpenFormula by the same name
const ODS_KNOWS: &[&str] = &[
    "ACOT", "ACOTH", "ARABIC", "BASE", "BITAND", "BITLSHIFT", "BITOR", "BITRSHIFT", "BITXOR", "COMBINA", "COT", "COTH", "CSC", "CSCH", "DAYS", "DECIMAL",
    "GAMMA", "GAUSS", "IFNA", "ISFORMULA", "ISOWEEKNUM", "NUMBERVALUE", "PDURATION", "PERMUTATIONA", "PHI", "RRI", "SEC", "SECH", "SHEET", "SHEETS",
    "UNICHAR", "UNICODE", "XOR",
];

impl Function {
    pub fn definition(self) -> &'static Definition {
        &FUNCTIONS[self.0 as usize]
    }
    pub fn all() -> impl Iterator<Item = Function> {
        (0..FUNCTIONS.len() as u16).map(Function)
    }
    pub fn english(name: &str) -> Option<Function> {
        FUNCTIONS.binary_search_by(|d| d.english.cmp(name)).ok().map(|at| Function(at as u16))
    }
    pub(crate) fn named(name: &str, grammar: Grammar) -> Option<Function> {
        let upper = name.to_uppercase();
        let upper = upper.strip_prefix("_XLFN.").unwrap_or(&upper);
        let upper = upper.strip_prefix("_XLWS.").unwrap_or(upper);
        if grammar.file == File::Ods {
            if let Some((english, _)) = ODS.iter().find(|o| o.1 == upper) {
                return Self::english(english);
            }
            // These have other rules there, so they are not the functions of Excel
            if matches!(upper, "CEILING" | "FLOOR") {
                return None;
            }
            return Self::english(upper.strip_prefix("COM.MICROSOFT.").unwrap_or(upper));
        }
        if grammar.words == Words::German {
            if let Some(at) = FUNCTIONS.iter().position(|d| d.german == upper) {
                return Some(Function(at as u16));
            }
        }
        Self::english(upper)
    }
    /// For people, in the language of the grammar.
    pub fn name(self, grammar: Grammar) -> &'static str {
        match grammar.words {
            Words::English => self.definition().english,
            Words::German => self.definition().german,
        }
    }
    pub(crate) fn write_name(self, grammar: Grammar, to: &mut String) {
        let definition = self.definition();
        match grammar.file {
            File::None => to.push_str(self.name(grammar)),
            File::Xlsx => {
                if definition.flags & (N | X) != 0 {
                    to.push_str("_xlfn.");
                }
                if definition.flags & X != 0 {
                    to.push_str("_xlws.");
                }
                to.push_str(definition.english);
            }
            File::Ods => match ODS.iter().find(|o| o.0 == definition.english) {
                Some((_, name)) => to.push_str(name),
                None => {
                    if definition.flags & (N | X) != 0 && !ODS_KNOWS.contains(&definition.english) {
                        to.push_str("COM.MICROSOFT.");
                    }
                    to.push_str(definition.english);
                }
            },
        }
    }
}

pub(super) const ERRORS: &[(Error, &str, &str)] = &[
    (Error::Null, "#NULL!", "#NULL!"),
    (Error::Div0, "#DIV/0!", "#DIV/0!"),
    (Error::Value, "#VALUE!", "#WERT!"),
    (Error::Ref, "#REF!", "#BEZUG!"),
    (Error::Name, "#NAME?", "#NAME?"),
    (Error::Num, "#NUM!", "#ZAHL!"),
    (Error::NotAvailable, "#N/A", "#NV"),
];

/// How an error is shown.
pub fn error(error: Error, words: Words) -> &'static str {
    let error = if error == Error::Circle { Error::Ref } else { error };
    ERRORS.iter().find(|e| e.0 == error).map_or("#VALUE!", |e| if words == Words::German { e.2 } else { e.1 })
}

pub fn boolean_name(value: bool, words: Words) -> &'static str {
    match (value, words) {
        (true, Words::English) => "TRUE",
        (false, Words::English) => "FALSE",
        (true, Words::German) => "WAHR",
        (false, Words::German) => "FALSCH",
    }
}

pub fn boolean(text: &str, words: Words) -> Option<bool> {
    [true, false].into_iter().find(|&b| text.eq_ignore_ascii_case(boolean_name(b, words)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted() {
        assert!(FUNCTIONS.windows(2).all(|w| w[0].english < w[1].english));
    }
}
