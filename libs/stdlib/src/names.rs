//! Names of folders and programs as a person reads them. The names on the
//! drive are English in every language, only what is shown gets translated.

use alloc::string::String;

/// The text to translate for the folder `name` in `dir`, or `None` if the
/// name belongs to the user and stays as it is.
pub fn key<'a>(dir: &str, name: &'a str) -> Option<&'a str> {
    let dir = dir.trim_end_matches('/');
    if dir == "/Applications" || dir.starts_with("/Applications/") {
        if let Some(program) = name.strip_suffix(".app") {
            return Some(match program {
                // Their bundles have older names.
                "anysonar" => "anySonar",
                "anyzilla" => "anyZilla",
                "LXE Manager" if dir == "/Applications/Management" => "Linux Manager",
                "LXE Shell" if dir == "/Applications/Management" => "Linux Shell",
                _ => program,
            });
        }
    }
    let known: &[&str] = match dir {
        "" => &["Applications", "Desktop", "Libraries", "System", "Users"],
        "/Applications" => &["Management"],
        _ if dir.strip_prefix("/Users/").is_some_and(|user| !user.contains('/')) => {
            &["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"]
        }
        _ => &[],
    };
    known.contains(&name).then_some(name)
}

/// Order of names in a list: capital letters and accents make no difference.
pub fn sort_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'â' | 'á' => key.push('a'),
            'ö' | 'ô' | 'ò' | 'ó' => key.push('o'),
            'ü' | 'û' | 'ù' | 'ú' => key.push('u'),
            'é' | 'è' | 'ê' | 'ë' => key.push('e'),
            'î' | 'ï' | 'ì' | 'í' => key.push('i'),
            'ç' => key.push('c'),
            'ß' => key.push_str("ss"),
            c => key.push(c),
        }
    }
    key
}
