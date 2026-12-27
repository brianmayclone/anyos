// html.rs — HTML tokenizer + tree-builder for surf browser
// Handles real-world HTML: entities, void elements, auto-closing, implicit structure.

use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Attr, Dom, NodeId, NodeType, Tag};

// ---------------------------------------------------------------------------
// Phase 1: Tokenizer
// ---------------------------------------------------------------------------

enum Token {
    /// Whether it asks for the rules of old browsers.
    Doctype(bool),
    StartTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag {
        name: String,
    },
    Text(String),
    Comment { start: usize, end: usize },
}

/// The text of markup that holds nothing but character references, as in
/// `<title>` and `<textarea>`.
pub(crate) fn decode_text(markup: &str) -> String {
    let mut text = String::with_capacity(markup.len());
    let mut rest = markup;
    while let Some(at) = rest.find('&') {
        text.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let (letter, length) = decode_entity(rest.as_bytes(), false);
        text.push(if length == 0 { '&' } else { letter });
        rest = &rest[length..];
    }
    text.push_str(rest);
    text
}

/// Decode a single HTML entity starting after the `&`.
/// Returns (decoded char(s), bytes consumed including the `;`).
pub(crate) fn decode_entity(s: &[u8], attribute: bool) -> (char, usize) {
    // Numeric: &#NNN; or &#xHH;
    if s.first() == Some(&b'#') {
        let (radix, start) = if s.get(1) == Some(&b'x') || s.get(1) == Some(&b'X') {
            (16, 2)
        } else {
            (10, 1)
        };
        let mut val: u32 = 0;
        let mut i = start;
        while i < s.len() && s[i] != b';' {
            let d = match s[i] {
                b'0'..=b'9' => (s[i] - b'0') as u32,
                b'a'..=b'f' if radix == 16 => (s[i] - b'a' + 10) as u32,
                b'A'..=b'F' if radix == 16 => (s[i] - b'A' + 10) as u32,
                _ => break,
            };
            val = val * radix + d;
            i += 1;
        }
        let consumed = if i < s.len() && s[i] == b';' {
            i + 1
        } else {
            i
        };
        let ch = char::from_u32(val).unwrap_or('\u{FFFD}');
        return (ch, consumed);
    }

    // Named entities — comprehensive HTML5 entity set
    static NAMED: &[(&[u8], char)] = &[
        // Core entities
        (b"amp", '&'),
        (b"lt", '<'),
        (b"gt", '>'),
        (b"quot", '"'),
        (b"apos", '\''),
        // Whitespace
        (b"nbsp", '\u{00A0}'),
        (b"ensp", '\u{2002}'),
        (b"emsp", '\u{2003}'),
        (b"thinsp", '\u{2009}'),
        (b"zwnj", '\u{200C}'),
        (b"zwj", '\u{200D}'),
        (b"lrm", '\u{200E}'),
        (b"rlm", '\u{200F}'),
        // Dashes and hyphens
        (b"ndash", '\u{2013}'),
        (b"mdash", '\u{2014}'),
        (b"shy", '\u{00AD}'),
        (b"hyphen", '\u{2010}'),
        // Quotation marks
        (b"lsquo", '\u{2018}'),
        (b"rsquo", '\u{2019}'),
        (b"sbquo", '\u{201A}'),
        (b"ldquo", '\u{201C}'),
        (b"rdquo", '\u{201D}'),
        (b"bdquo", '\u{201E}'),
        (b"laquo", '\u{00AB}'),
        (b"raquo", '\u{00BB}'),
        (b"lsaquo", '\u{2039}'),
        (b"rsaquo", '\u{203A}'),
        // Currency
        (b"euro", '\u{20AC}'),
        (b"pound", '\u{00A3}'),
        (b"yen", '\u{00A5}'),
        (b"cent", '\u{00A2}'),
        (b"curren", '\u{00A4}'),
        (b"fnof", '\u{0192}'),
        // Symbols and punctuation
        (b"bull", '\u{2022}'),
        (b"middot", '\u{00B7}'),
        (b"hellip", '\u{2026}'),
        (b"copy", '\u{00A9}'),
        (b"reg", '\u{00AE}'),
        (b"trade", '\u{2122}'),
        (b"deg", '\u{00B0}'),
        (b"plusmn", '\u{00B1}'),
        (b"micro", '\u{00B5}'),
        (b"para", '\u{00B6}'),
        (b"sect", '\u{00A7}'),
        (b"dagger", '\u{2020}'),
        (b"Dagger", '\u{2021}'),
        (b"permil", '\u{2030}'),
        (b"prime", '\u{2032}'),
        (b"Prime", '\u{2033}'),
        (b"loz", '\u{25CA}'),
        (b"iexcl", '\u{00A1}'),
        (b"iquest", '\u{00BF}'),
        (b"brvbar", '\u{00A6}'),
        (b"not", '\u{00AC}'),
        (b"macr", '\u{00AF}'),
        (b"ordf", '\u{00AA}'),
        (b"ordm", '\u{00BA}'),
        (b"circ", '\u{02C6}'),
        (b"tilde", '\u{02DC}'),
        // Math
        (b"times", '\u{00D7}'),
        (b"divide", '\u{00F7}'),
        (b"minus", '\u{2212}'),
        (b"plusmn", '\u{00B1}'),
        (b"lowast", '\u{2217}'),
        (b"radic", '\u{221A}'),
        (b"infin", '\u{221E}'),
        (b"prop", '\u{221D}'),
        (b"ne", '\u{2260}'),
        (b"equiv", '\u{2261}'),
        (b"le", '\u{2264}'),
        (b"ge", '\u{2265}'),
        (b"asymp", '\u{2248}'),
        (b"sum", '\u{2211}'),
        (b"prod", '\u{220F}'),
        (b"int", '\u{222B}'),
        (b"part", '\u{2202}'),
        (b"nabla", '\u{2207}'),
        (b"empty", '\u{2205}'),
        (b"isin", '\u{2208}'),
        (b"notin", '\u{2209}'),
        (b"ni", '\u{220B}'),
        (b"sub", '\u{2282}'),
        (b"sup", '\u{2283}'),
        (b"nsub", '\u{2284}'),
        (b"sube", '\u{2286}'),
        (b"supe", '\u{2287}'),
        (b"oplus", '\u{2295}'),
        (b"otimes", '\u{2297}'),
        (b"perp", '\u{22A5}'),
        (b"ang", '\u{2220}'),
        (b"and", '\u{2227}'),
        (b"or", '\u{2228}'),
        (b"cap", '\u{2229}'),
        (b"cup", '\u{222A}'),
        (b"there4", '\u{2234}'),
        (b"sim", '\u{223C}'),
        (b"cong", '\u{2245}'),
        (b"forall", '\u{2200}'),
        (b"exist", '\u{2203}'),
        (b"sdot", '\u{22C5}'),
        (b"lceil", '\u{2308}'),
        (b"rceil", '\u{2309}'),
        (b"lfloor", '\u{230A}'),
        (b"rfloor", '\u{230B}'),
        (b"frac14", '\u{00BC}'),
        (b"frac12", '\u{00BD}'),
        (b"frac34", '\u{00BE}'),
        (b"sup1", '\u{00B9}'),
        (b"sup2", '\u{00B2}'),
        (b"sup3", '\u{00B3}'),
        // Arrows
        (b"larr", '\u{2190}'),
        (b"uarr", '\u{2191}'),
        (b"rarr", '\u{2192}'),
        (b"darr", '\u{2193}'),
        (b"harr", '\u{2194}'),
        (b"crarr", '\u{21B5}'),
        (b"lArr", '\u{21D0}'),
        (b"uArr", '\u{21D1}'),
        (b"rArr", '\u{21D2}'),
        (b"dArr", '\u{21D3}'),
        (b"hArr", '\u{21D4}'),
        // Greek letters (uppercase)
        (b"Alpha", '\u{0391}'),
        (b"Beta", '\u{0392}'),
        (b"Gamma", '\u{0393}'),
        (b"Delta", '\u{0394}'),
        (b"Epsilon", '\u{0395}'),
        (b"Zeta", '\u{0396}'),
        (b"Eta", '\u{0397}'),
        (b"Theta", '\u{0398}'),
        (b"Iota", '\u{0399}'),
        (b"Kappa", '\u{039A}'),
        (b"Lambda", '\u{039B}'),
        (b"Mu", '\u{039C}'),
        (b"Nu", '\u{039D}'),
        (b"Xi", '\u{039E}'),
        (b"Omicron", '\u{039F}'),
        (b"Pi", '\u{03A0}'),
        (b"Rho", '\u{03A1}'),
        (b"Sigma", '\u{03A3}'),
        (b"Tau", '\u{03A4}'),
        (b"Upsilon", '\u{03A5}'),
        (b"Phi", '\u{03A6}'),
        (b"Chi", '\u{03A7}'),
        (b"Psi", '\u{03A8}'),
        (b"Omega", '\u{03A9}'),
        // Greek letters (lowercase)
        (b"alpha", '\u{03B1}'),
        (b"beta", '\u{03B2}'),
        (b"gamma", '\u{03B3}'),
        (b"delta", '\u{03B4}'),
        (b"epsilon", '\u{03B5}'),
        (b"zeta", '\u{03B6}'),
        (b"eta", '\u{03B7}'),
        (b"theta", '\u{03B8}'),
        (b"iota", '\u{03B9}'),
        (b"kappa", '\u{03BA}'),
        (b"lambda", '\u{03BB}'),
        (b"mu", '\u{03BC}'),
        (b"nu", '\u{03BD}'),
        (b"xi", '\u{03BE}'),
        (b"omicron", '\u{03BF}'),
        (b"pi", '\u{03C0}'),
        (b"rho", '\u{03C1}'),
        (b"sigmaf", '\u{03C2}'),
        (b"sigma", '\u{03C3}'),
        (b"tau", '\u{03C4}'),
        (b"upsilon", '\u{03C5}'),
        (b"phi", '\u{03C6}'),
        (b"chi", '\u{03C7}'),
        (b"psi", '\u{03C8}'),
        (b"omega", '\u{03C9}'),
        (b"thetasym", '\u{03D1}'),
        (b"piv", '\u{03D6}'),
        // Accented Latin (common)
        (b"Agrave", '\u{00C0}'),
        (b"Aacute", '\u{00C1}'),
        (b"Acirc", '\u{00C2}'),
        (b"Atilde", '\u{00C3}'),
        (b"Auml", '\u{00C4}'),
        (b"Aring", '\u{00C5}'),
        (b"AElig", '\u{00C6}'),
        (b"Ccedil", '\u{00C7}'),
        (b"Egrave", '\u{00C8}'),
        (b"Eacute", '\u{00C9}'),
        (b"Ecirc", '\u{00CA}'),
        (b"Euml", '\u{00CB}'),
        (b"Igrave", '\u{00CC}'),
        (b"Iacute", '\u{00CD}'),
        (b"Icirc", '\u{00CE}'),
        (b"Iuml", '\u{00CF}'),
        (b"ETH", '\u{00D0}'),
        (b"Ntilde", '\u{00D1}'),
        (b"Ograve", '\u{00D2}'),
        (b"Oacute", '\u{00D3}'),
        (b"Ocirc", '\u{00D4}'),
        (b"Otilde", '\u{00D5}'),
        (b"Ouml", '\u{00D6}'),
        (b"Oslash", '\u{00D8}'),
        (b"Ugrave", '\u{00D9}'),
        (b"Uacute", '\u{00DA}'),
        (b"Ucirc", '\u{00DB}'),
        (b"Uuml", '\u{00DC}'),
        (b"Yacute", '\u{00DD}'),
        (b"THORN", '\u{00DE}'),
        (b"szlig", '\u{00DF}'),
        (b"agrave", '\u{00E0}'),
        (b"aacute", '\u{00E1}'),
        (b"acirc", '\u{00E2}'),
        (b"atilde", '\u{00E3}'),
        (b"auml", '\u{00E4}'),
        (b"aring", '\u{00E5}'),
        (b"aelig", '\u{00E6}'),
        (b"ccedil", '\u{00E7}'),
        (b"egrave", '\u{00E8}'),
        (b"eacute", '\u{00E9}'),
        (b"ecirc", '\u{00EA}'),
        (b"euml", '\u{00EB}'),
        (b"igrave", '\u{00EC}'),
        (b"iacute", '\u{00ED}'),
        (b"icirc", '\u{00EE}'),
        (b"iuml", '\u{00EF}'),
        (b"eth", '\u{00F0}'),
        (b"ntilde", '\u{00F1}'),
        (b"ograve", '\u{00F2}'),
        (b"oacute", '\u{00F3}'),
        (b"ocirc", '\u{00F4}'),
        (b"otilde", '\u{00F5}'),
        (b"ouml", '\u{00F6}'),
        (b"oslash", '\u{00F8}'),
        (b"ugrave", '\u{00F9}'),
        (b"uacute", '\u{00FA}'),
        (b"ucirc", '\u{00FB}'),
        (b"uuml", '\u{00FC}'),
        (b"yacute", '\u{00FD}'),
        (b"thorn", '\u{00FE}'),
        (b"yuml", '\u{00FF}'),
        // Card suits and misc symbols
        (b"spades", '\u{2660}'),
        (b"clubs", '\u{2663}'),
        (b"hearts", '\u{2665}'),
        (b"diams", '\u{2666}'),
        (b"check", '\u{2713}'),
        (b"cross", '\u{2717}'),
        (b"star", '\u{2605}'),
    ];
    // Prefer a complete reference over prefixes such as &not in &notin;.
    // In attributes a bare name before "=" or an ASCII alphanumeric is
    // literal text. Query parameters like "&or=w" must survive unchanged.
    let mut legacy = ('&', 0);
    for &(name, ch) in NAMED {
        if !s.starts_with(name) {
            continue;
        }
        let next = s.get(name.len());
        if next == Some(&b';') {
            return (ch, name.len() + 1);
        }
        if attribute && next.is_some_and(|c| *c == b'=' || c.is_ascii_alphanumeric()) {
            continue;
        }
        // Only the legacy Latin-1 and XML names (except apos) in this
        // table can be used without a trailing semicolon.
        if name.len() > legacy.1 && matches!(ch, '&' | '<' | '>' | '"' | '\u{a0}'..='\u{ff}') {
            legacy = (ch, name.len());
        }
    }

    // Unknown entity — emit `&` literally and consume nothing
    legacy
}

