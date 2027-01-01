// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Languages: RTF has the numbers of Windows, documents have names.

const KNOWN: [(i32, &str); 52] = [
    (1025, "ar-SA"), (1026, "bg-BG"), (1027, "ca-ES"), (1028, "zh-TW"), (1029, "cs-CZ"), (1030, "da-DK"),
    (1031, "de-DE"), (2055, "de-CH"), (3079, "de-AT"), (4103, "de-LU"), (1032, "el-GR"), (1033, "en-US"),
    (2057, "en-GB"), (3081, "en-AU"), (4105, "en-CA"), (6153, "en-IE"), (1034, "es-ES"), (3082, "es-ES"),
    (2058, "es-MX"), (11274, "es-AR"), (1061, "et-EE"), (1069, "eu-ES"), (1035, "fi-FI"), (1036, "fr-FR"),
    (2060, "fr-BE"), (3084, "fr-CA"), (4108, "fr-CH"), (1037, "he-IL"), (1081, "hi-IN"), (1050, "hr-HR"),
    (1038, "hu-HU"), (1057, "id-ID"), (1039, "is-IS"), (1040, "it-IT"), (2064, "it-CH"), (1041, "ja-JP"),
    (1042, "ko-KR"), (1063, "lt-LT"), (1062, "lv-LV"), (1044, "nb-NO"), (1043, "nl-NL"), (2067, "nl-BE"),
    (2068, "nn-NO"), (1045, "pl-PL"), (1046, "pt-BR"), (2070, "pt-PT"), (1048, "ro-RO"), (1049, "ru-RU"),
    (1051, "sk-SK"), (1053, "sv-SE"), (1055, "tr-TR"), (2052, "zh-CN"),
];

pub fn name(number: i32) -> &'static str {
    KNOWN.iter().find(|l| l.0 == number).map_or("", |l| l.1)
}

/// A language alone, such as "de", takes its first region.
pub fn number(name: &str) -> Option<i32> {
    let exact = KNOWN.iter().find(|l| l.1.eq_ignore_ascii_case(name));
    let near = || KNOWN.iter().find(|l| name.len() == 2 && l.1[..2].eq_ignore_ascii_case(name));
    exact.or_else(near).map(|l| l.0)
}
