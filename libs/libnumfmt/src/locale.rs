//! Separators and names of each language of anyOS.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    DayFirst,
    MonthFirst,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Locale {
    pub language: &'static str,
    pub decimal: char,
    /// Between thousands
    pub group: char,
    /// Between the parts of a date
    pub date: char,
    pub order: Order,
    pub months: [&'static str; 12],
    pub short_months: [&'static str; 12],
    /// From Sunday
    pub days: [&'static str; 7],
    pub short_days: [&'static str; 7],
    /// The usual currency, and whether it stands before the number
    pub currency: (&'static str, bool),
}

impl Locale {
    /// English for a language that is not known.
    pub fn of(language: &str) -> &'static Locale {
        let short = language.split(['-', '_']).next().unwrap_or("en");
        LOCALES.iter().find(|l| l.language == short).unwrap_or(&LOCALES[0])
    }
    /// The usual format of a date, in the English form of files.
    pub fn date_format(&self) -> &'static str {
        match (self.order, self.date) {
            (Order::MonthFirst, _) => "m/d/yyyy",
            (_, '/') => "dd/mm/yyyy",
            _ => "dd.mm.yyyy",
        }
    }
    pub fn currency_format(&self) -> &'static str {
        match self.language {
            "en" => "\"$\"#,##0.00",
            "gsw" => "\"CHF\" #,##0.00",
            "pl" => "#,##0.00\\ \"zł\"",
            _ => "#,##0.00\\ \"€\"",
        }
    }
}

const EURO: (&str, bool) = ("€", false);
/// Between thousands in French, Polish and Spanish texts
const NARROW: char = '\u{a0}';

static LOCALES: &[Locale] = &[
    Locale {
        language: "en",
        decimal: '.',
        group: ',',
        date: '/',
        order: Order::MonthFirst,
        months: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        short_months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
        days: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
        short_days: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
        currency: ("$", true),
    },
    Locale {
        language: "de",
        decimal: ',',
        group: '.',
        date: '.',
        order: Order::DayFirst,
        months: GERMAN_MONTHS,
        short_months: GERMAN_SHORT_MONTHS,
        days: GERMAN_DAYS,
        short_days: GERMAN_SHORT_DAYS,
        currency: EURO,
    },
    Locale {
        language: "gsw",
        decimal: '.',
        group: '’',
        date: '.',
        order: Order::DayFirst,
        months: GERMAN_MONTHS,
        short_months: GERMAN_SHORT_MONTHS,
        days: GERMAN_DAYS,
        short_days: GERMAN_SHORT_DAYS,
        currency: ("CHF", true),
    },
    Locale {
        language: "fr",
        decimal: ',',
        group: NARROW,
        date: '/',
        order: Order::DayFirst,
        months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
        short_months: ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
        days: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
        short_days: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
        currency: EURO,
    },
    Locale {
        language: "it",
        decimal: ',',
        group: '.',
        date: '/',
        order: Order::DayFirst,
        months: ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
        short_months: ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
        days: ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"],
        short_days: ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
        currency: EURO,
    },
    Locale {
        language: "es",
        decimal: ',',
        group: '.',
        date: '/',
        order: Order::DayFirst,
        months: ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
        short_months: ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"],
        days: ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
        short_days: ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
        currency: EURO,
    },
    Locale {
        language: "pl",
        decimal: ',',
        group: NARROW,
        date: '.',
        order: Order::DayFirst,
        months: ["styczeń", "luty", "marzec", "kwiecień", "maj", "czerwiec", "lipiec", "sierpień", "wrzesień", "październik", "listopad", "grudzień"],
        short_months: ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"],
        days: ["niedziela", "poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota"],
        short_days: ["niedz.", "pon.", "wt.", "śr.", "czw.", "pt.", "sob."],
        currency: ("zł", false),
    },
];

const GERMAN_MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const GERMAN_SHORT_MONTHS: [&str; 12] = ["Jan", "Feb", "Mrz", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"];
const GERMAN_DAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
const GERMAN_SHORT_DAYS: [&str; 7] = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];
