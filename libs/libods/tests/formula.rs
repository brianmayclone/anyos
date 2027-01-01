use libods::formula::{from_excel, to_excel};

/// Both directions: the text of ODF as LibreOffice writes it, and that of Excel.
const SAME: &[(&str, &str)] = &[
    ("SUM([.A1:.B2];1)", "SUM(A1:B2,1)"),
    ("[.$A$1]+[.B$2]*[.$C3]", "$A$1+B$2*$C3"),
    ("[$'Bl''a t'.$A$1]+[$Sheet1.A:.B]", "'Bl''a t'!$A$1+Sheet1!A:B"),
    ("[.A1:.B2]![.B1:.C3]", "A1:B2 B1:C3"),
    ("SUM(([.A1]~[.B1:.B2]))", "SUM((A1,B1:B2))"),
    ("SUM({1;2|3;-4})", "SUM({1,2;3,-4})"),
    ("SUM([.3:.3])", "SUM(3:3)"),
    ("SUM([$Jan.A1:$März.A1])", "SUM(Jan:März!A1)"),
    ("SUM([$Jan.A1:$'Q 4'.B2])", "SUM('Jan:Q 4'!A1:B2)"),
    ("IF([.A1];;\"a\"\"b;[.C1]\")", "IF(A1,,\"a\"\"b;[.C1]\")"),
    ("-[.A1]^2%<>1.5E-3&\"x\"", "-A1^2%<>1.5E-3&\"x\""),
    ("MYNAME+1", "MYNAME+1"),
    ("LOG10([.A1])", "LOG10(A1)"),
    ("NOSUCH(1)", "NOSUCH(1)"),
    ("[.A1]:INDEX([.B:.B];3)", "A1:INDEX(B:B,3)"),
    ("[.#REF!]+#N/A", "#REF!+#N/A"),
    ("LEGACY.FDIST(1;2;3)", "FDIST(1,2,3)"),
    ("COM.MICROSOFT.CEILING([.A1];2)", "CEILING(A1,2)"),
    ("COM.MICROSOFT.XLOOKUP(1;[.A:.A];[.B:.B])", "XLOOKUP(1,A:A,B:B)"),
    ("FDIST(1;2;3;TRUE())", "F.DIST(1,2,3,TRUE())"),
    ("ORG.LIBREOFFICE.ROUNDSIG(1;2)", "ORG.LIBREOFFICE.ROUNDSIG(1,2)"),
];

#[test]
fn both_directions() {
    for (odf, excel) in SAME {
        let odf = format!("of:={odf}");
        assert_eq!(to_excel(&odf).as_deref(), Some(*excel), "{odf}");
        assert_eq!(from_excel(excel).as_deref(), Some(&*odf), "{excel}");
    }
}

#[test]
fn functions_that_mean_something_else() {
    for (odf, excel) in [
        ("FDIST(1;2;3)", "F.DIST(1,2,3,TRUE)"),
        ("CHISQDIST(1;2)", "CHISQ.DIST(1,2,TRUE)"),
        ("CHISQDIST(1;2;FALSE())", "CHISQ.DIST(1,2,FALSE())"),
        ("NORMDIST(1;2;3)", "NORMDIST(1,2,3,TRUE)"),
        ("CEILING([.A1];2)", "CEILING.MATH(A1,2)"),
        ("LOGNORMDIST(1;2;3;FALSE())", "LOGNORM.DIST(1,2,3,FALSE())"),
        ("SUM(FDIST(MAX(1;2);2;3);4)", "SUM(F.DIST(MAX(1,2),2,3,TRUE),4)"),
    ] {
        assert_eq!(to_excel(&format!("of:={odf}")).as_deref(), Some(excel), "{odf}");
    }
    assert_eq!(to_excel("of:=BETADIST(1;2;3;0;1;TRUE())"), None);
}

#[test]
fn areas_joined_in_an_argument_get_brackets() {
    assert_eq!(to_excel("of:=SUM([.A1]~[.B1];2)").as_deref(), Some("SUM((A1,B1),2)"));
    assert_eq!(to_excel("of:=[.A1]~[.B1]").as_deref(), Some("(A1,B1)"));
    assert_eq!(to_excel("of:=SUM(1+[.A1]~[.B1])"), None);
}

#[test]
fn other_ways_to_write_it() {
    assert_eq!(to_excel("oooc:=[.A1]").as_deref(), Some("A1"));
    assert_eq!(to_excel("=[.A1]").as_deref(), Some("A1"));
    assert_eq!(to_excel("of:==NOW()").as_deref(), Some("NOW()"));
    assert_eq!(to_excel("msoxl:=T[Total]").as_deref(), Some("T[Total]"));
    assert_eq!(to_excel("of:=[$#REF!.A1]").as_deref(), Some("#REF!"));
    assert_eq!(to_excel("of:=[$A1.B2]").as_deref(), Some("'A1'!B2"));
    assert_eq!(from_excel("TRUE").as_deref(), Some("of:=TRUE()"));
    assert_eq!(from_excel("SUM( A1 , B1 )").as_deref(), Some("of:=SUM( [.A1] ; [.B1] )"));
    assert_eq!(from_excel("(A1:B2) (B1)").as_deref(), Some("of:=([.A1:.B2])!([.B1])"));
}

#[test]
fn what_has_no_counterpart_is_not_guessed() {
    for odf in ["of:=['file:///x.ods'#$Tab.A1]", "of:=[.A1", "of:=SUM(1", "of:=1)", "of:=\"a", "of:=A1", "of:=", "A1", "of:=[.A]", "of:={1;[.A1]}", "of:=1;2", "of:=[.A1:.B]"] {
        assert_eq!(to_excel(odf), None, "{odf}");
    }
    for excel in ["Table1[Total]", "[1]Sheet1!A1", "'[x.xlsx]S'!A1", "A1#", "@A1", "SUM(1", "1)", "", "\"a", "{A1}", "Sheet1!NAME"] {
        assert_eq!(from_excel(excel), None, "{excel}");
    }
}

/// Any text ends without a panic.
#[test]
fn damaged_formulas_end() {
    let parts = ["[", "]", ".", "$", "A1", "'", "\"", ":", "#REF!", ";", ",", "(", ")", "{", "}", "|", "~", "!", " ", "ä", "SUM(", "1", "e", "+", "FDIST(", "#", "€"];
    let mut seed = 1u32;
    for _ in 0..200_000 {
        let mut text = String::from("of:=");
        for _ in 0..12 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            text.push_str(parts[(seed >> 16) as usize % parts.len()]);
        }
        to_excel(&text);
        from_excel(&text[4..]);
    }
}