/// Collect text with entity decoding from `bytes` starting at `pos`.
/// Stops at `<` or end of input.
fn collect_text(bytes: &[u8], pos: &mut usize) -> String {
    let mut out = String::new();
    while *pos < bytes.len() && bytes[*pos] != b'<' {
        if bytes[*pos] == b'&' {
            *pos += 1; // skip '&'
            let (ch, consumed) = decode_entity(&bytes[*pos..], false);
            out.push(ch);
            *pos += consumed;
        } else {
            // Fast path: copy ASCII bytes until next special char
            let start = *pos;
            while *pos < bytes.len() && bytes[*pos] != b'<' && bytes[*pos] != b'&' {
                *pos += 1;
            }
            // bytes are assumed UTF-8 from the input &str
            if let Ok(s) = core::str::from_utf8(&bytes[start..*pos]) {
                out.push_str(s);
            }
        }
    }
    out
}

/// Read raw text content for `<script>` or `<style>`. It ends at `</name`
/// followed by white space, `/` or `>` (HTML §13.2.5.14).
fn collect_raw_text(bytes: &[u8], pos: &mut usize, tag_name: &str) -> String {
    let start = *pos;
    let mut end = bytes.len();
    while let Some(offset) = bytes[*pos..].iter().position(|&b| b == b'<') {
        let at = *pos + offset;
        *pos = at + 1;
        let after = at + 2 + tag_name.len();
        let closes = bytes.get(at + 1) == Some(&b'/')
            && bytes.get(at + 2..after).is_some_and(|name| name.eq_ignore_ascii_case(tag_name.as_bytes()))
            && bytes.get(after).is_some_and(|&b| b == b'>' || b == b'/' || is_ws(b));
        if closes {
            end = at;
            *pos = bytes[after..].iter().position(|&b| b == b'>').map_or(bytes.len(), |n| after + n + 1);
            break;
        }
    }
    if end == bytes.len() {
        *pos = end;
    }
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

fn skip_whitespace(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && is_ws(bytes[*pos]) {
        *pos += 1;
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C)
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':' || b == b'.'
}

/// Read a tag or attribute name (lowercase).
fn read_name(bytes: &[u8], pos: &mut usize) -> String {
    let start = *pos;
    while *pos < bytes.len() && is_name_char(bytes[*pos]) {
        *pos += 1;
    }
    let mut name = String::with_capacity(*pos - start);
    for &b in &bytes[start..*pos] {
        name.push((b as char).to_ascii_lowercase());
    }
    name
}

/// Parse attributes inside a tag. `pos` should be right after the tag name.
/// Returns list of (name, value) pairs and whether the tag is self-closing.
pub(crate) fn parse_attrs(bytes: &[u8], pos: &mut usize) -> (Vec<(String, String)>, bool) {
    let mut attrs: Vec<(String, String)> = Vec::new();
    loop {
        skip_whitespace(bytes, pos);
        if *pos >= bytes.len() {
            break;
        }
        // Self-closing />
        if bytes[*pos] == b'/' {
            *pos += 1;
            skip_whitespace(bytes, pos);
            if *pos < bytes.len() && bytes[*pos] == b'>' {
                *pos += 1;
                return (attrs, true);
            }
            continue;
        }
        if bytes[*pos] == b'>' {
            *pos += 1;
            return (attrs, false);
        }
        // Attribute names have a wider grammar than tag names. Preserve
        // punctuation (e.g. data binding attributes) up to the delimiter.
        let start = *pos;
        while *pos < bytes.len() && !is_ws(bytes[*pos]) && !matches!(bytes[*pos], b'/' | b'>' | b'=') {
            *pos += 1;
        }
        let name = core::str::from_utf8(&bytes[start..*pos]).unwrap_or_default().to_ascii_lowercase();
        if name.is_empty() {
            // Skip unknown byte to avoid infinite loop
            *pos += 1;
            continue;
        }
        skip_whitespace(bytes, pos);
        // Check for '='
        let value = if *pos < bytes.len() && bytes[*pos] == b'=' {
            *pos += 1; // skip '='
            skip_whitespace(bytes, pos);
            read_attr_value(bytes, pos)
        } else {
            // Boolean attribute (no value)
            String::new()
        };
        // Of several attributes with one name only the first counts
        // (https://html.spec.whatwg.org/#attribute-name-state).
        if !attrs.iter().any(|(known, _)| *known == name) {
            attrs.push((name, value));
        }
    }
    (attrs, false)
}

/// Read an attribute value: quoted or unquoted.
///
/// Non-entity bytes are decoded as UTF-8 runs rather than one byte at a time,
/// so multi-byte sequences (e.g. ü = 0xC3 0xBC) are preserved correctly instead
/// of being mis-rendered as two Latin-1 glyphs (Ã + ¼).
fn read_attr_value(bytes: &[u8], pos: &mut usize) -> String {
    if *pos >= bytes.len() {
        return String::new();
    }
    let quote = bytes[*pos];
    if quote == b'"' || quote == b'\'' {
        *pos += 1; // skip opening quote
        let mut val = String::new();
        while *pos < bytes.len() && bytes[*pos] != quote {
            if bytes[*pos] == b'&' {
                *pos += 1;
                let (ch, consumed) = decode_entity(&bytes[*pos..], true);
                val.push(ch);
                *pos += consumed;
            } else {
                // Collect a run of non-entity, non-terminator bytes and decode
                // as a UTF-8 chunk — avoids treating each high byte as Latin-1.
                let start = *pos;
                while *pos < bytes.len() && bytes[*pos] != quote && bytes[*pos] != b'&' {
                    *pos += 1;
                }
                if let Ok(s) = core::str::from_utf8(&bytes[start..*pos]) {
                    val.push_str(s);
                } else {
                    // Shouldn't happen for valid UTF-8 HTML input; fall back.
                    for &b in &bytes[start..*pos] {
                        val.push(b as char);
                    }
                }
            }
        }
        if *pos < bytes.len() {
            *pos += 1; // skip closing quote
        }
        val
    } else {
        // Unquoted value — until whitespace or >. A slash belongs to it
        // (HTML, 13.2.5.38), as in src=https://example.org/a.js.
        let mut val = String::new();
        while *pos < bytes.len()
            && !is_ws(bytes[*pos])
            && bytes[*pos] != b'>'
        {
            if bytes[*pos] == b'&' {
                *pos += 1;
                let (ch, consumed) = decode_entity(&bytes[*pos..], true);
                val.push(ch);
                *pos += consumed;
            } else {
                // Collect run of non-special bytes, decode as UTF-8.
                let start = *pos;
                while *pos < bytes.len()
                    && !is_ws(bytes[*pos])
                    && bytes[*pos] != b'>'
                    && bytes[*pos] != b'&'
                {
                    *pos += 1;
                }
                if let Ok(s) = core::str::from_utf8(&bytes[start..*pos]) {
                    val.push_str(s);
                } else {
                    for &b in &bytes[start..*pos] {
                        val.push(b as char);
                    }
                }
            }
        }
        val
    }
}

pub fn tokenize(html: &str) -> Vec<Token> {
    crate::debug_surf!("[html] tokenize: {} bytes input", html.len());
    let bytes = html.as_bytes();
    let mut pos: usize = 0;
    let mut tokens = Vec::new();

    while pos < bytes.len() {
        if bytes[pos] == b'<' {
            pos += 1; // skip '<'
            if pos >= bytes.len() {
                break;
            }

            // Comment: <!-- ... -->
            if bytes.len() - pos >= 3
                && bytes[pos] == b'!'
                && bytes[pos + 1] == b'-'
                && bytes[pos + 2] == b'-'
            {
                pos += 3;
                let start = pos;
                let mut end = bytes.len();
                // Scan for -->
                loop {
                    if pos + 2 >= bytes.len() {
                        pos = bytes.len(); // unterminated comment — consume rest
                        break;
                    }
                    if bytes[pos] == b'-' && bytes[pos + 1] == b'-' && bytes[pos + 2] == b'>' {
                        end = pos;
                        pos += 3;
                        break;
                    }
                    pos += 1;
                }
                tokens.push(Token::Comment { start, end });
                continue;
            }

            // Character data in SVG, where it holds plain text.
            if html[pos..].starts_with("![CDATA[") {
                let start = pos + "![CDATA[".len();
                let end = html[start..].find("]]>").map_or(html.len(), |at| start + at);
                if end > start {
                    tokens.push(Token::Text(String::from(&html[start..end])));
                }
                pos = (end + 3).min(html.len());
                continue;
            }

            // Doctype or other <!...> declaration
            if bytes[pos] == b'!' {
                pos += 1; // skip '!'
                let declaration = pos;
                while pos < bytes.len() && bytes[pos] != b'>' {
                    pos += 1;
                }
                if bytes[declaration..pos].get(..7).is_some_and(|s| s.eq_ignore_ascii_case(b"doctype")) {
                    tokens.push(Token::Doctype(crate::doctype::is_legacy(&html[declaration + 7..pos])));
                } else {
                    tokens.push(Token::Comment { start: declaration, end: pos });
                }
                if pos < bytes.len() {
                    pos += 1;
                }
                continue;
            }

            // End tag: </name>
            if bytes[pos] == b'/' {
                pos += 1;
                skip_whitespace(bytes, &mut pos);
                let name = read_name(bytes, &mut pos);
                // Skip to '>'
                while pos < bytes.len() && bytes[pos] != b'>' {
                    pos += 1;
                }
                if pos < bytes.len() {
                    pos += 1;
                }
                if !name.is_empty() {
                    tokens.push(Token::EndTag { name });
                }
                continue;
            }

            // HTML treats processing instructions as bogus comments.
            if bytes[pos] == b'?' {
                let start = pos;
                while pos < bytes.len() && bytes[pos] != b'>' {
                    pos += 1;
                }
                tokens.push(Token::Comment { start, end: pos });
                if pos < bytes.len() {
                    pos += 1;
                }
                continue;
            }

            // Start tag
            let name = read_name(bytes, &mut pos);
            if name.is_empty() {
                // Malformed tag — emit '<' as text
                tokens.push(Token::Text(String::from("<")));
                continue;
            }

            let (attrs, self_closing) = parse_attrs(bytes, &mut pos);

            // For raw text elements, collect content now.
            let is_raw = name == "script" || name == "style" || name == "noscript";
            tokens.push(Token::StartTag {
                name: name.clone(),
                attrs,
                self_closing,
            });

            if is_raw && !self_closing {
                let mut raw = collect_raw_text(bytes, &mut pos, &name);
                // Stylesheets inside SVG are commonly wrapped for XML.
                if let Some(data) = raw.trim().strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")) {
                    raw = String::from(data);
                }
                if !raw.is_empty() {
                    tokens.push(Token::Text(raw));
                }
                tokens.push(Token::EndTag { name });
            }
        } else {
            // Text content
            let text = collect_text(bytes, &mut pos);
            if !text.is_empty() {
                tokens.push(Token::Text(text));
            }
        }
    }

    crate::debug_surf!("[html] tokenize done: {} tokens", tokens.len());
    tokens
}

