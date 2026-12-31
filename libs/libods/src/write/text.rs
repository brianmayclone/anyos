//! The text of a cell as paragraphs.
use alloc::string::ToString;
use libopc::xml::Writer;

/// Writes the text. `runs` say from which byte on which style counts.
pub fn paragraphs(out: &mut Writer, text: &str, runs: &[(u32, usize)], link: Option<&str>) {
    let mut at = 0;
    // `\r` alone ends a line as well, before `\n` it is a part of it.
    let ends = |(place, letter): &(usize, u8)| *letter == b'\n' || (*letter == b'\r' && text.as_bytes().get(place + 1) != Some(&b'\n'));
    let ends = text.bytes().enumerate().filter(ends).map(|(place, _)| place);
    for line in ends.chain([text.len()]) {
        let line = &text[at..line];
        out.start("text:p");
        let end = at + line.len();
        let mut from = at;
        while from < end || (from == at && at == end) {
            let run = runs.iter().rfind(|(start, _)| *start as usize <= from);
            let next = runs.iter().map(|(start, _)| *start as usize).find(|start| *start > from).unwrap_or(end).min(end);
            let part = text.get(from..next).unwrap_or("");
            if let Some((_, style)) = run {
                out.start("text:span");
                out.attr("text:style-name", &alloc::format!("T{style}"));
            }
            letters(out, part, from == at, link);
            if run.is_some() {
                out.end();
            }
            if next == from {
                break;
            }
            from = next;
        }
        out.end();
        at = end + 1;
    }
}

/// Several spaces in a row would count as one, and one at the start as none.
fn letters(out: &mut Writer, text: &str, starts: bool, link: Option<&str>) {
    // LibreOffice loses elements inside of a link, so each piece of plain text is one.
    let plain = |out: &mut Writer, text: &str| {
        if let Some(link) = link {
            out.start("text:a");
            out.attr("xlink:href", link);
            out.attr("xlink:type", "simple");
        }
        out.text(text);
        if link.is_some() {
            out.end();
        }
    };
    if text.is_empty() && link.is_some() {
        plain(out, "");
    }
    let special = |c: char| matches!(c, '\t' | '\r');
    let mut rest = text;
    let mut starts = starts;
    while let Some(first) = rest.chars().next() {
        if special(first) {
            if first == '\t' {
                out.empty("text:tab", &[]);
                starts = true;
            }
            rest = &rest[1..];
            continue;
        }
        let spaces = rest.bytes().take_while(|b| *b == b' ').count();
        let after = &rest[spaces..];
        // A single space between words is written as one.
        if spaces > 1 || (spaces == 1 && (starts || after.is_empty() || after.starts_with(special))) {
            out.start("text:s");
            if spaces > 1 {
                out.attr("text:c", &spaces.to_string());
            }
            out.end();
            rest = after;
            starts = false;
            continue;
        }
        // Up to the next space that needs an element
        let mut end = rest.find(special).unwrap_or(rest.len());
        end = rest[..end].find("  ").unwrap_or(end);
        if rest[..end].ends_with(' ') {
            end -= 1;
        }
        plain(out, &rest[..end]);
        rest = &rest[end..];
        starts = false;
    }
}
