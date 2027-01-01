use libnumfmt::{date, input, show, show_text, Locale};

#[track_caller]
fn shows(language: &str, list: &[(f64, &str, &str)]) {
    for (number, code, text) in list {
        assert_eq!(show(*number, code, Locale::of(language), false).text.replace(['\u{2007}', '\u{2008}'], " "), *text, "{number} as {code}");
    }
}

#[test]
fn numbers() {
    shows("en", &[
        (1234.5, "0", "1235"), (1234.5, "0.00", "1234.50"), (1234567.891, "#,##0.00", "1,234,567.89"), (-1234.5, "#,##0.00", "-1,234.50"),
        (0.0, "#,##0.00", "0.00"), (0.5, "#.##", ".5"), (0.0, "#", ""), (5.0, "000", "005"), (1234.0, "0,000,000", "0,001,234"),
        (0.125, "0%", "13%"), (0.125, "0.0%", "12.5%"), (2.675, "0.00", "2.68"), (1.005, "0.00", "1.01"),
        (1234567.0, "0,", "1235"), (1234567.0, "0.0,,", "1.2"), (1234567.0, "#,##0,\"k\"", "1,235k"),
        (12345.678, "0.00E+00", "1.23E+04"), (0.00012, "0.00E+00", "1.20E-04"), (12345.678, "##0.0E+0", "12.3E+3"), (9.999, "0.0E+00", "1.0E+01"), (0.0, "0.00E+00", "0.00E+00"),
        (-5.0, "0;(0)", "(5)"), (0.0, "0;-0;\"none\"", "none"), (-0.001, "0.00", "0.00"), (-0.001, "0.00;-0.00", "-0.00"),
        (1.5, "# ?/?", "1 1/2"), (0.333333333, "# ?/?", "1/3"), (3.14159, "# ??/??", "3 14/99"), (0.3, "# ?/8", "2/8"), (2.0, "# ?/?", "2"), (0.75, "?/?", "3/4"),
        (150.0, "[>100]\"big\";\"small\"", "big"), (50.0, "[>100]\"big\";\"small\"", "small"),
        (1234.5, "$#,##0.00_);[Red]($#,##0.00)", "$1,234.50 "), (-1234.5, "$#,##0.00_);[Red]($#,##0.00)", "($1,234.50)"),
        (5551234.0, "000-0000", "555-1234"), (12.0, "0 \"pcs\"", "12 pcs"), (3.0, "General\" m\"", "3 m"), (3.5, "[$€-407] 0.00", "€ 3.50"), (12.5, "0.0??", "12.5  "),
    ]);
    shows("de", &[(1234567.891, "#,##0.00", "1.234.567,89"), (1234.5, "#,##0.00\\ \"€\"", "1.234,50 €"), (0.5, "General", "0,5")]);
    shows("gsw", &[(1234.5, "#,##0.00", "1’234.50")]);
    assert_eq!(show(-1.0, "0;[Red]-0", Locale::of("en"), false).colour, Some(0xFF0000));
    assert_eq!(show_text("a", "0;0;0;\"<\"@\">\"").text, "<a>");
    assert_eq!(show_text("a", "0.00").text, "a");
}

#[test]
fn dates() {
    let day = date::number(2026, 12, 31) as f64;
    shows("en", &[
        (day, "yyyy-mm-dd", "2026-12-31"), (day, "d mmm yy", "31 Dec 26"), (day, "dddd, mmmm d", "Thursday, December 31"), (day + 0.75, "h:mm AM/PM", "6:00 PM"), (day, "h:mm AM/PM", "12:00 AM"),
        (day + 0.52105, "hh:mm:ss", "12:30:19"), (1.5, "[h]:mm", "36:00"), (0.0625, "mm:ss", "30:00"), (day + 0.999999, "yyyy-mm-dd hh:mm", "2027-01-01 00:00"),
        (0.000012, "ss.000", "01.037"), (day, "m/d/yyyy", "12/31/2026"), (0.05, "[mm]:ss", "72:00"), (day, "mmmmm", "D"),
    ]);
    shows("de", &[(day, "dddd, d. mmmm yyyy", "Donnerstag, 31. Dezember 2026"), (day, "dd/mm/yyyy", "31.12.2026")]);
    assert!(show(-1.0, "yyyy", Locale::of("en"), false).fill.is_some());
    assert_eq!(show(0.0, "yyyy-mm-dd", Locale::of("en"), true).text, "1904-01-01");
}

