//! The language of the desktop as macOS programs read it.
use alloc::{format, string::String};

/// The locale for a language of anyOS, like "de_DE" for "de". A name with a
/// country stays as it is.
pub fn locale(language: &str) -> String {
    let language = language.split(['.', '@']).next().unwrap_or("");
    if language.contains('_') {
        return language.into();
    }
    let country = match language {
        "" | "en" | "C" | "POSIX" => return "en_US".into(),
        // Hardly any program is translated into Swiss German. German fits.
        "gsw" => return "de_CH".into(),
        "cs" => "CZ", "da" => "DK", "el" => "GR", "ja" => "JP", "ko" => "KR", "sv" => "SE", "uk" => "UA", "zh" => "CN",
        _ => return format!("{}_{}", language, language.to_uppercase()),
    };
    format!("{}_{}", language, country)
}

#[cfg(test)]
mod tests {
    use super::locale;

    #[test]
    fn languages_become_locales() {
        for (language, expected) in [
            ("en", "en_US"), ("", "en_US"), ("C", "en_US"), ("de", "de_DE"), ("fr", "fr_FR"), ("it", "it_IT"),
            ("es", "es_ES"), ("pl", "pl_PL"), ("gsw", "de_CH"), ("ja", "ja_JP"), ("pt_BR", "pt_BR"), ("de_AT.UTF-8", "de_AT"),
        ] {
            assert_eq!(locale(language), expected, "{language}");
        }
    }
}
