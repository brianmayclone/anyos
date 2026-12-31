// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Any HTML gives a sound document, and its text survives another copy.
//! `HTML_ROUNDS=1000000` tries more of it.

use libdocument::{Block, Document, Merge};
use libhtmldoc::{read, write};

const PIECES: &[&str] = &[
    "<p>", "</p>", "<div style='margin-left:9pt'>", "</div>", "<b>", "</b>", "<i>", "</i>", "<br>", " ", "\n", "a", "b c", "&nbsp;", "&amp;", "&#8232;", "\t", "ä",
    "<ul>", "</ul>", "<ol start=4>", "<ol type=i>", "</ol>", "<li>", "</li>", "<li style='list-style-type:none'>", "<table>", "<table border=1 width='100%'>", "</table>",
    "<tr>", "</tr>", "<td>", "</td>", "<th>", "<td rowspan=2>", "<td rowspan=0>", "<td colspan=3>", "<td colspan=99 rowspan=3>", "<thead>", "</thead>", "<tbody>",
    "<caption>", "<col width=30 span=2>", "<h1>", "</h1>", "<h4>", "<blockquote>", "</blockquote>", "<pre>", "</pre>", "<hr>", "<a href='https://a.b'>", "</a>", "<a href=x>",
    "<span style='white-space:pre-wrap'>", "<span style='display:none'>", "<span style='color:#fff;background:red;font-size:200%'>", "</span>", "<sup>", "</sup>",
    "<p style='mso-list:l0 level3 lfo1'>", "<span style='mso-list:Ignore'>", "<span style='mso-tab-count:2'>", "<br style='page-break-before:always'>", "<svg>", "</svg>",
    "<img src='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAGAAAAAwCAIAAAA='>", "<img src='data:;base64,iVBORw0KGgoAAAANSUhEUgAAAGAAAAAwCAIAAAA='>", "<img alt='x y'>",
    "<style>p,.a{margin:1em 2em;border:1px solid rgb(1, 2, 3)}td{padding:3px}</style>", "<p class=a>", "<!--", "-->", "<", ">", "</", "<a b=\"", "\"", "'", "<script>", "</script>",
    "<dl><dt>", "<dd>", "<center>", "<font size=7 color=blue face=Arial>", "<p style='line-height:0;text-indent:-9in;font-size:0'>", "<div style='line-height:1e9%;margin:-99999999in'>",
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

/// The text of sound blocks, with the shape of their tables.
fn text(document: &Document, blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => {
                assert!(p.is_sound());
                if let Some(Some(item)) = p.own.item {
                    let level = document.lists.level(item).unwrap();
                    *out += &format!("{}{:?} ", item.level, level.kind);
                }
                *out += p.text();
                out.push('\n');
            }
            Block::Table(t) => {
                assert!(!t.grid.is_empty() && t.grid.iter().all(|w| *w > 0));
                for (number, row) in t.rows.iter().enumerate() {
                    assert_eq!(row.cells.iter().map(|c| c.span as usize).sum::<usize>(), t.grid.len());
                    for (start, cell) in t.starts(number) {
                        assert!(!cell.blocks.is_empty() && cell.span > 0);
                        let next = t.starts(number + 1).any(|(at, c)| at == start && c.merge == Merge::Above && c.span == cell.span);
                        assert!(cell.merge != Merge::Below || next);
                        let above = number > 0 && t.starts(number - 1).any(|(at, c)| at == start && c.merge != Merge::None && c.span == cell.span);
                        assert!(cell.merge != Merge::Above || above);
                        *out += &format!("[{}{:?} ", cell.span, cell.merge);
                        text(document, &cell.blocks, out);
                    }
                    *out += "/\n";
                }
            }
            Block::Kept(_) => {}
        }
    }
}

fn wrong(pieces: &[&str]) -> Option<String> {
    let html = pieces.concat();
    let mut first = Document::new();
    let blocks = read(&html, &mut first).blocks;
    let mut before = String::new();
    text(&first, &blocks, &mut before);
    let written = write(&blocks, &first);
    let mut second = Document::new();
    let new = read(&written, &mut second).blocks;
    let mut after = String::new();
    text(&second, &new, &mut after);
    (before != after).then(|| format!("{before:?}\n{after:?}\n{written}"))
}

#[test]
fn random_html() {
    let rounds = std::env::var("HTML_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(20_000);
    let mut dice = Dice(0x5DEECE66D);
    for _ in 0..rounds {
        let mut pieces: Vec<&str> = (0..dice.roll(40)).map(|_| PIECES[dice.roll(PIECES.len())]).collect();
        if wrong(&pieces).is_none() {
            continue;
        }
        // The shortest input with the fault says most about it.
        let mut at = 0;
        while at < pieces.len() {
            let piece = pieces.remove(at);
            if wrong(&pieces).is_none() {
                pieces.insert(at, piece);
                at += 1;
            }
        }
        panic!("{}\n{}", pieces.concat(), wrong(&pieces).unwrap());
    }
}