// ---------------------------------------------------------------------------
// Phase 2: Tree Builder
// ---------------------------------------------------------------------------

/// Tags that auto-close `<p>` (HTML spec §13.2.6.4.7 "in body" insertion mode).
///
/// When one of these start tags is encountered and there is a `<p>` element
/// in button scope, the parser closes the `<p>` element first.
fn closes_p(tag: Tag) -> bool {
    matches!(
        tag,
        // §13.2.6.4.7 group: "address", "article", "aside", "blockquote",
        // "center", "details", "dialog", "dir", "div", "dl", "fieldset",
        // "figcaption", "figure", "footer", "header", "hgroup", "main",
        // "menu", "nav", "ol", "p", "search", "section", "summary", "ul"
        Tag::Address
            | Tag::Article
            | Tag::Aside
            | Tag::Blockquote
            | Tag::Center
            | Tag::Details
            | Tag::Dialog
            | Tag::Div
            | Tag::Dl
            | Tag::Fieldset
            | Tag::Figcaption
            | Tag::Figure
            | Tag::Footer
            | Tag::Header
            | Tag::Hgroup
            | Tag::Main
            | Tag::Nav
            | Tag::Ol
            | Tag::P
            | Tag::Search
            | Tag::Section
            | Tag::Summary
            | Tag::Ul
            // Additional groups that also close <p> per spec:
            // "h1"-"h6", "pre"/"listing", "form", "li", "dd", "dt",
            // "table", "hr"
            | Tag::H1
            | Tag::H2
            | Tag::H3
            | Tag::H4
            | Tag::H5
            | Tag::H6
            | Tag::Pre
            | Tag::Form
            | Tag::Li
            | Tag::Dd
            | Tag::Dt
            | Tag::Table
            | Tag::Hr
    )
}

