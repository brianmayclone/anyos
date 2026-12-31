//! Freedesktop metadata shared by publication and activation. LXE currently
//! transports arguments as whitespace-delimited text. Reject entries whose
//! argument boundaries would change instead of evaluating them in a shell.
use alloc::{format, string::String, vec::Vec};

pub(crate) struct Entry {
    pub name: String,
    pub icon: String,
    pub argv: Vec<String>,
    /// The program needs a terminal window.
    pub terminal: bool,
    /// The kinds of addresses it opens, such as `https`.
    pub schemes: Vec<String>,
    /// The MIME types of the files it opens.
    pub types: Vec<String>,
    /// Where a file belongs in `argv`, and the text before it, such as `--file=`.
    pub document: Option<(usize, String)>,
}

/// A display name may contain colons, which exFAT forbids in a filename.
pub(crate) fn bundle_stem(name: &str) -> String {
    name.replace(':', "-")
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() <= 160 && id.ends_with(".desktop") && leaf(id)
}

pub(crate) fn leaf(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
}

pub(crate) fn valid_path(path: &str) -> bool {
    path.strip_prefix('/')
        .is_some_and(|p| p.split('/').all(leaf))
}

fn words(exec: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    for ch in exec.chars().chain(core::iter::once(' ')) {
        match ch {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            ' ' | '\t' if !quoted => {
                if started {
                    if word.is_empty() {
                        return None;
                    }
                    args.push(core::mem::take(&mut word));
                    started = false;
                }
            }
            c if c.is_whitespace() || c.is_control() || "\\'\x60$<>|&;".contains(c) => return None,
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    (!quoted).then_some(args)
}

/// The command in `sh -c "program >/dev/null 2>&1"`, as Battle for Wesnoth
/// has it. Such an entry needs no shell, it only discards the messages.
fn plain_command(exec: &str) -> &str {
    ["sh -c \"", "/bin/sh -c \""]
        .iter()
        .find_map(|shell| exec.strip_prefix(shell)?.strip_suffix('"'))
        .map(|command| {
            let command = command.trim_end();
            let command = command.strip_suffix("2>&1").unwrap_or(command).trim_end();
            command.strip_suffix(">/dev/null").unwrap_or(command).trim_end()
        })
        .unwrap_or(exec)
}

/// Folders, media in a drive and files of unknown kind belong to no program.
fn names_files(kind: &str) -> bool {
    libopen::types::is_mime(kind)
        && kind != "application/octet-stream"
        && !["x-scheme-handler/", "x-content/", "inode/"].iter().any(|other| kind.starts_with(other))
}

pub(crate) fn parse(
    text: &str,
    id: &str,
    resolve: impl Fn(&str) -> Option<String>,
) -> Option<Entry> {
    if !valid_id(id) {
        return None;
    }
    let mut inside = false;
    let mut terminal = false;
    let (mut schemes, mut types) = (Vec::new(), Vec::new());
    let (mut name, mut icon, mut exec, mut kind) = ("", "", "", "");
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            if inside {
                break;
            }
            inside = line == "[Desktop Entry]";
            continue;
        }
        if !inside || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let v = val.trim();
        match key.trim() {
            "Name" => name = v,
            "Icon" if leaf(v) || valid_path(v) => icon = v,
            "Type" => kind = v,
            "Exec" => exec = v,
            "MimeType" => {
                let named = v.split(';').filter_map(|kind| kind.trim().strip_prefix("x-scheme-handler/"));
                schemes = named.filter(|scheme| leaf(scheme)).take(32).map(str::to_ascii_lowercase).collect();
                let files = v.split(';').map(|kind| kind.trim().to_ascii_lowercase());
                types = files.filter(|kind| names_files(kind)).collect();
            }
            "Hidden" | "NoDisplay" if v.eq_ignore_ascii_case("true") || v == "1" => return None,
            "Terminal" => terminal = v.eq_ignore_ascii_case("true") || v == "1",
            "OnlyShowIn" if !v.split(';').any(|s| s.eq_ignore_ascii_case("anyOS")) => return None,
            "NotShowIn" if v.split(';').any(|s| s.eq_ignore_ascii_case("anyOS")) => return None,
            "TryExec" if !v.is_empty() => {
                resolve(v)?;
            }
            _ => {}
        }
    }
    if kind != "Application"
        || name.is_empty()
        || name.starts_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || "/\\*?\"<>|".contains(c))
    {
        return None;
    }
    let mut argv = words(plain_command(exec))?;
    let executable = resolve(argv.first()?)?;
    argv[0] = executable;
    // env KEY=value program ... is common in toolkit launchers. Resolve both
    // executables within the guest. The entire chain runs after lxe-user.
    let mut program = 0;
    if argv[0].ends_with("/env") {
        program = 1;
        while argv
            .get(program)
            .is_some_and(|s| s.contains('=') && !s.starts_with('-') && !s.contains('%'))
        {
            program += 1;
        }
        argv[program] = resolve(argv.get(program)?)?;
    }
    let mut result = argv[..=program].to_vec();
    let mut document = None;
    for arg in &argv[program + 1..] {
        let value = match arg.as_str() {
            "%f" | "%F" | "%u" | "%U" => {
                document.get_or_insert((result.len(), String::new()));
                continue;
            }
            "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => continue,
            // An option for the document, as --startup-script=%f of Stellarium.
            _ if arg.starts_with('-')
                && arg.split_once('=').is_some_and(|(_, value)| {
                    matches!(value, "%f" | "%F" | "%u" | "%U")
                }) =>
            {
                document.get_or_insert((result.len(), arg[..arg.len() - 2].into()));
                continue;
            }
            "%i" if icon.is_empty() => continue,
            "%i" => {
                result.push("--icon".into());
                icon.into()
            }
            "%c" if !name.contains(char::is_whitespace) => name.into(),
            "%k" => format!("/usr/share/applications/{}", id),
            _ if !arg.replace("%%", "").contains('%') => arg.replace("%%", "%"),
            _ => return None,
        };
        result.push(value);
    }
    Some(Entry {
        name: name.into(),
        icon: icon.into(),
        argv: result,
        terminal,
        schemes,
        types: if document.is_some() { types } else { Vec::new() },
        document,
    })
}

