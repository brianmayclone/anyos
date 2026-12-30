//! Rules for the names of accounts and the password hint. The kernel and
//! the programs ask the same ones.
use alloc::string::String;

/// The kernel keeps names in 32 bytes and full names in 64, both ending with 0.
pub const NAME_MAX: usize = 31;
pub const FULL_MAX: usize = 63;

/// Names of the system, and folders in `/Users` that belong to everybody or
/// that Windows programs expect there.
const RESERVED: [&str; 10] = [
    "root", "system", "users", "shared", "default", "public", "nobody", "windows-setup", "driver-visit", "lxe-admin",
];

/// A name that fits in `/System/users/passwd`, in a path and in a terminal.
pub fn valid(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=NAME_MAX).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[b.len() - 1].is_ascii_alphanumeric()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(c))
        && !name.contains("..")
}

pub fn reserved(name: &str) -> bool {
    RESERVED.iter().any(|r| r.eq_ignore_ascii_case(name)) || device(name)
}

/// Windows programs take such a name for a device, also with an ending, and
/// would not reach the folder of the account.
fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    let port = |kind: &str| {
        stem.len() == 4 && stem.is_char_boundary(3) && stem[..3].eq_ignore_ascii_case(kind) && matches!(stem.as_bytes()[3], b'1'..=b'9')
    };
    ["con", "prn", "aux", "nul"].iter().any(|d| d.eq_ignore_ascii_case(stem)) || port("com") || port("lpt")
}

/// The fields of the database end with a colon, its records with a new line.
pub fn valid_full(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= FULL_MAX && !name.chars().any(|c| c == ':' || c.is_control())
}

/// The letters that stand for `c` in a name. Empty if there are none.
fn plain(c: char) -> &'static str {
    match c {
        'ä' | 'æ' => "ae",
        'ö' | 'ø' | 'œ' => "oe",
        'ü' => "ue",
        'ß' => "ss",
        'þ' => "th",
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ĕ' => "e",
        'ğ' | 'ģ' | 'ĝ' | 'ġ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
        'ķ' => "k",
        'ł' | 'ľ' | 'ĺ' | 'ļ' => "l",
        'ñ' | 'ń' | 'ň' | 'ņ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ō' | 'ő' => "o",
        'ř' | 'ŕ' => "r",
        'ś' | 'š' | 'ş' | 'ș' => "s",
        'ť' | 'ţ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "",
    }
}

fn add(out: &mut String, text: &str) {
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else {
            out.push_str(plain(c));
        }
    }
}

/// A name made from first and last name that `taken` does not refuse. Empty if
/// none of the letters can be written this way: then the user chooses one.
pub fn suggest(first: &str, last: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut base = String::new();
    add(&mut base, first);
    let dot = base.len();
    add(&mut base, last);
    if dot > 0 && dot < base.len() {
        base.insert(dot, '.');
        if device(&base) {
            base.remove(dot);
        }
    }
    let start = base.find(|c: char| c.is_ascii_lowercase()).unwrap_or(base.len());
    let base = &base[start..];
    if base.is_empty() {
        return String::new();
    }
    let free = |name: &str| valid(name) && !reserved(name) && !taken(name);
    // Room for a number of two digits
    let cut = |len: usize| base[..base.len().min(len)].trim_end_matches('.');
    if free(cut(NAME_MAX)) {
        return String::from(cut(NAME_MAX));
    }
    (2..100)
        .map(|n| alloc::format!("{}{}", cut(NAME_MAX - 2), n))
        .find(|name| free(name))
        .unwrap_or_default()
}

/// Whether the hint gives the password away. It does not matter how the
/// letters are written, or what stands between them.
pub fn hint_tells(hint: &str, password: &str) -> bool {
    let bare = |s: &str| -> String {
        s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    };
    let lower = |s: &str| -> String { s.chars().flat_map(char::to_lowercase).collect() };
    let word = bare(password);
    !password.is_empty()
        && (lower(hint).contains(&lower(password)) || (word.chars().count() >= 3 && bare(hint).contains(&word)))
}