/// Check if a tag is a button scope marker (HTML spec §13.2.4.2).
/// The "button scope" is used when checking for `<p>` elements to auto-close.
/// Scope markers prevent the search from going further up the stack.
fn is_button_scope_marker(tag: Tag) -> bool {
    matches!(
        tag,
        Tag::Html | Tag::Table | Tag::Template | Tag::Button
        // The spec also lists: applet, caption, td, th, marquee, object
        // We include the ones we support:
        | Tag::Caption | Tag::Td | Tag::Th | Tag::Marquee | Tag::Object
    )
}

/// Check if the stack has a `<p>` element in button scope (HTML spec §13.2.4.2).
/// Walks the stack from top to bottom, stopping at scope markers.
fn has_p_in_button_scope(dom: &Dom, stack: &[NodeId]) -> bool {
    for &id in stack.iter().rev() {
        if let Some(t) = node_tag(dom, id) {
            if t == Tag::P {
                return true;
            }
            if is_button_scope_marker(t) {
                return false;
            }
        }
    }
    false
}

/// Check if a tag is on the open element stack.
fn stack_has(dom: &Dom, stack: &[NodeId], tag: Tag) -> bool {
    stack.iter().any(|&id| match &dom.nodes[id].node_type {
        NodeType::Element { tag: t, .. } => *t == tag,
        _ => false,
    })
}

