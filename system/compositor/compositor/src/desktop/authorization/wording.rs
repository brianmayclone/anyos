//! One sentence for people. Names in it can come from somebody who wants to
//! deceive, so they stand in quotes and cannot end them.
use super::visible_text::visible;
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::either as tr;

/// The first word of a command and the rest, as the kernel reads them.
pub(crate) fn program(line: &str) -> (&str, &str) {
    match line.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        Some((path, rest)) => (path, rest.trim_start()),
        None => line.split_once(' ').unwrap_or((line, "")),
    }
}

pub(crate) fn file_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("")
}

/// What a Windows program is about: the name to show, and whether it only
/// removes a program. Windows starts packages and batch files with programs of
/// its own. Then the file that the command names says more than `msiexec.exe`,
/// but only if there is no doubt which one it is.
pub(crate) fn windows<'a>(program: &'a str, args: &'a str) -> (&'a str, bool) {
    let name = file_name(program);
    let folder = program[..program.len() - name.len()].to_ascii_lowercase();
    if !matches!(folder.as_str(), "c:\\windows\\system32\\" | "c:\\windows\\syswow64\\") {
        return (name, false);
    }
    match name.to_ascii_lowercase().as_str() {
        "msiexec.exe" => package(args),
        "cmd.exe" => batch(args).map(|file| (file, false)),
        _ => None,
    }.unwrap_or((name, false))
}

fn ends(name: &str, endings: &[&str]) -> bool {
    let lower = name.to_ascii_lowercase();
    endings.iter().any(|end| lower.len() > end.len() && lower.ends_with(end))
}

/// `/i "C:\folder\name.msi" /qb` or `/x {number}`. Anything else that could
/// bring another file along is a doubt.
fn package(args: &str) -> Option<(&str, bool)> {
    // Other readers of the line end a word at a tab as well.
    let odd = |c: char| c != ' ' && (c.is_whitespace() || c.is_control());
    if args.contains("\\\"") || args.contains("\"\"") || args.contains(odd) {
        return None;
    }
    let mut inside = false;
    let mut words = args.split(|c: char| {
        inside ^= c == '"';
        !inside && c == ' '
    }).filter(|word| !word.is_empty());
    let mut found = None;
    while let Some(word) = words.next() {
        let lower = word.to_ascii_lowercase().replacen('-', "/", usize::from(word.starts_with('-')));
        match lower.as_str() {
            "/i" | "/package" | "/x" | "/uninstall" if found.is_none() => {
                let removes = matches!(lower.as_str(), "/x" | "/uninstall");
                let target = words.next()?.trim_matches('"');
                let number = target.len() == 38 && target.starts_with('{') && target.ends_with('}');
                if target.contains('"') || !(ends(file_name(target), &[".msi"]) || removes && number) {
                    return None;
                }
                found = Some((file_name(target), removes));
            }
            "/quiet" | "/passive" | "/norestart" | "/promptrestart" => {}
            "/q" | "/qn" | "/qb" | "/qb!" | "/qb-" | "/qr" | "/qf" | "/qf+" => {}
            // A property. Two of them name more files.
            _ if !lower.starts_with(['/', '"']) && lower.split_once('=')
                .is_some_and(|(name, _)| !matches!(name, "patch" | "transforms")) => {}
            _ => return None,
        }
    }
    found
}

/// `/c ""C:\folder\name.bat" words"`
fn batch(args: &str) -> Option<&str> {
    let (file, rest) = args.strip_prefix("/c \"\"").filter(|args| !args.contains(char::is_control))?.split_once('"')?;
    let name = file_name(file);
    (ends(name, &[".bat", ".cmd"]) && !rest.contains(['&', '|', '<', '>'])).then_some(name)
}

/// The sentence names the item. Show its parent even with the details closed.
/// A trailing slash denotes a whole folder, already named in the sentence.
pub(crate) fn destination(place: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let Some((parent, name)) = place.rsplit_once('/') else { return Vec::new() };
    if name.is_empty() || parent.is_empty() {
        return Vec::new();
    }
    let label = format!("{} {{}}", tr("Location:", "Ort:"));
    sentence(&label, parent, 2, fits)
}

/// A name with at most `keep` characters. The middle goes, the ending stays.
fn shorter(name: &[char], keep: usize) -> String {
    if name.len() <= keep {
        return name.iter().collect();
    }
    let ending = name.iter().rposition(|&c| c == '.').map_or(0, |at| name.len() - at);
    let tail = if ending <= 9 { ending.max(keep / 3) } else { keep / 3 }.min(keep);
    name[..keep - tail].iter().chain(&['…']).chain(&name[name.len() - tail..]).collect()
}

/// `whole` between words, if every word fits.
pub(crate) fn words(whole: &str, fits: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for word in whole.split(' ') {
        if let Some(last) = lines.last_mut() {
            let longer = format!("{last} {word}");
            if fits(&longer) {
                *last = longer;
                continue;
            }
        }
        if !fits(word) {
            return None;
        }
        lines.push(word.into());
    }
    Some(lines)
}

pub(crate) fn quoted(name: &str) -> String {
    tr("“{}”", "„{}“").replace("{}", name)
}

/// `text` with the name in place of `{}`, in at most `most` lines. Only the
/// name gets shorter for that, never the sentence.
pub(crate) fn sentence(text: &str, name: &str, most: usize, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let name = if name.trim().is_empty() { "?" } else { name };
    let name: Vec<char> = visible(name).chars()
        .map(|c| if matches!(c, '"' | '“' | '”' | '„' | '‟' | '«' | '»' | '″') { '\'' } else { c }).collect();
    let mut keep = name.len();
    loop {
        let whole = text.replacen("{}", &quoted(&shorter(&name, keep)), 1);
        match words(&whole, &fits) {
            Some(lines) if lines.len() <= most || keep <= 12 => return lines,
            _ if keep <= 12 => return super::visible_text::wrap(&whole, &fits),
            _ => keep -= 1,
        }
    }
}
