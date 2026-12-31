//! Damaged files: no panic, no endless work, and what comes out can be read.
//! `RTF_ROUNDS=1000000 cargo test --release --test damage` for a long run.
use librtf::*;

const SEEDS: &[&[u8]] = &[
    br"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fswiss Arial;}{\f1\fcharset2 Symbol;}}{\colortbl;\red1\green2\blue3;}{\stylesheet{\s0 N;}}{\*\listtable{\list{\listlevel\levelnfc0\levelstartat1{\leveltext\'02\'00.;}{\levelnumbers\'01;}\li720}\listid1}}{\*\listoverridetable{\listoverride\listid1\ls1}}\pard\ls1\ilvl0 a\par\trowd\trgaph70\clbrdrt\brdrs\cellx2000\cellx4000\pard\intbl a\cell b\cell\row\pard\u8364?\'fc\par}",
    br#"{\rtf1{\field{\*\fldinst{HYPERLINK "http://a" \\l "b"}}{\fldrslt{\ul x}}}{\pict\pngblip\picwgoal10 89504e470d0a1a0a00}{\super\chftn{\footnote x}}{\upr{a}{\*\ud{b}}}{\*\pn\pnlvlblt}{\object{\result{\pict\wmetafile8 0}}}\sect\sectd\cols2\page\chpgn{\header h}\itap2\nestcell{\*\nesttableprops\nestrow}\bin3 }{x\par}"#,
];
const PARTS: &[&[u8]] = &[
    b"{", b"}", b"\\", b"\\*", b"\\'", b"\\u-1", b"\\uc99999", b"\\bin99999999999", b"\\cell", b"\\row", b"\\trowd", b"\\cellx-5",
    b"\\par", b"\\ls99", b"\\ilvl-3", b"\\fs-9", b"\\li2147483647", b"\\pard", b"\\plain", b"\0", b"\xff", b"\\intbl", b"\\sect",
    b"{\\field", b"{\\pict", b"{\\*\\", b"\\f-1", b"\\cf-7", b"\\u55357?", b"\\upr", b"\\nestrow", b"\"", b"\\\\l", b"{\\fonttbl", b"{\\colortbl;;;",
];

struct Dice(u64);
impl Dice {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

fn check(data: &[u8]) {
    let Ok(document) = read(data) else { return };
    for paragraph in &document.paragraphs {
        if let Some(cell) = paragraph.cell {
            assert!(cell.column < document.rows[cell.row].cells.len());
        }
    }
    let file = write(&document);
    let second = read(&file).expect("own file");
    assert_eq!(document.paragraphs.len(), second.paragraphs.len(), "{}\n{}", String::from_utf8_lossy(data), String::from_utf8_lossy(&file));
    assert_eq!(document.rows.len(), second.rows.len());
}

#[test]
fn random_damage() {
    let rounds = std::env::var("RTF_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(20_000);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    for _ in 0..rounds {
        let mut data = SEEDS[dice.next(SEEDS.len())].to_vec();
        for _ in 0..=dice.next(6) {
            if data.is_empty() {
                break;
            }
            let at = dice.next(data.len());
            match dice.next(5) {
                0 => data[at] = dice.next(256) as u8,
                1 => data.truncate(at.max(6)),
                2 => {
                    let end = (at + dice.next(40)).min(data.len());
                    data.drain(at..end);
                }
                3 => {
                    let end = (at + dice.next(80)).min(data.len());
                    let part = data[at..end].to_vec();
                    let to = dice.next(data.len());
                    data.splice(to..to, part);
                }
                _ => {
                    data.splice(at..at, PARTS[dice.next(PARTS.len())].iter().copied());
                }
            }
        }
        let shown = data.clone();
        if let Err(panic) = std::panic::catch_unwind(move || check(&data)) {
            eprintln!("{}", shown.escape_ascii());
            std::panic::resume_unwind(panic);
        }
    }
}

#[test]
fn every_beginning_of_a_file() {
    for seed in SEEDS {
        for end in 0..seed.len() {
            check(&seed[..end]);
        }
    }
}

#[test]
fn files_made_to_stop_a_program() {
    let start = std::time::Instant::now();
    let many = |part: &str, count: usize| format!("{{\\rtf1 {}", part.repeat(count)).into_bytes();
    for file in [
        many("{", 1_000_000),
        many("{\\field", 1_900),
        many("{\\*\\x", 1_900),
        many("{\\field{\\*\\fldinst HYPERLINK \"a\"}{\\fldrslt ", 900),
        many("{}", 3_000_000),
        many("\\par", 1_000_000),
        many("\\tx1", 1_000_000),
        many("\\b a\\b0 a", 300_000),
        many("\\cell", 500_000),
        many("\\trowd\\cellx1\\cell\\row", 150_000),
        many("{\\f1;", 1_900),
        many("\\lang1\\expnd5\\lang2\\expnd6", 200_000),
    ] {
        if let Ok(document) = read(&file) {
            write(&document);
        }
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