/// Embed the original PNG in an ICO directory entry for the native icon loader.
pub(crate) fn png_icon(png: &[u8]) -> Option<Vec<u8>> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return None;
    }
    let width = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    if width == 0 || width > 256 || height != width {
        return None;
    }
    let mut ico = alloc::vec![
        0,
        0,
        1,
        0,
        1,
        0,
        width as u8,
        height as u8,
        0,
        0,
        1,
        0,
        32,
        0
    ];
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(png);
    Some(ico)
}

/// 32-bit DIB in ICO. Store scan lines bottom-up, followed by the AND mask.
pub(crate) fn argb_icon(pixels: &[u32], size: u32) -> Option<Vec<u8>> {
    if !(1..=256).contains(&size)
        || pixels.len() != (size * size) as usize
        || pixels.iter().all(|p| p >> 24 == 0)
    {
        return None;
    }
    let stride = size.div_ceil(32) * 4;
    let bytes = 40 + size * (size * 4 + stride);
    let mut ico = alloc::vec![0, 0, 1, 0, 1, 0, size as u8, size as u8, 0, 0, 1, 0, 32, 0];
    for field in [
        bytes,
        22,
        40,
        size,
        size * 2,
        1 | (32 << 16),
        0,
        size * size * 4,
        0,
        0,
        0,
        0,
    ] {
        ico.extend_from_slice(&field.to_le_bytes());
    }
    for row in pixels.chunks_exact(size as usize).rev() {
        for pixel in row {
            ico.extend_from_slice(&pixel.to_le_bytes());
        }
    }
    let start = ico.len();
    ico.resize(start + (stride * size) as usize, 0);
    for (y, row) in pixels.chunks_exact(size as usize).rev().enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            if pixel >> 24 == 0 {
                ico[start + y * stride as usize + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    Some(ico)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(lines: &str) -> Option<Entry> {
        parse(
            &format!("[Desktop Entry]\nType=Application\nName=Editor\nIcon=test\n{lines}"),
            "test.desktop",
            |cmd| matches!(cmd, "editor" | "env").then(|| format!("/usr/bin/{cmd}")),
        )
    }

    #[test]
    fn schemes_of_addresses() {
        let e = entry("Exec=editor %u\nMimeType=text/html;x-scheme-handler/http;x-scheme-handler/HTTPS; x-scheme-handler/a b;");
        assert_eq!(e.unwrap().schemes, ["http", "https"]);
        assert!(entry("Exec=editor").unwrap().schemes.is_empty());
    }

    #[test]
    fn files() {
        let kinds = "MimeType=text/html;x-scheme-handler/http;Image/PNG;inode/directory;application/octet-stream;a b/c;";
        let e = entry(&format!("Exec=editor --new %U --end\n{kinds}")).unwrap();
        assert_eq!(e.types, ["text/html", "image/png"]);
        assert_eq!(e.document, Some((2, String::new())));
        let e = entry(&format!("Exec=editor --file=%f\n{kinds}")).unwrap();
        assert_eq!(e.document, Some((1, "--file=".into())));
        // It has no place for a file.
        let e = entry(&format!("Exec=editor\n{kinds}")).unwrap();
        assert!(e.types.is_empty() && e.document.is_none());
    }

    #[test]
    fn primary_action_and_fields() {
        let e = entry(
            "Exec=\"editor\" %F --zoom=100%% %i %c %k\n[Desktop Action Help]\nExec=help\nName=Help",
        )
        .unwrap();
        assert_eq!(e.name, "Editor");
        assert_eq!(e.icon, "test");
        assert_eq!(
            e.argv,
            [
                "/usr/bin/editor",
                "--zoom=100%",
                "--icon",
                "test",
                "Editor",
                "/usr/share/applications/test.desktop"
            ]
        );
        assert_eq!(
            entry("Exec=env GDK_BACKEND=x11 editor %U").unwrap().argv,
            ["/usr/bin/env", "GDK_BACKEND=x11", "/usr/bin/editor"]
        );
    }

    #[test]
    fn option_for_a_document_is_left_out() {
        let exec = |line: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName=Sky\nExec={line}\n");
            parse(&text, "sky.desktop", |s| Some(format!("/usr/bin/{s}"))).map(|entry| entry.argv)
        };
        let plain = alloc::vec![String::from("/usr/bin/sky"), "--full".into()];
        for field in ["%f", "%F", "%u", "%U"] {
            assert_eq!(exec(&format!("sky --startup-script={field} --full")), Some(plain.clone()));
        }
        assert_eq!(exec("sky --size=%x"), None);
        assert_eq!(exec("sky --file=a%f"), None);
    }

    #[test]
    fn shell_that_only_discards_messages() {
        for line in [
            "sh -c \"editor --new >/dev/null 2>&1\"",
            "/bin/sh -c \"editor --new\"",
        ] {
            assert_eq!(
                entry(&format!("Exec={line}")).unwrap().argv,
                ["/usr/bin/editor", "--new"]
            );
        }
        for line in ["sh -c \"editor; echo\"", "sh -c \"editor > file\"", "sh -c \"\"", "sh -c \"editor $HOME\""] {
            assert!(entry(&format!("Exec={line}")).is_none(), "{line}");
        }
    }

    #[test]
    fn terminal_programs_are_marked() {
        assert!(entry("Exec=editor\nTerminal=true").unwrap().terminal);
        assert!(!entry("Exec=editor\nTerminal=false").unwrap().terminal);
    }

    #[test]
    fn colons_belong_to_titles_only() {
        let app = entry("Name=Editor::IDE\nExec=editor %F").unwrap();
        assert_eq!(app.name, "Editor::IDE");
        assert_eq!(bundle_stem(&app.name), "Editor--IDE");
        assert_eq!(app.argv[0], "/usr/bin/editor");
        assert!(!valid_id("editor:ide.desktop"));
        for bad in ["../Editor", "a/b:c", "a\\b:c", "a:b?", ".:hidden", "a:b\tbad"] {
            assert!(entry(&format!("Exec=editor\nName={bad}")).is_none());
        }
    }

    #[test]
    fn skip_helpers_and_invalid_commands() {
        for line in [
            "Hidden=true",
            "NoDisplay=true",
            "TryExec=missing",
            "OnlyShowIn=GNOME;",
            "NotShowIn=anyOS;",
            "Type=Link",
            "Name=../bad",
            "Exec=editor %x",
            "Exec=editor \"two words\"",
            "Exec=editor; echo",
            "Exec=env X=y missing",
        ] {
            assert!(entry(&format!("Exec=editor\n{line}")).is_none(), "{line}");
        }
        assert!(!valid_id("../foo.desktop"));
        assert!(!valid_path("/usr/bin/../../bad"));
        assert!(valid_path("/usr/bin/gimp-2.10"));
    }

    #[test]
    fn ico_offset_and_dimensions() {
        let dib = argb_icon(&[0, 0, 0xffaabbcc, 0], 2).unwrap();
        assert_eq!(&dib[62..66], &[0xcc, 0xbb, 0xaa, 0xff]);
        assert_eq!(&dib[78..], &[0x40, 0, 0, 0, 0xc0, 0, 0, 0]);
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x80\0\0\0\x80";
        let ico = png_icon(png).unwrap();
        assert_eq!(&ico[6..8], &[128, 128]);
        assert_eq!(&ico[22..], png);
        assert!(png_icon(&png[..19]).is_none());
    }
}
