//! Qwen2 byte-level BPE for GPT-2 GGUF vocabularies. Input text is expected
//! to be NFC, as in the original tokenizer after its normalization step.
use super::Result;
use alloc::{collections::BinaryHeap, string::String, vec::Vec};
use core::cmp::Reverse;

// Invert GPT-2's reversible byte-to-visible-character alphabet. The control
// characters, space, non-breaking space and soft hyphen occupy U+100..143.
fn byte(c: char) -> Option<u8> {
    Some(match c as u32 {
        n @ (33..=126 | 161..=172 | 174..=255) => n as u8,
        n @ 256..=288 => (n - 256) as u8,
        n @ 289..=322 => (n - 289 + 127) as u8,
        323 => 173,
        _ => return None,
    })
}

fn newline(c: char) -> bool {
    matches!(c, '\r' | '\n')
}

// Qwen splits on Unicode general category Letter. Rust's Alphabetic also
// includes letter numbers and Other_Alphabetic (e.g. Thai vowel signs).
// Alternating inclusive starts and exclusive ends for Unicode 17.0.
// Reproduce with Python regex 2026.12.10 over the full scalar range:
// [x for m in regex.finditer(r'\p{Other_Alphabetic}+', ''.join(map(chr,
// range(0x110000)))) for x in m.span()]
fn letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    #[rustfmt::skip]
    const OTHER: &[u32] = &[
  0x0345, 0x0346, 0x0363, 0x0370, 0x05b0, 0x05be, 0x05bf, 0x05c0, 0x05c1, 0x05c3,
  0x05c4, 0x05c6, 0x05c7, 0x05ca, 0x0610, 0x061b, 0x064b, 0x0658, 0x0659, 0x0660,
  0x0670, 0x0671, 0x06d6, 0x06dd, 0x06e1, 0x06e5, 0x06e7, 0x06e9, 0x06ed, 0x06ee,
  0x0711, 0x0712, 0x0730, 0x0740, 0x07a6, 0x07b1, 0x0816, 0x0818, 0x081b, 0x0824,
  0x0825, 0x0828, 0x0829, 0x082d, 0x0897, 0x0898, 0x08d4, 0x08e0, 0x08e3, 0x08ea,
  0x08f0, 0x0904, 0x093a, 0x093c, 0x093e, 0x094d, 0x094e, 0x0950, 0x0955, 0x0958,
  0x0962, 0x0964, 0x0981, 0x0984, 0x09be, 0x09c5, 0x09c7, 0x09c9, 0x09cb, 0x09cd,
  0x09d7, 0x09d8, 0x09e2, 0x09e4, 0x0a01, 0x0a04, 0x0a3e, 0x0a43, 0x0a47, 0x0a49,
  0x0a4b, 0x0a4d, 0x0a51, 0x0a52, 0x0a70, 0x0a72, 0x0a75, 0x0a76, 0x0a81, 0x0a84,
  0x0abe, 0x0ac6, 0x0ac7, 0x0aca, 0x0acb, 0x0acd, 0x0ae2, 0x0ae4, 0x0afa, 0x0afd,
  0x0b01, 0x0b04, 0x0b3e, 0x0b45, 0x0b47, 0x0b49, 0x0b4b, 0x0b4d, 0x0b56, 0x0b58,
  0x0b62, 0x0b64, 0x0b82, 0x0b83, 0x0bbe, 0x0bc3, 0x0bc6, 0x0bc9, 0x0bca, 0x0bcd,
  0x0bd7, 0x0bd8, 0x0c00, 0x0c05, 0x0c3e, 0x0c45, 0x0c46, 0x0c49, 0x0c4a, 0x0c4d,
  0x0c55, 0x0c57, 0x0c62, 0x0c64, 0x0c81, 0x0c84, 0x0cbe, 0x0cc5, 0x0cc6, 0x0cc9,
  0x0cca, 0x0ccd, 0x0cd5, 0x0cd7, 0x0ce2, 0x0ce4, 0x0cf3, 0x0cf4, 0x0d00, 0x0d04,
  0x0d3e, 0x0d45, 0x0d46, 0x0d49, 0x0d4a, 0x0d4d, 0x0d57, 0x0d58, 0x0d62, 0x0d64,
  0x0d81, 0x0d84, 0x0dcf, 0x0dd5, 0x0dd6, 0x0dd7, 0x0dd8, 0x0de0, 0x0df2, 0x0df4,
  0x0e31, 0x0e32, 0x0e34, 0x0e3b, 0x0e4d, 0x0e4e, 0x0eb1, 0x0eb2, 0x0eb4, 0x0eba,
  0x0ebb, 0x0ebd, 0x0ecd, 0x0ece, 0x0f71, 0x0f84, 0x0f8d, 0x0f98, 0x0f99, 0x0fbd,
  0x102b, 0x1037, 0x1038, 0x1039, 0x103b, 0x103f, 0x1056, 0x105a, 0x105e, 0x1061,
  0x1062, 0x1065, 0x1067, 0x106e, 0x1071, 0x1075, 0x1082, 0x108e, 0x108f, 0x1090,
  0x109a, 0x109e, 0x1712, 0x1714, 0x1732, 0x1734, 0x1752, 0x1754, 0x1772, 0x1774,
  0x17b6, 0x17c9, 0x1885, 0x1887, 0x18a9, 0x18aa, 0x1920, 0x192c, 0x1930, 0x1939,
  0x1a17, 0x1a1c, 0x1a55, 0x1a5f, 0x1a61, 0x1a75, 0x1abf, 0x1ac1, 0x1acc, 0x1acf,
  0x1b00, 0x1b05, 0x1b35, 0x1b44, 0x1b80, 0x1b83, 0x1ba1, 0x1baa, 0x1bac, 0x1bae,
  0x1be7, 0x1bf2, 0x1c24, 0x1c37, 0x1dd3, 0x1df5, 0x24b6, 0x24ea, 0x2de0, 0x2e00,
  0xa674, 0xa67c, 0xa69e, 0xa6a0, 0xa802, 0xa803, 0xa80b, 0xa80c, 0xa823, 0xa828,
  0xa880, 0xa882, 0xa8b4, 0xa8c4, 0xa8c5, 0xa8c6, 0xa8ff, 0xa900, 0xa926, 0xa92b,
  0xa947, 0xa953, 0xa980, 0xa984, 0xa9b4, 0xa9c0, 0xa9e5, 0xa9e6, 0xaa29, 0xaa37,
  0xaa43, 0xaa44, 0xaa4c, 0xaa4e, 0xaa7b, 0xaa7e, 0xaab0, 0xaab1, 0xaab2, 0xaab5,
  0xaab7, 0xaab9, 0xaabe, 0xaabf, 0xaaeb, 0xaaf0, 0xaaf5, 0xaaf6, 0xabe3, 0xabeb,
  0xfb1e, 0xfb1f, 0x10376, 0x1037b, 0x10a01, 0x10a04, 0x10a05, 0x10a07, 0x10a0c, 0x10a10,
  0x10d24, 0x10d28, 0x10d69, 0x10d6a, 0x10eab, 0x10ead, 0x10ecb, 0x10ece, 0x10ef3, 0x10ef4,
  0x10ef5, 0x10ef6, 0x10ef7, 0x10ef9, 0x10efa, 0x10efd, 0x11000, 0x11003, 0x11038, 0x11046,
  0x11073, 0x11075, 0x11080, 0x11083, 0x110b0, 0x110b9, 0x110c2, 0x110c3, 0x11100, 0x11103,
  0x11127, 0x11133, 0x11145, 0x11147, 0x11180, 0x11183, 0x111b3, 0x111c0, 0x111ce, 0x111d0,
  0x1122c, 0x11235, 0x11237, 0x11238, 0x1123e, 0x1123f, 0x11241, 0x11242, 0x112df, 0x112e9,
  0x11300, 0x11304, 0x1133e, 0x11345, 0x11347, 0x11349, 0x1134b, 0x1134d, 0x11357, 0x11358,
  0x11362, 0x11364, 0x113b8, 0x113c1, 0x113c2, 0x113c3, 0x113c5, 0x113c6, 0x113c7, 0x113cb,
  0x113cc, 0x113ce, 0x11435, 0x11442, 0x11443, 0x11446, 0x114b0, 0x114c2, 0x115af, 0x115b6,
  0x115b8, 0x115bf, 0x115dc, 0x115de, 0x11630, 0x1163f, 0x11640, 0x11641, 0x116ab, 0x116b6,
  0x1171d, 0x1172b, 0x1182c, 0x11839, 0x11930, 0x11936, 0x11937, 0x11939, 0x1193b, 0x1193d,
  0x11940, 0x11941, 0x11942, 0x11943, 0x119d1, 0x119d8, 0x119da, 0x119e0, 0x119e4, 0x119e5,
  0x11a01, 0x11a0b, 0x11a35, 0x11a3a, 0x11a3b, 0x11a3f, 0x11a51, 0x11a5c, 0x11a8a, 0x11a98,
  0x11b60, 0x11b68, 0x11c2f, 0x11c37, 0x11c38, 0x11c3f, 0x11c92, 0x11ca8, 0x11ca9, 0x11cb7,
  0x11d31, 0x11d37, 0x11d3a, 0x11d3b, 0x11d3c, 0x11d3e, 0x11d3f, 0x11d42, 0x11d43, 0x11d44,
  0x11d47, 0x11d48, 0x11d8a, 0x11d8f, 0x11d90, 0x11d92, 0x11d93, 0x11d97, 0x11df0, 0x11df1,
  0x11ef3, 0x11ef7, 0x11f00, 0x11f02, 0x11f03, 0x11f04, 0x11f34, 0x11f3b, 0x11f3e, 0x11f41,
  0x1611e, 0x1612f, 0x16f4f, 0x16f50, 0x16f51, 0x16f88, 0x16f8f, 0x16f93, 0x16ff0, 0x16ff2,
  0x1bc9e, 0x1bc9f, 0x1e000, 0x1e007, 0x1e008, 0x1e019, 0x1e01b, 0x1e022, 0x1e023, 0x1e025,
  0x1e026, 0x1e02b, 0x1e08f, 0x1e090, 0x1e6e3, 0x1e6e4, 0x1e6e6, 0x1e6e7, 0x1e6ee, 0x1e6f0,
  0x1e6f5, 0x1e6f6, 0x1e947, 0x1e948, 0x1f130, 0x1f14a, 0x1f150, 0x1f16a, 0x1f170, 0x1f18a,
    ];
    c.is_alphabetic() && !c.is_numeric() && OTHER.partition_point(|&v| v <= c as u32) % 2 == 0
}

