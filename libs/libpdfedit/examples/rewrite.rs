//! Changes lines of a file one after another and says how it went:
//! `rewrite FILE OUT [PAGES]`. Each line loses its first letter and repeats its last word.
use libpdfedit::Editor;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut e = Editor::new(libpdf::Document::open(std::fs::read(&args[1]).unwrap()).unwrap());
    let pages = args.get(3).map_or(3, |n| n.parse().unwrap()).min(e.document().pages().len());
    let (mut done, mut closed, mut lacking, mut failed) = (0, 0, 0, 0);
    for page in 0..pages {
        let mut at = 0;
        loop {
            let d = e.document().show(page);
            if at >= d.letters.len() {
                break;
            }
            let Some(line) = e.line_at(&d, at) else {
                closed += 1;
                at += 1;
                continue;
            };
            let old = d.letters.len();
            let word = line.text.split(' ').next_back().unwrap_or("");
            let text = format!("{} {word}", line.text.chars().skip(1).collect::<String>());
            at = line.letters.end;
            if e.lacking(page, &d, &line, &text).is_some() {
                lacking += 1;
            } else if e.rewrite(page, &d, &line, &text, false) {
                done += 1;
                let now = e.document().show(page);
                at = (at + now.letters.len()).saturating_sub(old).max(line.letters.start + 1);
                let read = e.line_at(&now, line.letters.start).map(|l| l.text).unwrap_or_default();
                if read.trim() != text.trim() {
                    println!("page {page}: {:?} became {read:?} instead of {text:?}", line.text);
                }
            } else {
                failed += 1;
                println!("page {page}: not changed {:?}", line.text);
            }
        }
    }
    println!("{}: {done} lines changed, {closed} letters without a line, {lacking} lines lack a letter, {failed} failed", args[1]);
    std::fs::write(&args[2], e.save().unwrap()).unwrap();
}