/// Get the tag of a node, if it is an element.
fn node_tag(dom: &Dom, id: NodeId) -> Option<Tag> {
    match &dom.nodes[id].node_type {
        NodeType::Element { tag, .. } => Some(*tag),
        _ => None,
    }
}

/// Pop the stack back to (and including) the first element matching `tag`.
fn pop_to(dom: &Dom, stack: &mut Vec<NodeId>, tag: Tag) {
    while let Some(&top) = stack.last() {
        let t = node_tag(dom, top);
        stack.pop();
        if t == Some(tag) {
            break;
        }
    }
}

/// Close the elements whose end tag may be left out before a start tag
/// (HTML spec §13.2.6.4.7).
fn close_implied(dom: &Dom, stack: &mut Vec<NodeId>, tag: Tag) {
    use Tag::{Button, Dd, Dt, Hr, Li, Optgroup, H1, H2, H3, H4, H5, H6};
    let top = |stack: &[NodeId]| stack.last().and_then(|&id| node_tag(dom, id));
    match tag {
        Li | Dd | Dt => {
            // Another list in between keeps the outer item open.
            for index in (0..stack.len()).rev() {
                let Some(open) = node_tag(dom, stack[index]) else { continue };
                if open == Li && tag == Li || matches!(open, Dd | Dt) && tag != Li {
                    stack.truncate(index);
                    return;
                }
                let special = is_button_scope_marker(open)
                    || matches!(open, Tag::Body | Tag::Select | Tag::Tr | Tag::Tbody | Tag::Thead | Tag::Tfoot)
                    || closes_p(open) && !matches!(open, Tag::Address | Tag::Div | Tag::P);
                if special {
                    return;
                }
            }
        }
        Tag::Option | Optgroup | Hr => {
            if top(stack) == Some(Tag::Option) {
                stack.pop();
            }
            if tag != Tag::Option && top(stack) == Some(Optgroup) {
                stack.pop();
            }
        }
        H1 | H2 | H3 | H4 | H5 | H6 => {
            if matches!(top(stack), Some(H1 | H2 | H3 | H4 | H5 | H6)) {
                stack.pop();
            }
        }
        Button => {
            for index in (0..stack.len()).rev() {
                match node_tag(dom, stack[index]) {
                    Some(Button) => return stack.truncate(index),
                    Some(open) if is_button_scope_marker(open) => return,
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Close the parts of a table that end where a new one starts, and create
/// the row and row group an author may leave out (HTML spec §13.2.6.4.9-15).
fn open_table_part(dom: &mut Dom, stack: &mut Vec<NodeId>, tag: Tag) {
    let level = match tag {
        Tag::Tbody | Tag::Thead | Tag::Tfoot => 1,
        Tag::Tr => 2,
        Tag::Td | Tag::Th => 3,
        _ => return,
    };
    let depth = |dom: &Dom, id| match node_tag(dom, id) {
        Some(Tag::Table) => 0,
        Some(Tag::Tbody | Tag::Thead | Tag::Tfoot) => 1,
        Some(Tag::Tr) => 2,
        Some(Tag::Td | Tag::Th) => 3,
        _ => 4,
    };
    // Look no further than the innermost table or template.
    let mut open = 4;
    for at in (0..stack.len()).rev() {
        if node_tag(dom, stack[at]) == Some(Tag::Template) {
            break;
        }
        let found = depth(dom, stack[at]);
        if found < level {
            stack.truncate(at + 1);
            open = found;
            break;
        }
        if found == level {
            // Without a table around it, only the sibling is closed.
            stack.truncate(at.max(1));
        }
    }
    for (at, implied) in [(1, Tag::Tbody), (2, Tag::Tr)] {
        if open < at && at < level {
            let node = NodeType::Element { tag: implied, attrs: Vec::new() };
            let id = dom.add_node(node, stack.last().copied());
            stack.push(id);
        }
    }
}

/// Is the insertion point inside SVG, where HTML's nesting rules do not hold?
fn in_svg(dom: &Dom, stack: &[NodeId]) -> bool {
    for &id in stack.iter().rev() {
        match node_tag(dom, id) {
            Some(Tag::Svg) => return true,
            Some(Tag::Title) => return false,
            Some(Tag::Unknown) if matches!(dom.raw_tag_name(id), Some("foreignobject" | "desc")) => return false,
            _ => {}
        }
    }
    false
}

/// The slash of a start tag only counts in SVG. Fragments for an SVG parent
/// arrive without their context, so accept it on names HTML does not know.
fn closes_itself(tag: Tag) -> bool {
    matches!(tag, Tag::Unknown | Tag::Svg)
}

/// HTML elements that end an unclosed SVG (HTML spec §13.2.6.5).
fn leaves_svg(tag: Tag) -> bool {
    closes_p(tag)
        || matches!(
            tag,
            Tag::B | Tag::Body | Tag::Br | Tag::Code | Tag::Em | Tag::Head | Tag::I | Tag::Img
                | Tag::Meta | Tag::S | Tag::Small | Tag::Span | Tag::Strong | Tag::Sub | Tag::Sup
                | Tag::U
        )
}

/// https://html.spec.whatwg.org/#adjust-svg-attributes
fn adjust_svg_attributes(attrs: &mut [Attr]) {
    for attr in attrs {
        let name = crate::inline_svg::attribute_name(&attr.name);
        if name != attr.name {
            attr.name = String::from(name);
        }
    }
}

/// Insert a start tag that belongs to SVG content. False for all others.
fn insert_svg_child(
    dom: &mut Dom,
    stack: &mut Vec<NodeId>,
    tag: Tag,
    attrs: &mut Vec<Attr>,
    self_closing: bool,
) -> bool {
    if !in_svg(dom, stack) {
        return false;
    }
    if leaves_svg(tag) {
        while in_svg(dom, stack) {
            stack.pop();
        }
        return false;
    }
    let mut attrs = core::mem::take(attrs);
    adjust_svg_attributes(&mut attrs);
    let id = dom.add_node(NodeType::Element { tag, attrs }, stack.last().copied());
    if !self_closing && stack.len() < 256 {
        stack.push(id);
    }
    true
}

/// Pop the stack through the element an end tag closes, if there is one.
/// Elements without a tag of their own are told apart by name.
fn close_element(dom: &Dom, stack: &mut Vec<NodeId>, name: &str) {
    let tag = Tag::from_str(name);
    let open = stack.iter().rposition(|&id| {
        node_tag(dom, id) == Some(tag) && (tag != Tag::Unknown || dom.raw_tag_name(id) == Some(name))
    });
    if let Some(open) = open {
        stack.truncate(open);
    }
}

// Keep original text for the DOM, including line breaks and runs of spaces.
// External stylesheets and scripts can change white-space after parsing.
// Inline layout handles collapsing once the cascaded style is known.
fn strip_initial_pre_newline(dom: &Dom, parent: NodeId, text: String) -> String {
    if !matches!(
        &dom.get(parent).node_type,
        NodeType::Element { tag: Tag::Pre, .. }
    ) {
        return text;
    }
    if !dom.get(parent).children.is_empty() {
        return text;
    }
    if let Some(stripped) = text.strip_prefix("\r\n") {
        return String::from(stripped);
    }
    if let Some(stripped) = text.strip_prefix('\n') {
        return String::from(stripped);
    }
    text
}

/// `<template shadowrootmode>` becomes the shadow tree of its parent
/// (HTML, "start tag whose tag name is template").
fn attach_declared_shadows(dom: &mut Dom) {
    for id in 0..dom.nodes.len() {
        let mode = match dom.attr(id, "shadowrootmode") {
            Some(mode) if mode.eq_ignore_ascii_case("open") => "open",
            Some(mode) if mode.eq_ignore_ascii_case("closed") => "closed",
            _ => continue,
        };
        if dom.tag(id) != Some(Tag::Template) {
            continue;
        }
        let Some(host) = dom.get(id).parent else { continue };
        let taken = dom.get(host).children.iter().any(|&child| dom.is_shadow_root(child));
        let mut around = Some(host);
        while let Some(above) = around.filter(|&above| dom.tag(above) != Some(Tag::Template)) {
            around = dom.get(above).parent;
        }
        if taken || around.is_some() {
            continue;
        }
        dom.nodes[id].node_type = NodeType::Element {
            tag: Tag::Div,
            attrs: alloc::vec![Attr { name: String::from("\0shadow"), value: String::from(mode) }],
        };
    }
}

pub fn parse(html: &str) -> Dom {
    let html = html.strip_prefix('\u{feff}').unwrap_or(html);
    let tokens = tokenize(html);
    crate::debug_surf!("[html] tree build start: {} tokens", tokens.len());
    #[cfg(feature = "debug_surf")]
    crate::debug_surf!(
        "[html]   RSP=0x{:X} heap=0x{:X}",
        crate::debug_rsp(),
        crate::debug_heap_pos()
    );
    let mut dom = Dom::new();

    // Create implicit root (html-like)
    let root = dom.add_node(
        NodeType::Element {
            tag: Tag::Html,
            attrs: Vec::new(),
        },
        None,
    );

    let mut stack: Vec<NodeId> = Vec::new();
    stack.push(root);

    // Track whether we've seen explicit structural tags
    let mut saw_head = false;
    let mut saw_body = false;
    let mut head_id: Option<NodeId> = None;
    let mut body_id: Option<NodeId> = None;

    // Tracks whether we are still in the implicit "in head" insertion mode.
    // While true, whitespace-only text tokens are not added to the body —
    // they would otherwise become inline whitespace fragments and shift
    // subsequent inline-level boxes (e.g. inline-grid containers) to the right.
    // Per HTML5 §13.2.6.4 ("in head" / "after head"), whitespace before the
    // first body content is associated with head, not body.
    let mut in_implicit_head_mode = true;

    // First pass: check for explicit html/head/body
    for tok in &tokens {
        if let Token::StartTag { name, .. } = tok {
            match name.as_str() {
                "head" => saw_head = true,
                "body" => saw_body = true,
                _ => {}
            }
        }
    }

    // If no explicit structure, create implicit <head> and <body>
    if !saw_head {
        head_id = Some(dom.add_node(
            NodeType::Element {
                tag: Tag::Head,
                attrs: Vec::new(),
            },
            Some(root),
        ));
    }
    if !saw_body {
        body_id = Some(dom.add_node(
            NodeType::Element {
                tag: Tag::Body,
                attrs: Vec::new(),
            },
            Some(root),
        ));
        // Push body as default insertion point when no explicit body
        if let Some(bid) = body_id {
            stack.push(bid);
        }
    }

    for tok in tokens {
        match tok {
            Token::Doctype(legacy) => {
                if !dom.has_doctype {
                    dom.legacy_doctype = legacy;
                }
                dom.has_doctype = true;
            }
            Token::Comment { start, end } => {
                let parent = stack.last().copied().unwrap_or(root);
                dom.add_node(NodeType::Comment(String::from(&html[start..end])), Some(parent));
            }

            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                let tag = Tag::from_str(&name);
                let mut dom_attrs: Vec<Attr> = attrs
                    .into_iter()
                    .map(|(n, v)| Attr { name: n, value: v })
                    .collect();

                // For unknown/custom elements (e.g. <a-analytics>), store the raw
                // lowercase tag name in a synthetic attribute "\x00" so that CSS
                // selector matching can distinguish between different custom elements.
                if tag == Tag::Unknown {
                    dom_attrs.push(Attr {
                        name: String::from("\x00"),
                        value: name.to_ascii_lowercase(),
                    });
                }

                if insert_svg_child(&mut dom, &mut stack, tag, &mut dom_attrs, self_closing) {
                    continue;
                }
                if tag == Tag::Svg {
                    adjust_svg_attributes(&mut dom_attrs);
                }

                // Handle structural tags
                match tag {
                    Tag::Html => {
                        // Merge attrs onto root if desired; otherwise skip creating duplicate
                        if dom_attrs.is_empty() {
                            continue;
                        }
                        // Apply attrs to root node
                        if let NodeType::Element { ref mut attrs, .. } = dom.nodes[root].node_type {
                            *attrs = dom_attrs;
                        }
                        continue;
                    }
                    Tag::Head => {
                        if head_id.is_none() {
                            let hid = dom.add_node(
                                NodeType::Element {
                                    tag: Tag::Head,
                                    attrs: dom_attrs,
                                },
                                Some(root),
                            );
                            head_id = Some(hid);
                            stack.push(hid);
                        } else {
                            stack.push(head_id.unwrap());
                        }
                        continue;
                    }
                    Tag::Body => {
                        in_implicit_head_mode = false;
                        if body_id.is_none() {
                            let bid = dom.add_node(
                                NodeType::Element {
                                    tag: Tag::Body,
                                    attrs: dom_attrs,
                                },
                                Some(root),
                            );
                            body_id = Some(bid);
                            // Replace implicit body in stack
                            stack.retain(|&id| node_tag(&dom, id) != Some(Tag::Head));
                            stack.push(bid);
                        } else {
                            // Pop back to body level
                            while stack.len() > 1 {
                                if node_tag(&dom, *stack.last().unwrap()) == Some(Tag::Body) {
                                    break;
                                }
                                stack.pop();
                            }
                            if stack.last().map(|&id| node_tag(&dom, id)) != Some(Some(Tag::Body)) {
                                stack.push(body_id.unwrap());
                            }
                        }
                        continue;
                    }
                    _ => {}
                }

                // Head-only elements go into <head>.
                // Per HTML5 §13.2.6.4 ("in head"), Title/Meta/Link/Style are
                // routed to head while we are still before any body content,
                // even when body has been auto-created as the default
                // insertion point. The previous `!stack_has(Body)` check was
                // wrong for that auto-body case (body is always on the stack)
                // and caused metadata to be inserted into body instead.
                let is_head_element =
                    matches!(tag, Tag::Title | Tag::Base | Tag::Meta | Tag::Link | Tag::Style)
                        && (in_implicit_head_mode || !stack_has(&dom, &stack, Tag::Body));
                // Any non-head start tag means we are now in body content;
                // subsequent whitespace text is real body content.
                if !is_head_element && !matches!(tag, Tag::Script | Tag::Noscript | Tag::Template) {
                    in_implicit_head_mode = false;
                }
                if is_head_element {
                    if let Some(hid) = head_id {
                        let parent = hid;
                        let id = dom.add_node(
                            NodeType::Element {
                                tag,
                                attrs: dom_attrs,
                            },
                            Some(parent),
                        );
                        if !tag.is_void() && !(self_closing && closes_itself(tag)) && stack.len() < 256 {
                            stack.push(id);
                        }
                        continue;
                    }
                }

                // Auto-close <p> when block element opens inside it
                // (HTML spec §13.2.6.4.7: "if the stack has a p in button scope")
                if closes_p(tag) && has_p_in_button_scope(&dom, &stack) {
                    pop_to(&dom, &mut stack, Tag::P);
                }

                close_implied(&dom, &mut stack, tag);
                open_table_part(&mut dom, &mut stack, tag);

                // Determine parent
                let parent = stack.last().copied().unwrap_or(root);

                let id = dom.add_node(
                    NodeType::Element {
                        tag,
                        attrs: dom_attrs,
                    },
                    Some(parent),
                );

                // Push to stack unless void or self-closing.
                // Cap nesting depth at 256 to prevent stack overflow in
                // downstream recursive layout/rendering passes.
                if !tag.is_void() && !(self_closing && closes_itself(tag)) && stack.len() < 256 {
                    stack.push(id);
                }
            }

            Token::EndTag { name } => {
                let tag = Tag::from_str(&name);

                match tag {
                    Tag::Html | Tag::Body => {
                        // Don't actually pop these — they stay until the end
                        continue;
                    }
                    Tag::Head => {
                        // Pop head and ensure body is on stack
                        if stack_has(&dom, &stack, Tag::Head) {
                            pop_to(&dom, &mut stack, Tag::Head);
                        }
                        // Ensure body is insertion point
                        if let Some(bid) = body_id {
                            if stack.last().copied() != Some(bid) {
                                stack.push(bid);
                            }
                        }
                        continue;
                    }
                    _ => {}
                }

                // Pop stack to matching open tag
                close_element(&dom, &mut stack, &name);
                // If not found, just ignore the end tag (error recovery)
            }

            Token::Text(text) => {
                if text.is_empty() {
                    continue;
                }

                let parent = stack.last().copied().unwrap_or(root);
                let processed = strip_initial_pre_newline(&dom, parent, text);
                if processed.is_empty() {
                    continue;
                }
                let is_ws = processed
                    .bytes()
                    .all(|b| b == b' ' || b == b'\t' || b == b'\n' || b == b'\r');

                // While still in implicit "in head" mode, whitespace-only text
                // that would land in body is dropped — per HTML5 §13.2.6.4
                // ("in head"/"after head"), such whitespace belongs to head
                // and is visually irrelevant. Otherwise it would become inline
                // whitespace fragments shifting later inline-level boxes
                // (e.g. inline-grid containers) to the right.
                if in_implicit_head_mode && is_ws && Some(parent) == body_id {
                    continue;
                }
                // Non-whitespace text inside body content marks the end of
                // implicit head mode. Text inside head descendants (e.g. CSS
                // inside <style>) does not.
                if !is_ws && Some(parent) == body_id {
                    in_implicit_head_mode = false;
                }

                dom.add_node(NodeType::Text(processed), Some(parent));
            }
        }
    }

    #[cfg(feature = "debug_surf")]
    {
        let max_depth = dom
            .nodes
            .iter()
            .map(|n| {
                let mut depth = 0u32;
                let mut cur = n.parent;
                while let Some(pid) = cur {
                    depth += 1;
                    cur = dom.nodes.get(pid).and_then(|p| p.parent);
                    if depth > 500 {
                        break;
                    } // safety
                }
                depth
            })
            .max()
            .unwrap_or(0);
        crate::debug_surf!(
            "[html] tree build done: {} nodes, max_depth={}",
            dom.nodes.len(),
            max_depth
        );
        crate::debug_surf!(
            "[html]   RSP=0x{:X} heap=0x{:X}",
            crate::debug_rsp(),
            crate::debug_heap_pos()
        );
    }

    attach_declared_shadows(&mut dom);
    dom
}

/// Parse an HTML fragment (for innerHTML). No implicit html/head/body wrapping.
/// Returns a DOM whose root is a synthetic container; the useful nodes are root's children.
pub fn parse_fragment(html: &str) -> Dom {
    parse_fragment_inner(html, Tag::Div, None)
}

/// Template clones need stable comment anchors for JS traversal. Carry their
/// data separately so ordinary page layout can continue to skip comments.
pub(crate) fn parse_template_fragment(html: &str, context: Tag, comments: &mut alloc::collections::BTreeMap<usize, String>) -> Dom {
    parse_fragment_inner(html, context, Some(comments))
}

fn parse_fragment_inner(html: &str, context: Tag, mut comments: Option<&mut alloc::collections::BTreeMap<usize, String>>) -> Dom {
    let tokens = tokenize(html);
    let mut dom = Dom::new();

    // Create a synthetic root container (not html/head/body).
    let root = dom.add_node(
        NodeType::Element {
            tag: context,
            attrs: Vec::new(),
        },
        None,
    );

    let mut stack: Vec<NodeId> = Vec::new();
    stack.push(root);

    for tok in tokens {
        match tok {
            Token::Doctype(_) => {}
            Token::Comment {start, end} => {
                if let Some(map) = &mut comments {
                    let parent = stack.last().copied().unwrap_or(root);
                    let id = dom.add_node(NodeType::Text(String::new()), Some(parent));
                    map.insert(id, String::from(&html[start..end]));
                }
            }

            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                let tag = Tag::from_str(&name);
                let mut dom_attrs: Vec<Attr> = attrs
                    .into_iter()
                    .map(|(n, v)| Attr { name: n, value: v })
                    .collect();

                if tag == Tag::Unknown {
                    dom_attrs.push(Attr {
                        name: String::from("\x00"),
                        value: name.to_ascii_lowercase(),
                    });
                }

                if insert_svg_child(&mut dom, &mut stack, tag, &mut dom_attrs, self_closing) {
                    continue;
                }
                if tag == Tag::Svg {
                    adjust_svg_attributes(&mut dom_attrs);
                }

                // Skip structural tags in fragments — flatten content.
                if matches!(tag, Tag::Html | Tag::Head | Tag::Body) {
                    continue;
                }

                // Auto-close <p> when block element opens inside it.
                if closes_p(tag) && stack_has(&dom, &stack, Tag::P) {
                    pop_to(&dom, &mut stack, Tag::P);
                }

                close_implied(&dom, &mut stack, tag);
                open_table_part(&mut dom, &mut stack, tag);

                let parent = stack.last().copied().unwrap_or(root);
                let id = dom.add_node(
                    NodeType::Element {
                        tag,
                        attrs: dom_attrs,
                    },
                    Some(parent),
                );
                if !tag.is_void() && !(self_closing && closes_itself(tag)) && stack.len() < 256 {
                    stack.push(id);
                }
            }

            Token::EndTag { name } => {
                let tag = Tag::from_str(&name);
                if matches!(tag, Tag::Html | Tag::Head | Tag::Body) {
                    continue;
                }
                close_element(&dom, &mut stack, &name);
            }

            Token::Text(text) => {
                if text.is_empty() {
                    continue;
                }
                let parent = stack.last().copied().unwrap_or(root);
                let processed = strip_initial_pre_newline(&dom, parent, text);
                if processed.is_empty() {
                    continue;
                }
                dom.add_node(NodeType::Text(processed), Some(parent));
            }
        }
    }

    dom
}

#[cfg(test)]
mod attribute_tests {
    #[test]
    fn the_first_of_equal_attributes_counts() {
        let (attrs, closed) = super::parse_attrs(b" a=1 B='2' b=3 a c c=4 />", &mut 0);
        let found: alloc::vec::Vec<_> = attrs.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
        assert_eq!((found.as_slice(), closed), ([("a", "1"), ("b", "2"), ("c", "")].as_slice(), true));
    }
}

#[cfg(test)]
mod entity_tests {
    #[test]
    fn raw_text_ends_at_every_valid_end_tag() {
        for (source, text, rest) in [
            ("a<b</style\n >x", "a<b", "x"),
            ("ä</styles></STYLE/ y='1'>x", "ä</styles>", "x"),
            ("a</style", "a</style", ""),
            ("a</style ", "a", ""),
            ("a</styl", "a</styl", ""),
            ("</style>", "", ""),
        ] {
            let mut pos = 0;
            assert_eq!(super::collect_raw_text(source.as_bytes(), &mut pos, "style"), text);
            assert_eq!(&source[pos..], rest);
        }
    }

    #[test]
    fn attribute_query_parameters_remain_literal() {
        for (attr, expected) in [
            (r#""a.css?x=3&or=w&copy=1&amp;size=6""#, "a.css?x=3&or=w&copy=1&size=6"),
            ("'x?b=1&ampersand&note=a&or;'", "x?b=1&ampersand&note=a∨"),
            ("x?foo=1&or=w&lang=en", "x?foo=1&or=w&lang=en"),
            ("'&copy &amp; &#38; &#x26;'", "© & & &"),
            ("https://site.test/a/b.js?x=1&y=/ defer", "https://site.test/a/b.js?x=1&y=/"),
            ("/z>text", "/z"),
        ] {
            assert_eq!(super::read_attr_value(attr.as_bytes(), &mut 0), expected);
        }
    }
}