fn symbol(c: char) -> bool {
    !c.is_whitespace() && !letter(c) && !c.is_numeric()
}

// Match the alternatives of the Qwen2 pre-tokenizer in order. All offsets
// used to slice the input count UTF-8 bytes, including optional prefixes.
fn segment_len(input: &str) -> usize {
    let mut chars = input.chars();
    let Some(c) = chars.next() else { return 0 };
    if c == '\'' {
        for suffix in ["s", "t", "re", "ve", "m", "ll", "d"] {
            if chars
                .as_str()
                .get(..suffix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(suffix))
            {
                return 1 + suffix.len();
            }
        }
    }

    let mut end = c.len_utf8();
    if c.is_numeric() {
        return end;
    }
    let next = chars.clone().next();
    if letter(c) || (!newline(c) && next.is_some_and(letter)) {
        for ch in chars.take_while(|ch| letter(*ch)) {
            end += ch.len_utf8();
        }
        return end;
    }
    if symbol(c) || (c == ' ' && next.is_some_and(symbol)) {
        for ch in chars.take_while(|&ch| symbol(ch)) {
            end += ch.len_utf8();
        }
        for ch in input[end..].chars().take_while(|&ch| newline(ch)) {
            end += ch.len_utf8();
        }
        return end;
    }
    // A whitespace run ends at the last line break, or leaves its last
    // character for the next word if more text follows.
    let mut last_break = if newline(c) { end } else { 0 };
    let mut last = 0;
    for ch in chars.take_while(|ch| ch.is_whitespace()) {
        last = end;
        end += ch.len_utf8();
        if newline(ch) {
            last_break = end;
        }
    }
    if last_break != 0 {
        last_break
    } else if last != 0 && end < input.len() {
        last
    } else {
        end
    }
}

