// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Broken files must neither panic nor make a document that is not sound.
//! `RTF_ROUNDS=1000000` tries more of them.

use libdocument::{Block, Document};
use librtfdoc::{losses, read, write};

const PIECES: &[&str] = &[
    "{", "}", "{\\*", "\\par ", "\\pard", "\\plain", "\\sect", "\\sectd", "\\cols2", "\\sbknone", "\\trowd", "\\cellx1000", "\\cellx500", "\\cellx-9",
    "\\cell ", "\\row ", "\\intbl", "\\clvmgf", "\\clvmrg", "\\clmgf", "\\clmrg", "\\trleft99999", "\\trleft-300", "\\ls1", "\\ls0", "\\ilvl9", "\\s1", "\\s0", "\\cs2",
    "\\fs0", "\\f1", "\\cf1", "\\b", "\\b0", "\\u8364?", "\\u-10179?", "\\'e4", "text", "\\line ", "\\page ", "\\column ", "{\\footnote ", "{\\footnote\\ftnalt ",
    "{\\header ", "{\\footerf ", "{\\field{\\*\\fldinst PAGE}{\\fldrslt 1}}", "{\\field{\\*\\fldinst HYPERLINK \"x\"}{\\fldrslt y\\par}}", "{\\*\\bkmkstart a}",
    "{\\*\\bkmkend a}", "{\\stylesheet{\\s0 Normal;}{\\s1\\sbasedon1 a;}{\\s2\\sbasedon3 b;}{\\s3\\sbasedon2 c;}{\\*\\cs2 d;}}", "{\\*\\generator LibreOffice}",
    "{\\fonttbl{\\f1 A;}}", "{\\colortbl;\\red1\\green2\\blue3;}", "{\\*\\listtable{\\list{\\listlevel\\levelnfc0{\\leveltext\\'02\\'00.;}}\\listid1}}",
    "{\\*\\listoverridetable{\\listoverride\\listid1\\ls1}}", "{\\pict\\pngblip 89504e470d0a1a0a}", "{\\shp{\\*\\shpinst{\\sp{\\sn shapeType}{\\sv 75}}{\\sp{\\sn pib}{\\sv {\\pict\\pngblip 89504e470d0a1a0a}}}}}",
    "{\\*\\annotation x}", "\\chatn", "\\chftn", "\\brdrt\\brdrs\\brdrw10", "\\clbrdrl\\brdrdb", "\\tx99999", "\\sl-2147483648", "\\li2147483647", "\\nestcell", "\\nestrow", "\\itap3", "\\paperw0", "\\bin3 abc",
    "{\\info{\\title a}{\\creatim\\yr2026}}", "{\\*\\pn\\pnlvlblt}", "\\outlinelevel12", "\\pgnstarts-5\\pgnrestart", "\\facingp", "\\titlepg",
];

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

fn check(blocks: &[Block]) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => assert!(p.is_sound()),
            Block::Table(t) => {
                assert!(!t.grid.is_empty() && t.grid.iter().all(|w| *w > 0));
                for (n, row) in t.rows.iter().enumerate() {
                    assert!(!row.cells.is_empty());
                    let end = t.starts(n).last().map_or(0, |(at, c)| at + c.span as usize);
                    assert!(end <= t.grid.len(), "{end} {}", t.grid.len());
                    row.cells.iter().for_each(|c| check(&c.blocks));
                }
            }
            Block::Kept(_) => {}
        }
    }
}

fn whole(document: &Document) {
    check(&document.body);
    document.stories.iter().for_each(|s| check(&s.blocks));
}

fn text(document: &Document) -> String {
    String::from_utf8(librtfdoc::plain::write(document, None)).unwrap()
}

#[test]
fn random_files() {
    let rounds = std::env::var("RTF_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(20_000);
    let mut dice = Dice(0x5DEECE66D);
    for _ in 0..rounds {
        let mut pieces: Vec<Vec<u8>> = (0..dice.roll(60)).map(|_| PIECES[dice.roll(PIECES.len())].into()).collect();
        if let Some(broken) = pieces.first_mut().filter(|_| dice.roll(3) == 0) {
            let at = dice.roll(broken.len());
            broken[at] = dice.roll(256) as u8;
        }
        if wrong(&pieces).is_none() {
            continue;
        }
        // The shortest file with the fault says most about it.
        let mut at = 0;
        while at < pieces.len() {
            let piece = pieces.remove(at);
            if wrong(&pieces).is_none() {
                pieces.insert(at, piece);
                at += 1;
            }
        }
        panic!("{}\n{}", String::from_utf8_lossy(&pieces.concat()), wrong(&pieces).unwrap());
    }
}

/// What saving changes. Unsound documents panic.
fn wrong(pieces: &[Vec<u8>]) -> Option<String> {
    let bytes = [b"{\\rtf1\\ansi", pieces.concat().as_slice()].concat();
    let (first, origin) = read(&bytes).ok()?;
    whole(&first);
    losses(&first);
    let file = write(&first, Some(&origin));
    let Ok((second, _)) = read(&file) else { return Some("cannot be read again".into()) };
    whole(&second);
    let (a, b) = (text(&first), text(&second));
    (a != b).then(|| format!("{a:?}\n{b:?}\n{}", String::from_utf8_lossy(&file)))
}

#[test]
fn many_notes_with_large_tables_end() {
    let mut source = String::from("{\\rtf1{\\colortbl;");
    source += &"\\red1\\green2\\blue3;".repeat(60_000);
    source += "}\\pard ";
    source += &"{\\footnote a}".repeat(100_000);
    source += "}";
    let start = std::time::Instant::now();
    let (document, _) = read(source.as_bytes()).unwrap();
    whole(&document);
    assert!(start.elapsed().as_secs() < 30);
}