#[test]
fn typed() {
    let today = date::number(2026, 12, 31);
    let read = |language: &str, text: &str| input::read(text, Locale::of(language), today).map(|i| (i.number, i.format.unwrap_or_default()));
    for (language, text, number) in [
        ("de", "1.234,5", 1234.5), ("de", "1,5", 1.5), ("de", "-3", -3.0), ("de", ",5", 0.5), ("de", "12,5%", 0.125), ("de", "5 €", 5.0), ("de", "-1.000 €", -1000.0), ("de", "(12)", -12.0),
        ("en", "1,234.5", 1234.5), ("en", "$5", 5.0), ("en", "1e3", 1000.0), ("en", "1 1/2", 1.5), ("gsw", "1’000.5", 1000.5), ("gsw", "1'000", 1000.0), ("fr", "1 000,5", 1000.5), ("en", "7.1%", 0.071),
    ] {
        assert_eq!(read(language, text).map(|r| r.0), Some(number), "{text}");
    }
    let days = |y, m, d| Some(date::number(y, m, d) as f64);
    for (language, text, day) in [
        ("de", "31.12.2026", days(2026, 12, 31)), ("de", "1.2.", days(2026, 2, 1)), ("de", "1.2.27", days(2027, 2, 1)), ("en", "2/1/2027", days(2027, 2, 1)), ("en", "2026-02-01", days(2026, 2, 1)),
        ("de", "3. März 2025", days(2025, 3, 3)), ("en", "Mar 3, 2025", days(2025, 3, 3)), ("en", "3-Mar-25", days(2025, 3, 3)), ("de", "Mai 2026", days(2026, 5, 1)), ("fr", "3 février 2025", days(2025, 2, 3)),
    ] {
        assert_eq!(read(language, text).map(|r| r.0), day, "{text}");
    }
    assert_eq!(read("de", "12:30").unwrap(), (0.5208333333333334, "hh:mm".into()));
    assert_eq!(read("en", "3:00 PM").unwrap().0, 0.625);
    assert_eq!(read("de", "31.12.2026 12:00").unwrap().0, date::number(2026, 12, 31) as f64 + 0.5);
    for (language, text) in [
        ("de", "1.5"), ("de", "1.23"), ("de", "12.3456"), ("de", "abc"), ("de", "1a"), ("de", "30.2.2026"), ("de", "1,2,3"), ("de", "1:75"), ("en", "1,23"), ("en", "13/13/2026"), ("de", "--5"), ("de", "%"), ("de", ""), ("de", "1.2.3.4"),
        ("de", "+49 171 123"), ("en", "1-2-3-4"), ("de", "5 Äpfel"), ("en", "1e99999"), ("en", "1/2/3/4"),
    ] {
        assert_eq!(read(language, text), None, "{text}");
    }
}

#[test]
fn numbers_as_they_are_shown() {
    for (number, code, rounded) in [
        (2.49, "0.0", 2.5), (2.345, "0.00", 2.35), (-2.345, "#,##0.00", -2.35), (0.12345, "0.0%", 0.123), (1234567.0, "#,##0,", 1235000.0), (1234567.0, "0.0,,", 1200000.0),
        (123456.0, "0.00E+00", 123000.0), (123456.0, "##0.0E+0", 123500.0), (0.4, "0", 0.0), (1e20, "0.00", 1e20), (2.5, "0.00 \"€\"", 2.5), (-1.26, "0.0;(0.00)", -1.26), (0.1 + 0.2, "0.00", 0.3), (-2.52, "# ?/?", -2.5), (0.2, "# ?/4", 0.25),
        // No fixed count of digits
        (1.23456789, "General", 1.23456789), (46387.123456, "dd.mm.yyyy", 46387.123456), (2.49, "@", 2.49), (2.49, "\"x\"", 2.49),
    ] {
        assert_eq!(libnumfmt::as_shown(number, code), rounded, "{number} {code}");
        // It looks the same as before
        let locale = Locale::of("en");
        assert_eq!(show(number, code, locale, false), show(rounded, code, locale, false), "{number} {code}");
    }
}

#[test]
fn anything_may_come() {
    let letters: Vec<char> = "0#?.,%E+-/@;\"\\_*[]$hmsyd AMPGeneral€é:()19".chars().collect();
    let mut seed = 3u64;
    let mut random = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    for _ in 0..300_000 {
        let code: String = (0..random() % 14).map(|_| letters[random() % letters.len()]).collect();
        let number = [0.0, 1.0, -1.5, 1e300, 1e-300, 46387.7, -0.0, 123456.789, f64::MAX][random() % 9];
        for language in ["en", "de"] {
            show(number, &code, Locale::of(language), false);
            show_text("x", &code);
            libnumfmt::as_shown(number, &code);
            input::read(&code, Locale::of(language), 46387);
        }
    }
}
