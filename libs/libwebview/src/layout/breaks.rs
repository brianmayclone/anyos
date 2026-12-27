//! Soft wrap opportunities inside words (CSS Text 3, section 5; UAX #14).

const ZERO_WIDTH_SPACE: char = '\u{200b}';

/// The parts of a word between which a line may end.
pub(super) fn parts(word: &str) -> impl Iterator<Item = &str> {
    let mut rest = word;
    // Nearly all words are plain letters.
    let whole = word.bytes().all(|b| b.is_ascii() && !matches!(b, b'-' | b'?'));
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut end = rest.len();
        if !whole {
            let mut before = None;
            for (at, after) in rest.char_indices() {
                if before.is_some_and(|before| may_break(before, after)) {
                    end = at;
                    break;
                }
                before = Some(after);
            }
        }
        let (part, tail) = rest.split_at(end);
        rest = tail;
        Some(part)
    })
    .map(|part| part.trim_end_matches(ZERO_WIDTH_SPACE))
    .filter(|part| !part.is_empty())
}

pub(super) fn may_break(before: char, after: char) -> bool {
    let word = |c: char| c.is_alphanumeric();
    match before {
        ZERO_WIDTH_SPACE => return after != ZERO_WIDTH_SPACE,
        '-' => return word(after) || matches!(after, '(' | '-'),
        '?' | '\u{2013}' | '\u{2026}' => return word(after),
        '\u{2014}' => return after != '\u{2014}' && !closes(after),
        _ => {}
    }
    if after == '\u{2014}' {
        return !opens(before);
    }
    (ideograph(before) || ideograph(after)) && !opens(before) && !closes(after) && !joins(before) && !joins(after)
}

/// Characters of scripts that write without spaces.
fn ideograph(c: char) -> bool {
    matches!(c as u32, 0x2e80..=0xabff | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffef | 0x20000..=0x3ffff)
        // Hangul syllables wrap like ideographs unless `keep-all` is set.
        || matches!(c as u32, 0xac00..=0xd7af)
}

fn joins(c: char) -> bool {
    matches!(c, '\u{a0}' | '\u{202f}' | '\u{2060}' | '\u{feff}' | '\u{200d}')
}

fn opens(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '“' | '‘' | '„' | '«' | '「' | '『' | '（' | '［' | '｛' | '〈' | '《' | '【' | '〔')
}

/// Must not begin a line.
fn closes(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '”' | '’' | '»' | '!' | '?' | ',' | '.' | ':' | ';' | '%' | '…'
        | '」' | '』' | '）' | '］' | '｝' | '〉' | '》' | '】' | '〕' | '、' | '。' | '，' | '．' | '：' | '；' | '！' | '？'
        | '・' | 'ー' | '々' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'っ' | 'ゃ' | 'ゅ' | 'ょ' | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' | 'ッ' | 'ャ' | 'ュ' | 'ョ')
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    #[test]
    fn words_break_where_other_browsers_break_them() {
        for expected in ["ab-|cd", "12-|34", "-|-|ab", "a-|b-|c", "ab/cd", "http://ab.de/cd", "ab?|cd", "ab|—|cd", "ab–|cd",
            "ab.cd", "(ab)-|cd", "ab-|(cd)", "ab-“cd”", "ü-|ä", "日|本|語", "ab|日|本", "「日|本」|。語", "ab…|cd", "ab-", "ab_cd"]
        {
            let word = expected.replace('|', "");
            // A closing mark stays with the character before it.
            let expected = expected.replace("」|。", "」。").replace("。語", "。|語");
            assert_eq!(super::parts(&word).collect::<Vec<_>>().join("|"), expected);
        }
        assert_eq!(super::parts("ab\u{200b}cd").collect::<Vec<_>>(), ["ab", "cd"]);
    }
}