struct Piece {
    id: u32,
    prev: usize,
    next: usize,
}

// Lower rank wins. Among identical pairs the leftmost occurrence wins.
type Queue = BinaryHeap<Reverse<(u32, usize, usize)>>;

pub(super) struct QwenBpe<'a> {
    tokens: Vec<&'a str>,
    bytes: [u32; 256],
    special: Vec<usize>,
    // Sorted (left ID, right ID, merge rank, result ID).
    pairs: Vec<(u32, u32, u32, u32)>,
}

impl<'a> QwenBpe<'a> {
    pub(super) fn new(tokens: Vec<&'a str>, merges: Vec<&'a str>, types: Vec<u32>) -> Result<Self> {
        if tokens.len() != types.len()
            || tokens.len() >= u32::MAX as usize
            || merges.len() > u32::MAX as usize
        {
            return Err("invalid Qwen vocabulary sizes");
        }
        let mut bytes = [u32::MAX; 256];
        let mut special = Vec::new();
        // Keep only integer IDs in the long-lived index. All strings are
        // borrowed from the GGUF, including during dictionary construction.
        let mut dictionary = Vec::with_capacity(tokens.len());
        for (i, (&token, &kind)) in tokens.iter().zip(&types).enumerate() {
            if kind == 5 {
                continue; // GGUF padding
            }
            if token.is_empty() || token.len() > 4096 {
                return Err("invalid Qwen token length");
            }
            match kind {
                1 => {
                    let mut chars = token.chars();
                    let b = chars
                        .next()
                        .and_then(byte)
                        .ok_or("invalid Qwen byte token")?;
                    if chars.as_str().is_empty() {
                        bytes[b as usize] = i as u32;
                    } else if chars.any(|c| byte(c).is_none()) {
                        return Err("invalid Qwen byte alphabet");
                    }
                    dictionary.push((token, i as u32));
                }
                3 | 4 => special.push(i),
                _ => return Err("unsupported Qwen token type"),
            }
        }
        if bytes.contains(&u32::MAX) {
            return Err("incomplete Qwen byte alphabet");
        }
        special.sort_unstable_by_key(|&i| (Reverse(tokens[i].len()), tokens[i]));
        if special.windows(2).any(|p| tokens[p[0]] == tokens[p[1]]) {
            return Err("duplicate Qwen special token");
        }
        dictionary.sort_unstable();
        if dictionary.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err("duplicate Qwen token");
        }
        let lookup = |key: &str| {
            dictionary
                .binary_search_by(|(token, _)| (*token).cmp(key))
                .map(|i| dictionary[i].1)
                .map_err(|_| "unknown Qwen merge token")
        };
        let mut joined = String::new();
        let mut pairs = Vec::with_capacity(merges.len());
        for (rank, merge) in merges.into_iter().enumerate() {
            let (left, right) = merge.split_once(' ').ok_or("malformed Qwen merge")?;
            if merge.len() > 4097 {
                return Err("oversized Qwen merge");
            }
            joined.clear();
            joined.push_str(left);
            joined.push_str(right);
            pairs.push((lookup(left)?, lookup(right)?, rank as u32, lookup(&joined)?));
        }
        pairs.sort_unstable();
        if pairs
            .windows(2)
            .any(|p| (p[0].0, p[0].1) == (p[1].0, p[1].1))
        {
            return Err("duplicate Qwen merge");
        }
        Ok(Self {
            tokens,
            bytes,
            special,
            pairs,
        })
    }

    fn enqueue(&self, pieces: &[Piece], left: usize, queue: &mut Queue) {
        let Some(a) = pieces.get(left) else { return };
        let Some(b) = pieces.get(a.next) else { return };
        if let Ok(i) = self
            .pairs
            .binary_search_by_key(&(a.id, b.id), |p| (p.0, p.1))
        {
            queue.push(Reverse((self.pairs[i].2, left, i)));
        }
    }

    fn segment(
        &self,
        text: &str,
        pieces: &mut Vec<Piece>,
        queue: &mut Queue,
        ids: &mut Vec<usize>,
    ) {
        pieces.clear();
        pieces.extend(text.bytes().enumerate().map(|(i, b)| Piece {
            id: self.bytes[b as usize],
            prev: i.wrapping_sub(1),
            next: i + 1,
        }));
        for i in 0..pieces.len() {
            self.enqueue(pieces, i, queue);
        }
        while let Some(Reverse((_, left, index))) = queue.pop() {
            let (a, b, _, result) = self.pairs[index];
            let right = pieces[left].next;
            // A merge on either side invalidates outstanding candidates.
            if pieces[left].id != a || pieces.get(right).is_none_or(|p| p.id != b) {
                continue;
            }
            let after = pieces[right].next;
            pieces[left].id = result;
            pieces[left].next = after;
            pieces[right].id = u32::MAX;
            if let Some(p) = pieces.get_mut(after) {
                p.prev = left;
            }
            self.enqueue(pieces, pieces[left].prev, queue);
            self.enqueue(pieces, left, queue);
        }
        let mut i = 0;
        while let Some(piece) = pieces.get(i) {
            ids.push(piece.id as usize);
            i = piece.next;
        }
    }

    pub(super) fn encode(&self, text: &str) -> Result<Vec<usize>> {
        self.tokenize(text, true)
    }

    /// Encode untrusted message contents without interpreting chat delimiters.
    pub(super) fn encode_plain(&self, text: &str) -> Result<Vec<usize>> {
        self.tokenize(text, false)
    }

    fn tokenize(&self, mut text: &str, parse_special: bool) -> Result<Vec<usize>> {
        if text.is_empty() || text.len() > 1024 * 1024 {
            return Err("empty or oversized Qwen prompt");
        }
        let mut ids = Vec::new();
        let mut pieces = Vec::new();
        let mut queue = BinaryHeap::new();
        while !text.is_empty() {
            // Match control and user-defined symbols before ordinary BPE,
            // preferring the longest symbol at each position.
            let marker = if parse_special {
                text.char_indices().find_map(|(at, _)| {
                    self.special
                        .iter()
                        .copied()
                        .find(|&id| text[at..].starts_with(self.tokens[id]))
                        .map(|id| (at, id))
                })
            } else {
                None
            };
            let mut plain = &text[..marker.map_or(text.len(), |(at, _)| at)];
            while !plain.is_empty() {
                let (piece, rest) = plain.split_at(segment_len(plain));
                self.segment(piece, &mut pieces, &mut queue, &mut ids);
                plain = rest;
            }
            let Some((at, id)) = marker else { break };
            ids.push(id);
            text = &text[at + self.tokens[id].len()..];
        }
        Ok(ids)
    }

    pub(super) fn decode(&self, ids: &[usize]) -> String {
        let mut data = Vec::new();
        for &id in ids {
            let token = self.tokens[id];
            if self.special.contains(&id) {
                data.extend_from_slice(token.as_bytes());
            } else {
                data.extend(token.chars().filter_map(byte));
            }
        }
        // A Unicode scalar can span multiple tokens.
        String::from_utf8_lossy(&data).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    // Model-free vocabulary with one symbol per byte. IDs intentionally
    // equal byte values rather than the GPT-2 file's dictionary order.
    fn alphabet() -> Vec<String> {
        (0..256)
            .map(|b| {
                let code = match b {
                    0..=32 => 256 + b,
                    127..=160 => 289 + (b - 127),
                    173 => 323,
                    _ => b,
                };
                String::from(char::from_u32(code).unwrap())
            })
            .collect()
    }

    fn vocab<'a>(base: &'a [String], extra: &[&'a str], merges: &[&'a str]) -> QwenBpe<'a> {
        let tokens: Vec<_> = base
            .iter()
            .map(String::as_str)
            .chain(extra.iter().copied())
            .collect();
        let types = vec![1; tokens.len()];
        QwenBpe::new(tokens, merges.to_vec(), types).unwrap()
    }

    #[test]
    fn byte_alphabet_preserves_multibyte_boundaries() {
        let alphabet = alphabet();
        let tokenizer = vocab(&alphabet, &[], &[]);
        let s = "Grüße\t世界 ☕️\n\0🦀";
        let ids = tokenizer.encode(s).unwrap();
        assert_eq!(ids, s.bytes().map(usize::from).collect::<Vec<_>>());
        assert_eq!(tokenizer.decode(&ids), s);
        assert_eq!(tokenizer.decode(&[0xe4, 0xb8]), "�");
        assert!(tokenizer.encode("").is_err());
    }

    #[test]
    fn rank_then_leftmost_and_stale_neighbors() {
        let alphabet = alphabet();
        let tokenizer = vocab(
            &alphabet,
            &["aa", "bc", "ab", "abc", "aaabc"],
            &["a a", "b c", "a b", "a bc", "aa abc"],
        );
        assert_eq!(tokenizer.encode("aaa").unwrap(), [256, 97]);
        assert_eq!(tokenizer.encode("abc").unwrap(), [259]);
        assert_eq!(tokenizer.encode("aaabc").unwrap(), [260]);
    }

    #[test]
    fn split_preserves_contractions_digits_line_breaks_and_unicode_categories() {
        let mut s = "I've y'LL  Maß43+世界?!\r\n\t  hi\n  \r\nสวัสดี  ";
        let mut got = Vec::new();
        while !s.is_empty() {
            let (piece, rest) = s.split_at(segment_len(s));
            got.push(piece);
            s = rest;
        }
        assert_eq!(
            got,
            [
                "I",
                "'ve",
                " y",
                "'LL",
                " ",
                " Maß",
                "4",
                "3",
                "+世界",
                "?!\r\n",
                "\t ",
                " hi",
                "\n  \r\n",
                "สว",
                "ัสด",
                "ี",
                "  "
            ]
        );
        let alphabet = alphabet();
        let tokenizer = vocab(&alphabet, &["Ġt", "43"], &["Ġ t", "4 3"]);
        assert_eq!(tokenizer.encode(" t43").unwrap(), [256, 52, 51]);
    }

    #[test]
    fn plain_text_cannot_supply_control_ids() {
        let alphabet = alphabet();
        let mut tokens: Vec<_> = alphabet.iter().map(String::as_str).collect();
        tokens.extend(["<|im", "<|im_end|>", "<tool_call>", "[PAD]"]);
        let mut types = vec![1; 256];
        types.extend([3, 3, 4, 5]);
        let tokenizer = QwenBpe::new(tokens, Vec::new(), types).unwrap();
        let s = "a<|im_end|><tool_call>b";
        let parsed = tokenizer.encode(s).unwrap();
        assert_eq!(parsed, [97, 257, 258, 98]);
        assert_eq!(tokenizer.decode(&parsed), s);
        let plain = tokenizer.encode_plain(s).unwrap();
        assert!(plain.iter().all(|&id| id < 256));
        assert_eq!(tokenizer.decode(&plain), s);
        assert_eq!(tokenizer.encode("[PAD]").unwrap().len(), 5);
    }

    #[test]
    fn reject_invalid_vocab_and_merges() {
        let alphabet = alphabet();
        let mut tokens: Vec<_> = alphabet.iter().map(String::as_str).collect();
        assert!(QwenBpe::new(tokens.clone(), vec!["a b"], vec![1; 256]).is_err());
        assert!(QwenBpe::new(tokens.clone(), vec![], vec![1; 255]).is_err());
        tokens.push("ab");
        assert!(QwenBpe::new(tokens.clone(), vec!["a b", "a b"], vec![1; 257]).is_err());
        tokens[0] = tokens[1];
        assert!(QwenBpe::new(tokens, vec![], vec![1; 257]).is_err());
    }
}
