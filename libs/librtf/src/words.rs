// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The control words that are kept without being understood, and the characters
//! that have a word of their own.

/// Words of characters that are written back with the run.
pub fn keeps_character(word: &str) -> bool {
    matches!(
        word,
        "lang" | "langfe" | "langnp" | "langfenp" | "noproof" | "caps" | "scaps" | "outl" | "shad" | "embo"
            | "impr" | "v" | "webhidden" | "expnd" | "expndtw" | "kerning" | "charscalex" | "up" | "dn" | "cs"
            | "revised" | "deleted" | "revauth" | "revdttm" | "revauthdel" | "revdttmdel" | "ulc" | "chbrdr"
            | "chshdng" | "chcfpat" | "uldb" | "uld" | "uldash" | "uldashd" | "uldashdd" | "ulth" | "ulw"
            | "ulwave" | "ulthd" | "ulthdash" | "ulhwave" | "ululdbwave" | "ulldash" | "striked"
    )
}

/// Kinds of underlining. Only one of them can be on.
pub fn underlines(word: &str) -> bool {
    word.starts_with("ul") && word != "ulc" && word != "ulnone"
}

/// Words of paragraphs that are written back with the paragraph.
pub fn keeps_paragraph(word: &str) -> bool {
    matches!(
        word,
        "s" | "keep" | "keepn" | "widctlpar" | "nowidctlpar" | "hyphpar" | "pagebb" | "outlinelevel" | "tx" | "tb"
            | "tqr" | "tqc" | "tqdec" | "tldot" | "tlmdot" | "tlhyph" | "tlul" | "tlth" | "tleq" | "sbauto"
            | "saauto" | "contextualspace" | "noline" | "sbys" | "rtlpar" | "shading" | "cfpat" | "cbpat"
            | "brdrt" | "brdrb" | "brdrl" | "brdrr" | "brdrbtw" | "brdrbar" | "box" | "absw" | "absh" | "posx"
            | "posy" | "phmrg" | "phpg" | "phcol" | "pvmrg" | "pvpg" | "pvpara" | "posxc" | "posxr" | "posyt"
            | "dxfrtext" | "dfrmtxtx" | "dfrmtxty" | "dropcapli" | "dropcapt" | "nowrap" | "wrapdefault"
    ) || word.starts_with("bg")
}

/// Words that come several times in one paragraph and depend on their order.
pub fn repeats(word: &str) -> bool {
    word.starts_with('t') || borders(word)
}

pub fn borders(word: &str) -> bool {
    word.starts_with("brdr") || word == "brsp" || word == "box"
}

/// Words that describe a row of a table, or one of its cells.
pub fn keeps_row(word: &str) -> bool {
    word.starts_with("tr") || word.starts_with("tbl") || word.starts_with("irow") || word.starts_with("tab")
        || word == "rtlrow" || word == "ltrrow" || word == "lastrow" || word == "taprtl"
}

pub fn keeps_cell(word: &str) -> bool {
    word.starts_with("cl")
}

/// Words of a section that change how its pages look.
pub fn changes_section(word: &str) -> bool {
    matches!(
        word,
        "cols" | "colsx" | "colno" | "colw" | "colsr" | "linebetcol" | "pgwsxn" | "pghsxn" | "marglsxn"
            | "margrsxn" | "margtsxn" | "margbsxn" | "guttersxn" | "lndscpsxn" | "headery" | "footery"
            | "pgncont" | "pgnrestart" | "pgnstarts" | "pgndec" | "pgnucrm" | "pgnlcrm" | "titlepg"
    )
}

/// The same for programs that know sections.
pub fn describes_section(word: &str) -> bool {
    changes_section(word) || word.starts_with("sbk") || word.starts_with("pgn") || word.starts_with("vertal")
}

/// The character that a word stands for.
pub fn character(word: &str) -> Option<char> {
    Some(match word {
        "tab" => '\t',
        "line" => crate::model::LINE_BREAK,
        "emdash" => '\u{2014}',
        "endash" => '\u{2013}',
        "emspace" => '\u{2003}',
        "enspace" => '\u{2002}',
        "qmspace" => '\u{2005}',
        "bullet" => '\u{2022}',
        "lquote" => '\u{2018}',
        "rquote" => '\u{2019}',
        "ldblquote" => '\u{201c}',
        "rdblquote" => '\u{201d}',
        "zwj" => '\u{200d}',
        "zwnj" => '\u{200c}',
        "zwbo" => '\u{200b}',
        "zwnbo" => '\u{2060}',
        "ltrmark" => '\u{200e}',
        "rtlmark" => '\u{200f}',
        _ => return None,
    })
}

/// Short words that stand for text which a program works out itself.
pub fn computed(word: &str) -> bool {
    matches!(word, "chdate" | "chdpl" | "chdpa" | "chtime" | "chpgn" | "sectnum")
}

/// Groups in the text without anything to see or to miss.
pub fn idle_group(word: &str) -> bool {
    matches!(
        word,
        "generator" | "listtext" | "pntext" | "nonshppict" | "nonesttables" | "fldinst" | "atrfstart" | "atrfend"
            | "atnref" | "datafield" | "picprop" | "blipuid" | "rsidtbl" | "pnseclvl" | "ftnsep" | "ftnsepc"
            | "ftncn" | "aftnsep" | "aftnsepc" | "aftncn" | "pgdsctbl" | "xmlnstbl" | "themedata"
            | "colorschememapping" | "latentstyles" | "datastore" | "defchp" | "defpap" | "falt" | "panose"
            | "wgrffmtfilter" | "expandedcolortbl" | "cocoatextscaling" | "listpicture" | "NeXTGraphic"
            | "macattach" | "docvar" | "oldcprops" | "oldpprops" | "oldtprops" | "oldsprops" | "updnprop" | "pgdscno" | "tblstart"
    )
}
