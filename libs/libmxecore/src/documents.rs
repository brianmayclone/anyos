//! The documents that a program opens, as the line `opens=` in `Info.conf`
//! names them: endings, MIME types and `/` after the ending of a folder.
//!
//! A program names its documents by ending, by MIME type or by a uniform type
//! identifier. It explains its own identifiers itself, `KNOWN` has the public ones.
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use libdmg::plist::Value;

/// Longest line that confd reads.
const LIMIT: usize = 16 << 10;
/// Types above each other, so that a circle ends.
const DEPTH: usize = 8;

/// Identifier, what it belongs to, endings and MIME type.
const KNOWN: &[(&str, &str, &str, &str)] = &[
    ("public.plain-text", "public.text", "txt text", "text/plain"),
    ("public.utf8-plain-text", "public.plain-text", "", "text/plain"),
    ("public.utf16-plain-text", "public.plain-text", "", "text/plain"),
    ("public.rtf", "public.text", "rtf", "text/rtf"),
    ("public.html", "public.text", "html htm", "text/html"),
    ("public.xhtml", "public.text", "xhtml", "application/xhtml+xml"),
    ("public.xml", "public.text", "xml", "application/xml"),
    ("public.json", "public.text", "json", "application/json"),
    ("public.yaml", "public.text", "yaml yml", "application/yaml"),
    ("public.css", "public.text", "css", "text/css"),
    ("public.log", "public.plain-text", "log", ""),
    ("com.apple.log", "public.log", "", ""),
    ("public.comma-separated-values-text", "public.text", "csv", "text/csv"),
    ("public.tab-separated-values-text", "public.text", "tsv", "text/tab-separated-values"),
    ("net.daringfireball.markdown", "public.text", "md markdown", "text/markdown"),
    ("com.apple.property-list", "public.data", "plist", ""),
    ("public.source-code", "public.plain-text", "", ""),
    ("public.c-source", "public.source-code", "c", "text/x-csrc"),
    ("public.c-header", "public.source-code", "h", "text/x-chdr"),
    ("public.c-plus-plus-source", "public.source-code", "cpp cc cxx", "text/x-c++src"),
    ("public.c-plus-plus-header", "public.source-code", "hpp hh hxx", "text/x-c++hdr"),
    ("public.objective-c-source", "public.source-code", "m", ""),
    ("public.objective-c-plus-plus-source", "public.source-code", "mm", ""),
    ("public.swift-source", "public.source-code", "swift", ""),
    ("public.assembly-source", "public.source-code", "s", ""),
    ("com.sun.java-source", "public.source-code", "java", ""),
    ("com.netscape.javascript-source", "public.source-code", "js", "text/javascript"),
    ("public.script", "public.source-code", "", ""),
    ("public.shell-script", "public.script", "sh command", "application/x-sh"),
    ("public.python-script", "public.script", "py", "text/x-python"),
    ("public.ruby-script", "public.script", "rb", ""),
    ("public.perl-script", "public.script", "pl pm", ""),
    ("public.php-script", "public.script", "php", ""),
    ("public.png", "public.image", "png", "image/png"),
    ("public.jpeg", "public.image", "jpg jpeg jpe", "image/jpeg"),
    ("public.jpeg-2000", "public.image", "jp2", "image/jp2"),
    ("public.tiff", "public.image", "tif tiff", "image/tiff"),
    ("public.heic", "public.image", "heic", "image/heic"),
    ("public.heif", "public.image", "heif", "image/heif"),
    ("public.avif", "public.image", "avif", "image/avif"),
    ("public.svg-image", "public.image", "svg", "image/svg+xml"),
    ("com.compuserve.gif", "public.image", "gif", "image/gif"),
    ("com.microsoft.bmp", "public.image", "bmp", "image/bmp"),
    ("com.microsoft.ico", "public.image", "ico", "image/vnd.microsoft.icon"),
    ("org.webmproject.webp", "public.image", "webp", "image/webp"),
    ("com.adobe.photoshop-image", "public.image", "psd", "image/vnd.adobe.photoshop"),
    ("com.truevision.tga-image", "public.image", "tga", ""),
    ("com.ilm.openexr-image", "public.image", "exr", ""),
    ("public.camera-raw-image", "public.image", "dng cr2 cr3 nef arw raf orf rw2", ""),
    ("com.adobe.pdf", "public.data", "pdf", "application/pdf"),
    ("com.adobe.postscript", "public.data", "ps", "application/postscript"),
    ("com.adobe.encapsulated-postscript", "com.adobe.postscript", "eps", ""),
    ("com.adobe.illustrator.ai-image", "public.data", "ai", ""),
    ("public.mp3", "public.audio", "mp3", "audio/mpeg"),
    ("public.mpeg-4-audio", "public.audio", "m4a", "audio/mp4"),
    ("com.apple.m4a-audio", "public.mpeg-4-audio", "m4a", "audio/mp4"),
    ("public.aac-audio", "public.audio", "aac", "audio/aac"),
    ("public.aiff-audio", "public.audio", "aiff aif", "audio/aiff"),
    ("public.aifc-audio", "public.audio", "aifc", ""),
    ("com.microsoft.waveform-audio", "public.audio", "wav", "audio/wav"),
    ("com.apple.coreaudio-format", "public.audio", "caf", ""),
    ("org.xiph.flac", "public.audio", "flac", "audio/flac"),
    ("org.xiph.ogg-audio", "public.audio", "ogg oga", "audio/ogg"),
    ("public.midi-audio", "public.audio", "mid midi", "audio/midi"),
    ("public.m3u-playlist", "public.text", "m3u m3u8", "audio/x-mpegurl"),
    ("public.mpeg-4", "public.movie", "mp4", "video/mp4"),
    ("com.apple.m4v-video", "public.movie", "m4v", "video/x-m4v"),
    ("com.apple.quicktime-movie", "public.movie", "mov qt", "video/quicktime"),
    ("public.mpeg", "public.movie", "mpg mpeg", "video/mpeg"),
    ("public.mpeg-2-transport-stream", "public.movie", "ts", ""),
    ("public.avi", "public.movie", "avi", "video/x-msvideo"),
    ("public.3gpp", "public.movie", "3gp", "video/3gpp"),
    ("org.matroska.mkv", "public.movie", "mkv", "video/x-matroska"),
    ("org.webmproject.webm", "public.movie", "webm", "video/webm"),
    ("com.pkware.zip-archive", "public.archive", "zip", "application/zip"),
    ("public.zip-archive", "public.archive", "zip", "application/zip"),
    ("org.gnu.gnu-zip-archive", "public.archive", "gz", "application/gzip"),
    ("org.gnu.gnu-zip-tar-archive", "public.archive", "tgz", ""),
    ("public.bzip2-archive", "public.archive", "bz2", "application/x-bzip2"),
    ("public.tar-archive", "public.archive", "tar", "application/x-tar"),
    ("org.7-zip.7-zip-archive", "public.archive", "7z", "application/x-7z-compressed"),
    ("com.rarlab.rar-archive", "public.archive", "rar", "application/vnd.rar"),
    ("com.microsoft.word.doc", "public.data", "doc", "application/msword"),
    ("com.microsoft.excel.xls", "public.data", "xls", "application/vnd.ms-excel"),
    ("com.microsoft.powerpoint.ppt", "public.data", "ppt", "application/vnd.ms-powerpoint"),
    ("org.openxmlformats.wordprocessingml.document", "public.data", "docx", ""),
    ("org.openxmlformats.spreadsheetml.sheet", "public.data", "xlsx", ""),
    ("org.openxmlformats.presentationml.presentation", "public.data", "pptx", ""),
    ("org.oasis-open.opendocument.text", "public.data", "odt", "application/vnd.oasis.opendocument.text"),
    ("org.oasis-open.opendocument.spreadsheet", "public.data", "ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("org.oasis-open.opendocument.presentation", "public.data", "odp", "application/vnd.oasis.opendocument.presentation"),
    ("org.idpf.epub-container", "public.data", "epub", "application/epub+zip"),
    ("public.vcard", "public.text", "vcf", "text/vcard"),
    ("com.apple.ical.ics", "public.text", "ics", "text/calendar"),
    ("public.email-message", "public.data", "eml", "message/rfc822"),
    ("com.apple.mail.email", "public.email-message", "eml", "message/rfc822"),
    ("org.bittorrent.torrent", "public.data", "torrent", "application/x-bittorrent"),
    ("public.truetype-ttf-font", "public.font", "ttf", "font/ttf"),
    ("public.opentype-font", "public.font", "otf", "font/otf"),
    ("public.truetype-collection-font", "public.font", "ttc", "font/collection"),
    ("com.apple.rtfd", "com.apple.package", "rtfd", ""),
    ("com.apple.package", "public.directory", "", ""),
    // Groups that programs name as a whole.
    ("public.image", "public.data", "", ""),
    ("public.audio", "public.audiovisual-content", "", ""),
    ("public.movie", "public.audiovisual-content", "", ""),
    ("public.video", "public.movie", "", ""),
    ("public.audiovisual-content", "public.data", "", ""),
    ("public.archive", "public.data", "", ""),
    ("public.font", "public.data", "", ""),
    ("public.text", "public.data", "", ""),
];
/// These stand for every file.
const ANY: &[&str] = &["public.data", "public.item", "public.content", "public.composite-content", "*"];

struct Type {
    id: String,
    parents: Vec<String>,
    endings: Vec<String>,
    mimes: Vec<String>,
}

/// One text or a list of them.
fn texts(value: Option<&Value>) -> Vec<String> {
    let Some(value) = value else { return Vec::new() };
    value.text().into_iter().chain(value.list().iter().filter_map(Value::text)).map(String::from).collect()
}

fn known(info: &Value) -> Vec<Type> {
    let mut all = Vec::new();
    // Identifiers do not depend on case.
    let lower = |list: Vec<String>| list.iter().map(|s| s.to_ascii_lowercase()).collect::<Vec<_>>();
    for key in ["UTExportedTypeDeclarations", "UTImportedTypeDeclarations"] {
        for t in info.get(key).map_or(&[][..], Value::list) {
            let Some(id) = t.get("UTTypeIdentifier").and_then(Value::text) else { continue };
            let tags = |name| texts(t.get("UTTypeTagSpecification").and_then(|tags| tags.get(name)));
            all.push(Type {
                id: id.to_ascii_lowercase(),
                parents: lower(texts(t.get("UTTypeConformsTo"))),
                endings: tags("public.filename-extension"),
                mimes: tags("public.mime-type"),
            });
        }
    }
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    all.extend(KNOWN.iter().map(|&(id, parent, endings, mime)| Type {
        id: id.into(), parents: words(parent), endings: words(endings), mimes: words(mime),
    }));
    all
}

fn belongs(types: &[Type], id: &str, to: &str, depth: usize) -> bool {
    id == to || depth != 0 && types.iter().filter(|t| t.id == id)
        .any(|t| t.parents.iter().any(|p| belongs(types, p, to, depth - 1)))
}

fn ending(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('.').to_lowercase();
    let good = !text.is_empty() && text.len() <= 32 && !text.contains(|c: char| c.is_whitespace() || c.is_control() || "/\\=*?:\"<>|".contains(c));
    good.then_some(text)
}

fn mime(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    let part = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-_".contains(&b));
    let good = text.len() <= 100 && text.split_once('/').is_some_and(|(a, b)| part(a) && part(b));
    (good && text != "application/octet-stream").then_some(text)
}

/// The entries of the line `opens=`, empty for a program without documents.
pub fn opens(info: &Value) -> String {
    let types = known(info);
    let (mut list, mut seen, mut any) = (Vec::new(), BTreeSet::new(), false);
    for document in info.get("CFBundleDocumentTypes").map_or(&[][..], Value::list) {
        let is = |key, wanted: &str| document.get(key).and_then(Value::text).is_some_and(|v| v.eq_ignore_ascii_case(wanted));
        // The program only gives such files a symbol or a preview.
        if is("CFBundleTypeRole", "None") || is("CFBundleTypeRole", "QLGenerator") || is("LSHandlerRank", "None") {
            continue;
        }
        let mut endings = texts(document.get("CFBundleTypeExtensions"));
        let mut mimes = texts(document.get("CFBundleTypeMIMETypes"));
        any |= endings.iter().any(|e| e == "*");
        // Programs say so about plain files too, so both are named.
        let folder = match document.get("LSTypeIsPackage") {
            Some(Value::Bool(yes)) => *yes,
            Some(Value::Integer(n)) => *n != 0,
            _ => false,
        };
        for id in texts(document.get("LSItemContentTypes")) {
            let id = id.to_ascii_lowercase();
            any |= ANY.contains(&id.as_str());
            if ANY.contains(&id.as_str()) {
                continue;
            }
            for t in types.iter().filter(|t| belongs(&types, &t.id, &id, DEPTH)) {
                if belongs(&types, &t.id, "com.apple.package", DEPTH) {
                    for e in t.endings.iter().filter_map(|e| ending(e)) {
                        for entry in [format!(".{e}"), format!(".{e}/")] {
                            if seen.insert(entry.clone()) {
                                list.push(entry);
                            }
                        }
                    }
                    continue;
                }
                match (&t.endings[..], &t.mimes[..]) {
                    // They belong together, so the entry can say it.
                    ([first, rest @ ..], [kind, ..]) if !folder => {
                        for e in core::iter::once(first).chain(rest) {
                            if let (Some(e), Some(kind)) = (ending(e), mime(kind)) {
                                if seen.insert(format!(".{e}")) {
                                    list.push(format!(".{e}={kind}"));
                                    seen.insert(kind);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                endings.extend_from_slice(&t.endings);
                mimes.extend_from_slice(&t.mimes);
            }
        }
        for e in endings.iter().filter_map(|e| ending(e)) {
            for entry in core::iter::once(format!(".{e}")).chain(folder.then(|| format!(".{e}/"))) {
                if seen.insert(entry.clone()) {
                    list.push(entry);
                }
            }
        }
        for m in mimes.iter().filter_map(|m| mime(m)) {
            if seen.insert(m.clone()) {
                list.push(m);
            }
        }
    }
    if any {
        list.insert(0, "*".into());
    }
    let mut out = String::new();
    for entry in list {
        if out.len() + entry.len() + 1 > LIMIT {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out += &entry;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(documents: &str, more: &str) -> String {
        let text = format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleDocumentTypes</key><array>{documents}</array>{more}</dict></plist>");
        opens(&libdmg::plist::parse(text.as_bytes()).unwrap())
    }
    fn list(key: &str, values: &[&str]) -> String {
        format!("<key>{key}</key><array>{}</array>", values.iter().map(|v| format!("<string>{v}</string>")).collect::<String>())
    }

    #[test]
    fn endings_and_kinds() {
        assert_eq!(of("", ""), "");
        assert_eq!(of(&format!("<dict>{}</dict>", list("CFBundleTypeExtensions", &["DRP", ".drt", "a b", "x/y", ""])), ""), ".drp .drt");
        assert_eq!(of(&format!("<dict>{}{}</dict>", list("CFBundleTypeExtensions", &["foo"]), list("CFBundleTypeMIMETypes", &["Text/Foo", "broken", "application/octet-stream"])), ""), ".foo text/foo");
        assert_eq!(of(&format!("<dict>{}</dict>", list("CFBundleTypeExtensions", &["*"])), ""), "*");
    }
    #[test]
    fn public_types_and_groups() {
        assert_eq!(of(&format!("<dict>{}</dict>", list("LSItemContentTypes", &["public.PNG"])), ""), ".png=image/png");
        let images = of(&format!("<dict>{}</dict>", list("LSItemContentTypes", &["public.image"])), "");
        for wanted in [".png=image/png", ".bmp=image/bmp", ".jpeg=image/jpeg", ".psd=image/vnd.adobe.photoshop", ".tga"] {
            assert!(images.split(' ').any(|e| e == wanted), "{wanted} in {images}");
        }
        assert!(!images.contains(".mp3"));
        assert_eq!(of(&format!("<dict>{}</dict>", list("LSItemContentTypes", &["public.data"])), ""), "*");
    }
    #[test]
    fn own_types_and_folders() {
        let own = "<key>UTExportedTypeDeclarations</key><array><dict><key>UTTypeIdentifier</key><string>org.example.Song</string>\
            <key>UTTypeConformsTo</key><string>com.apple.package</string><key>UTTypeTagSpecification</key><dict>\
            <key>public.filename-extension</key><array><string>song</string></array></dict></dict>\
            <dict><key>UTTypeIdentifier</key><string>a</string><key>UTTypeConformsTo</key><string>b</string></dict>\
            <dict><key>UTTypeIdentifier</key><string>b</string><key>UTTypeConformsTo</key><string>a</string></dict></array>";
        assert_eq!(of(&format!("<dict>{}</dict>", list("LSItemContentTypes", &["org.example.song", "a", "unknown"])), own), ".song .song/");
        // The kinds of one document stay apart.
        assert_eq!(of(&format!("<dict>{}</dict>", list("LSItemContentTypes", &["com.microsoft.bmp", "org.example.song"])), own), ".bmp=image/bmp .song .song/");
        assert_eq!(of("<dict><key>CFBundleTypeExtensions</key><array><string>aup4</string></array><key>LSTypeIsPackage</key><true/></dict>", ""), ".aup4 .aup4/");
    }
    #[test]
    fn only_what_it_opens() {
        let role = |r: &str| of(&format!("<dict><key>CFBundleTypeRole</key><string>{r}</string>{}</dict>", list("CFBundleTypeExtensions", &["a"])), "");
        assert_eq!((role("Viewer"), role("None"), role("QLGenerator")), (".a".into(), String::new(), String::new()));
    }
    #[test]
    fn a_long_list_ends_at_an_entry() {
        let many: Vec<String> = (0..9000).map(|n| format!("e{n}")).collect();
        let line = of(&format!("<dict>{}</dict>", list("CFBundleTypeExtensions", &many.iter().map(|s| s.as_str()).collect::<Vec<_>>())), "");
        assert!(line.len() <= LIMIT && line.len() > LIMIT - 10 && line.split(' ').all(|e| many.iter().any(|m| e[1..] == **m)));
    }
}
