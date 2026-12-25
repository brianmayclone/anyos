//! What a file is, by its name, and whether its content can be searched.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Other = 0,
    Folder = 1,
    Document = 2,
    Image = 3,
    Audio = 4,
    Video = 5,
}

impl Kind {
    pub fn from_number(n: u8) -> Self {
        match n {
            1 => Kind::Folder,
            2 => Kind::Document,
            3 => Kind::Image,
            4 => Kind::Audio,
            5 => Kind::Video,
            _ => Kind::Other,
        }
    }
}

/// How to get the words out of a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    None,
    Text,
    /// Text between tags
    Markup,
    /// Word, Excel, PowerPoint and OpenDocument: an archive with XML
    Office,
}

const TEXT: &str = " txt md markdown rst org adoc tex csv tsv log nfo srt vtt ics vcf eml \
 rs c h cpp cxx hpp cc js ts jsx tsx mjs cjs py rb pl lua go java kt swift cs vb fs hs ml ex exs erl zig nim d v asm s \
 css scss sass less sql graphql gql sh bash zsh fish bat cmd ps1 php r m mm dart \
 conf cfg ini toml yaml yml json jsonc properties cmake mk diff patch ";
const MARKUP: &str = " html htm xhtml xml xsl xslt plist svg fb2 opml ";
const OFFICE: &str = " docx docm dotx xlsx xlsm pptx pptm odt ods odp ott ";
const PAPER: &str = " pdf doc rtf xls ppt epub pages numbers key djvu ps ";
const IMAGE: &str = " png jpg jpeg gif bmp ico webp tiff tif psd xcf raw cr2 nef heic avif ";
const AUDIO: &str = " mp3 wav flac ogg aac wma m4a opus mid midi aiff ";
const VIDEO: &str = " mp4 avi mkv mov wmv flv webm m4v mpg mpeg ";
/// Files with such names are text without an ending.
const PLAIN: &str = " makefile dockerfile license licence readme changelog authors todo notes history copying ";

fn has(list: &str, what: &str) -> bool {
    !what.is_empty() && list.split_ascii_whitespace().any(|one| one.eq_ignore_ascii_case(what))
}

pub fn of(name: &str) -> (Kind, Content) {
    let Some((_, ending)) = name.rsplit_once('.') else {
        return if has(PLAIN, name) { (Kind::Document, Content::Text) } else { (Kind::Other, Content::None) };
    };
    // Drawings count as pictures, though their text can be searched.
    if ending.eq_ignore_ascii_case("svg") {
        return (Kind::Image, Content::Markup);
    }
    for (list, kind, content) in [
        (TEXT, Kind::Document, Content::Text),
        (MARKUP, Kind::Document, Content::Markup),
        (OFFICE, Kind::Document, Content::Office),
        (PAPER, Kind::Document, Content::None),
        (IMAGE, Kind::Image, Content::None),
        (AUDIO, Kind::Audio, Content::None),
        (VIDEO, Kind::Video, Content::None),
    ] {
        if has(list, ending) {
            return (kind, content);
        }
    }
    (Kind::Other, Content::None)
}
