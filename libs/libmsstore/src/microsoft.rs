//! Microsoft Store catalog responses. The first version supplies the terms
//! and installer candidates. Store-only products have no downloadable file.

use crate::{Installer, Product, Registration};
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

// The JSON reader descends recursively and replaces duplicate object fields.
// Bound both nesting and allocations before parsing, then reject lost fields.
fn parse(bytes: &[u8], limit: usize) -> Option<Value> {
    if bytes.len() > limit {
        return None;
    }
    let mut fields = [0usize; 16];
    let mut depth = 0usize;
    let mut keys = 0usize;
    let mut items = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for &byte in bytes {
        if quoted {
            if byte < 32 {
                return None;
            }
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'{' | b'[' => {
                *fields.get_mut(depth)? = 0;
                depth += 1;
                items += 1;
            }
            b'}' | b']' => depth = depth.checked_sub(1)?,
            b':' => {
                let count = fields.get_mut(depth.checked_sub(1)?)?;
                *count += 1;
                if *count > 128 {
                    return None;
                }
                keys += 1;
            }
            b',' => items += 1,
            _ => {}
        }
        if items > 32768 {
            return None;
        }
    }
    if quoted || depth != 0 {
        return None;
    }
    let value = Value::parse(core::str::from_utf8(bytes).ok()?).ok()?;
    fn key_count(v: &Value) -> usize {
        if let Some(obj) = v.as_object() {
            obj.len() + obj.values().map(key_count).sum::<usize>()
        } else if let Some(arr) = v.as_array() {
            arr.iter().map(key_count).sum()
        } else {
            0
        }
    }
    (key_count(&value) == keys).then_some(value)
}

pub fn valid_id(id: &str) -> bool {
    ((id.len() == 14 && id.starts_with("XP")) || (id.len() == 12 && id.starts_with('9')))
        && id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

pub fn search(bytes: &[u8]) -> Option<Vec<String>> {
    let root = parse(bytes, 128 * 1024)?;
    let mut result = Vec::new();
    for row in root["Data"].as_array()? {
        let Some(id) = row["PackageIdentifier"].as_str() else {
            continue;
        };
        if valid_id(id) && !result.iter().any(|seen| seen == id) {
            result.push(String::from(id));
            if result.len() == 5 {
                break;
            }
        }
    }
    Some(result)
}

fn plain(text: &str, max: usize) -> Option<&str> {
    if text.len() > max
        || text.trim().is_empty()
        || text.chars().any(|c| {
            c.is_control()
                || matches!(c, '<' | '>' | '|' | '\u{061c}' | '\u{200b}'..='\u{200f}'
          | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
    {
        return None;
    }
    Some(text.trim())
}

// Use only ordinary public DNS names, standard HTTPS and literal paths.
// No credentials, ports, IP literals, fragments or encoded path separators.
pub(crate) fn https(url: &str) -> Option<&str> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    if url.len() > 2048
        || host.len() > 253
        || !host.contains('.')
        || !host
            .rsplit('.')
            .next()?
            .bytes()
            .all(|c| c.is_ascii_alphabetic())
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || (!path.is_empty()
            && path
                .strip_suffix('/')
                .unwrap_or(path)
                .split('/')
                .any(|part| matches!(part, "" | "." | "..")))
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~+/".contains(&c))
    {
        return None;
    }
    Some(url)
}

fn terms(locale: &Value, id: &str) -> Option<String> {
    let license = locale["License"].as_str()?;
    let mut text =
        if id.starts_with('9') && license == format!("ms-windows-store://pdp/?ProductId={id}") {
            String::new()
        } else {
            // Some publishers supply the licence text itself.
            if license.split_ascii_whitespace().next()?.contains("://") {
                String::from(https(license)?)
            } else {
                let text = license.replace(['\r', '\n'], " ");
                String::from(plain(&text, 4096)?)
            }
        };
    const AGE: u8 = 64;
    let mut seen = 0u8;
    for agreement in locale["Agreements"].as_array()? {
        let label = agreement["AgreementLabel"].as_str()?;
        let (bit, required) = match label {
            "Category" => (1, None),
            "Age Ratings" => (AGE, None),
            "Pricing" => (2, Some("Free")),
            "Free Trial" => (4, Some("No")),
            "Terms of Transaction" => (
                8,
                Some("https://aka.ms/microsoft-store-terms-of-transaction"),
            ),
            "Seizure Warning" => (16, Some("https://aka.ms/microsoft-store-seizure-warning")),
            "Store License Terms" => (32, Some("https://aka.ms/microsoft-store-license")),
            _ => return None,
        };
        if seen & bit != 0 {
            return None;
        }
        seen |= bit;
        let value = if bit < 8 || bit == AGE {
            if !agreement["AgreementUrl"].is_null() {
                return None;
            }
            plain(agreement["Agreement"].as_str()?, 128)?
        } else {
            if !agreement["Agreement"].is_null() {
                return None;
            }
            agreement["AgreementUrl"].as_str()?
        };
        // Optional age metadata never substitutes for pricing or terms.
        if bit == AGE
            && (!value.bytes().all(|c| c.is_ascii_digit())
                || value.len() > 2
                || value.parse::<u8>().ok()? > 18)
        {
            return None;
        }
        if required.is_some_and(|expected| expected != value) {
            return None;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(label);
        text.push_str(": ");
        text.push_str(value);
    }
    (seen & 62 == 62).then_some(text)
}

pub(crate) fn valid_market(market: &str) -> bool {
    market.len() == 2 && market.bytes().all(|c| c.is_ascii_uppercase())
}

fn available(entry: &Value, market: &str) -> bool {
    let markets = &entry["Markets"];
    let Some(allowed) = markets["AllowedMarkets"].as_array() else {
        return false;
    };
    allowed.iter().all(|v| v.as_str().is_some_and(valid_market))
        && allowed.iter().any(|v| v.as_str() == Some(market))
        && (markets["ExcludedMarkets"].is_null()
            || markets["ExcludedMarkets"]
                .as_array()
                .is_some_and(|excluded| {
                    excluded
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| valid_market(s) && s != market))
                }))
}

// The catalog request supplies a market, not a language. Prefer a matching
// region, then its usual language where known, then English or a neutral file.
fn locale_rank(locale: &str, market: &str) -> u8 {
    let language = match market {
        "DE" | "AT" | "CH" => "de",
        "FR" => "fr",
        "ES" | "MX" => "es",
        "PT" | "BR" => "pt",
        "IT" => "it",
        "NL" => "nl",
        "PL" => "pl",
        "JP" => "ja",
        _ => "en",
    };
    let mut parts = locale.split('-');
    let lang = parts.next().unwrap_or("");
    let region = parts.any(|part| part.eq_ignore_ascii_case(market));
    if lang.eq_ignore_ascii_case(language) {
        if region {
            0
        } else if lang == locale {
            1
        } else {
            2
        }
    } else if region {
        3
    } else if lang.eq_ignore_ascii_case("en") || locale.is_empty() {
        4
    } else {
        5
    }
}

// Never merge partial records or borrow identity from a different architecture.
fn registration(entry: &Value) -> Option<Registration> {
    let [row] = entry["AppsAndFeaturesEntries"].as_array()?.as_slice() else {
        return None;
    };
    if let Some(kind) = row.as_object()?.get("InstallerType") {
        if kind.as_str()? != entry["InstallerType"].as_str()? {
            return None;
        }
    }
    let field = |key: &str| {
        let value = row[key].as_str()?;
        (plain(value, 128)? == value).then_some(value)
    };
    let code = field("ProductCode")?;
    if matches!(code, "." | "..") || code.contains(['/', '\\']) {
        return None;
    }
    Some(Registration {
        name: field("DisplayName")?.into(),
        version: field("DisplayVersion")?.into(),
        publisher: field("Publisher")?.into(),
        code: code.into(),
    })
}

fn candidate(entry: &Value, market: &str) -> Option<((u8, u8), Installer, u64)> {
    if !available(entry, market) || entry["DownloadCommandProhibited"].as_bool()? {
        return None;
    }
    let arch = entry["Architecture"].as_str()?;
    let rank = match arch {
        "x64" => 0,
        "x86" => 1,
        _ => return None,
    };
    let scope = match entry.as_object()?.get("Scope") {
        None => "unknown",
        Some(s) => s.as_str()?,
    };
    let locale = match entry.as_object()?.get("InstallerLocale") {
        None => "",
        Some(l) => l.as_str()?,
    };
    let size = match entry.as_object()?.get("InstallerSize") {
        None => 0,
        Some(Value::Number(anyos_std::json::Number::Int(n)))
            if (1..=crate::store_http::MAX_FILE as i64).contains(n) =>
        {
            *n as u64
        }
        _ => return None,
    };
    let switches = &entry["InstallerSwitches"];
    let silent = if switches.is_null() {
        ""
    } else {
        match switches.as_object()?.get("Silent") {
            Some(s) => s.as_str()?,
            None => "",
        }
    };
    let installer = Installer {
        url: entry["InstallerUrl"].as_str()?.into(),
        sha256: entry["InstallerSha256"].as_str()?.to_ascii_lowercase(),
        arch: arch.into(),
        kind: entry["InstallerType"].as_str()?.into(),
        scope: scope.into(),
        locale: locale.into(),
        silent: silent.into(),
        registration: registration(entry),
    };
    if !crate::valid_installer(&installer) {
        return None;
    }
    Some(((rank, locale_rank(locale, market)), installer, size))
}

pub fn manifest(id: &str, market: &str, bytes: &[u8]) -> Option<Product> {
    if !valid_id(id) || !valid_market(market) {
        return None;
    }
    let root = parse(bytes, 512 * 1024)?;
    let data = &root["Data"];
    if data["PackageIdentifier"].as_str()? != id {
        return None;
    }
    // Never fall back to an older version to get around current restrictions.
    let version = data["Versions"].as_array()?.first()?;
    let locale = &version["DefaultLocale"];
    let license = terms(locale, id)?;
    let category = locale["Agreements"]
        .as_array()?
        .iter()
        .find(|a| a["AgreementLabel"].as_str() == Some("Category"))
        .and_then(|a| a["Agreement"].as_str())
        .unwrap_or("");
    let name = plain(locale["PackageName"].as_str()?, 128)?.into();
    let publisher = plain(locale["Publisher"].as_str()?, 128)?.into();
    let summary = locale["ShortDescription"]
        .as_str()?
        .replace(['\n', '\r'], " ");
    let description = plain(&summary, 1024)?.into();
    let entries = version["Installers"].as_array()?;
    let (installer, size) = if id.starts_with("XP") {
        let (_, file, size) = entries
            .iter()
            .filter_map(|e| candidate(e, market))
            .min_by_key(|i| i.0)?;
        (Some(file), size)
    } else {
        if !entries.iter().any(|entry| {
            available(entry, market)
                && entry["InstallerType"].as_str() == Some("msstore")
                && entry["MSStoreProductIdentifier"].as_str() == Some(id)
        }) {
            return None;
        }
        (None, 0)
    };
    Some(Product {
        id: id.into(),
        name,
        publisher,
        description,
        license,
        installer,
        version: plain(version["PackageVersion"].as_str()?, 128)?.into(),
        website: locale["PublisherUrl"]
            .as_str()
            .and_then(https)
            .unwrap_or("")
            .into(),
        category: category.into(),
        source: "msstore".into(),
        size,
        ..Product::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) const ID: &str = "XP000000000001";
    pub(super) const SAMPLE: &str = r#"{"Data":{"PackageIdentifier":"XP000000000001","Versions":[{
      "PackageVersion":"1.0","DefaultLocale":{"PublisherUrl":"https://example.org/","PackageName":"Test","Publisher":"Example","ShortDescription":"Sample",
        "License":"https://example.org/license","Agreements":[
          {"AgreementLabel":"Category","Agreement":"Utilities"},{"AgreementLabel":"Pricing","Agreement":"Free"},
          {"AgreementLabel":"Free Trial","Agreement":"No"},
          {"AgreementLabel":"Terms of Transaction","AgreementUrl":"https://aka.ms/microsoft-store-terms-of-transaction"},
          {"AgreementLabel":"Seizure Warning","AgreementUrl":"https://aka.ms/microsoft-store-seizure-warning"},
          {"AgreementLabel":"Store License Terms","AgreementUrl":"https://aka.ms/microsoft-store-license"}]},
      "Installers":[{"InstallerType":"exe","Architecture":"x64","Scope":"user",
        "Markets":{"AllowedMarkets":["DE"]},"DownloadCommandProhibited":false,
        "InstallerSwitches":{"Silent":"/quiet"},"InstallerUrl":"https://example.org/setup.exe",
        "InstallerSha256":"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}]
    }]}}"#;

    #[test]
    fn microsoft_cached_setup_paths_bind_host_and_digest() {
        let host = "cdn.storeedgefd.dsx.mp.microsoft.com";
        let base = format!("https://{host}/eus2/cachedpackages");
        let guid = "12345678-1234-4567-89ab-0123456789ab";
        let digest = "abcdef0123456789".repeat(4);
        for (kind, url, wrong_suffix) in [
            ("exe", format!("{base}/{guid}_{digest}"), ".msi"),
            (
                "msi",
                format!("{base}/12345678/{guid}/{digest}/file"),
                ".exe",
            ),
        ] {
            let mut sample = SAMPLE.replace(
                r#""InstallerType":"exe""#,
                &format!(r#""InstallerType":"{kind}""#),
            );
            if kind == "msi" {
                sample = sample.replace(r#""Scope":"user","#, "");
            }
            let parse = |path: &str| {
                let data = sample.replace("https://example.org/setup.exe", path);
                manifest(ID, "DE", data.as_bytes()).and_then(|p| p.installer)
            };
            let installer = parse(&url).unwrap();
            assert_eq!(installer.url, url);
            assert_eq!(installer.kind, kind);
            assert_eq!(installer.sha256, digest);
            for bad in [
                url.replace(host, "cdn.storeedgefd.dsx.mp.microsoft.com.example.org"),
                url.replace(&digest, &"1".repeat(64)),
                url.replace(&digest, &digest[..63]),
                format!("{url}{wrong_suffix}"),
                format!("{url}.zip"),
                format!("{url}/extra"),
            ] {
                assert!(parse(&bad).is_none(), "{bad}");
            }
        }
    }

    #[test]
    fn installer_switches_must_match_the_package_type_before_download() {
        let msi = SAMPLE.replace("exe", "msi");
        assert!(manifest(ID, "DE", msi.as_bytes()).is_some());
        for flags in ["/S", "/VERYSILENT /SP-", "/SILENT"] {
            assert!(manifest(ID, "DE", msi.replace("/quiet", flags).as_bytes()).is_none());
        }
        assert!(manifest(ID, "DE", SAMPLE.replace("/quiet", "/qn").as_bytes()).is_none());
    }

    #[test]
    fn search_limits_distinct_store_ids() {
        let rows = [
            "XP/INVALID0000",
            "9abcdefghi12",
            ID,
            ID,
            "900000000001",
            "900000000002",
            "900000000003",
            "900000000004",
            "900000000005",
        ]
        .map(|id| format!(r#"{{"PackageIdentifier":"{id}"}}"#))
        .join(",");
        let ids = search(format!(r#"{{"Data":[{rows}]}}"#).as_bytes()).unwrap();
        assert_eq!(
            ids,
            [
                ID,
                "900000000001",
                "900000000002",
                "900000000003",
                "900000000004"
            ]
        );
    }

    #[test]
    fn empty_query_and_invalid_response_are_distinct() {
        assert!(search(br#"{"Data":[]}"#).unwrap().is_empty());
        assert!(search(br#"{"Data":null}"#).is_none());
        assert!(search(br#"{"Data":[],"Data":[]}"#).is_none());
    }

    #[test]
    fn architecture_precedes_language_and_market_exclusions_apply() {
        let (_, tail) = SAMPLE.split_once(r#""Installers":["#).unwrap();
        let entry = tail
            .strip_suffix("}]}}")
            .unwrap()
            .trim_end()
            .strip_suffix(']')
            .unwrap();
        let localized = |arch: &str, locale: &str| {
            entry
                .replace("x64", arch)
                .replace(r#""DE""#, r#""DE","US""#)
                .replace(
                    r#""Scope""#,
                    &format!(r#""InstallerLocale":"{locale}","Scope""#),
                )
        };
        let choices = [
            localized("x86", "de-DE"),
            localized("x64", "en-US"),
            localized("x64", "de"),
            localized("x64", "de-DE").replace(
                r#""AllowedMarkets""#,
                r#""ExcludedMarkets":["DE"],"AllowedMarkets""#,
            ),
        ];
        let files = SAMPLE.replace(entry, &choices.join(","));
        let de = manifest(ID, "DE", files.as_bytes())
            .unwrap()
            .installer
            .unwrap();
        assert_eq!(de.arch, "x64");
        assert_eq!(de.locale, "de");
        let us = manifest(ID, "US", files.as_bytes())
            .unwrap()
            .installer
            .unwrap();
        assert_eq!(us.locale, "en-US");
        assert!(manifest(ID, "DEU", files.as_bytes()).is_none());
        assert!(manifest(ID, "AT", files.as_bytes()).is_none());
    }

    #[test]
    fn skip_oversized_setup_before_ranking() {
        let at_limit = SAMPLE.replace(
            r#""Architecture""#,
            r#""InstallerSize":536870912,"Architecture""#,
        );
        assert_eq!(manifest(ID, "DE", at_limit.as_bytes()).unwrap().size, 512 * 1024 * 1024);
        let too_big = SAMPLE.replace(
            r#""Architecture""#,
            r#""InstallerSize":536870913,"Architecture""#,
        );
        assert!(manifest(ID, "DE", too_big.as_bytes()).is_none());
        let choices=too_big.replace(r#""Installers":["#,r#""Installers":[{"InstallerType":"exe","Architecture":"x86","InstallerSize":123,"Scope":"user","Markets":{"AllowedMarkets":["DE"]},"DownloadCommandProhibited":false,"InstallerUrl":"https://example.org/setup.exe","InstallerSha256":"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"},"#);
        let p = manifest(ID, "DE", choices.as_bytes()).unwrap();
        assert_eq!(p.size, 123);
        assert_eq!(p.installer.unwrap().arch, "x86");
    }

    #[test]
    fn publisher_text_and_machine_scope_are_preserved() {
        let file = SAMPLE
            .replace(
                "https://example.org/license",
                r"Free licence.\nSee https://example.org/",
            )
            .replace("user", "machine")
            .replace("/quiet", "/VERYSILENT /SP-");
        let product = manifest(ID, "DE", file.as_bytes()).unwrap();
        assert!(product
            .license
            .starts_with("Free licence. See https://example.org/"));
        let installer = product.installer.unwrap();
        assert_eq!(installer.scope, "machine");
        assert_eq!(installer.silent, "/VERYSILENT /SP-");
        let missing = SAMPLE.replace(r#""Scope":"user","#, "");
        assert_eq!(
            manifest(ID, "DE", missing.as_bytes())
                .unwrap()
                .installer
                .unwrap()
                .scope,
            "unknown"
        );
    }

    #[test]
    fn bounded_json_and_unambiguous_metadata() {
        assert!(parse(br#"{"a":1,"\u0061":2}"#, 64).is_none());
        assert!(parse(b"[]", 1).is_none());
        assert!(parse(&[0xff], 64).is_none());
        let deep = format!("{}{}", "[".repeat(17), "]".repeat(17));
        assert!(parse(deep.as_bytes(), 64).is_none());
        assert!(parse(br#"{"a":"[{\"}"}"#, 64).is_some());
    }

    #[test]
    fn free_user_install_has_terms_and_digest() {
        let p = manifest(ID, "DE", SAMPLE.as_bytes()).unwrap();
        assert_eq!(p.id, ID);
        assert_eq!(p.name, "Test");
        assert_eq!(p.publisher, "Example");
        assert_eq!(p.description, "Sample");
        assert_eq!(p.category, "Utilities");
        assert_eq!(p.source, "msstore");
        assert_eq!(p.website, "https://example.org/");
        assert_eq!(p.version, "1.0");
        assert!(p.license.contains("https://example.org/license"));
        assert!(p.license.contains("https://aka.ms/microsoft-store-license"));
        let i = p.installer.unwrap();
        assert_eq!(i.url, "https://example.org/setup.exe");
        assert_eq!(i.sha256, "abcdef0123456789".repeat(4));
        let msi = SAMPLE.replace("exe", "msi").replace("x64", "x86");
        assert!(manifest(ID, "DE", msi.as_bytes()).is_some());
    }

    #[test]
    fn reject_other_product_or_incomplete_constraints() {
        assert!(manifest("XP000000000002", "DE", SAMPLE.as_bytes()).is_none());
        for (old, new) in [
            ("Sample", "<br>"),
            ("Test", "Test\\u202e"),
            ("Test", "Test\\u0000"),
            ("Pricing", "Price"),
            ("\"Free\"", "\"Paid\""),
            ("\"No\"", "\"Yes\""),
            ("Seizure Warning", "Other"),
            ("aka.ms/", "example.org/"),
            ("https://example.org/license", "http://example.org/license"),
            ("DE", "US"),
            ("user", "invalid"),
            ("/quiet", "/quiet /ACCEPTEULA"),
            ("/quiet", "/S & echo"),
            ("Free Trial", "Pricing"),
            ("Free", "Freemium"),
            ("false", "true"),
            ("x64", "arm64"),
            ("abcdef", "xyzabc"),
            ("InstallerSha256", "Unknown"),
            ("setup.exe", "setup.msi"),
            (
                "https://example.org/setup.exe",
                "http://example.org/setup.exe",
            ),
            (
                "https://example.org/setup.exe",
                "https://user@example.org/setup.exe",
            ),
            (
                "https://example.org/setup.exe",
                "https://127.0.0.1/setup.exe",
            ),
            (
                "https://example.org/setup.exe",
                "https://example.org/../setup.exe",
            ),
        ] {
            let changed = SAMPLE.replace(old, new);
            assert!(
                manifest(ID, "DE", changed.as_bytes()).is_none(),
                "{old} -> {new}"
            );
        }
    }

    #[test]
    fn numeric_age_rating_is_optional_and_preserved() {
        let age = r#"{"AgreementLabel":"Age Ratings","Agreement":"12"}"#;
        let rated = SAMPLE.replace(r#""Agreements":["#, &format!(r#""Agreements":[{age},"#));
        let product = manifest(ID, "DE", rated.as_bytes()).unwrap();
        assert!(product.license.contains("Age Ratings: 12"));
        for changed in [
            rated.replace(age, &format!("{age},{age}")),
            rated.replace(r#""12""#, r#""12","AgreementUrl":"https://example.org/""#),
            rated.replace(r#""12""#, r#""19""#),
            rated.replace(r#""12""#, r#""all""#),
            rated.replace(r#""Free""#, r#""Paid""#),
            rated.replace("Store License Terms", "Age Ratings"),
            rated.replace("Age Ratings", "Other"),
        ] {
            assert!(manifest(ID, "DE", changed.as_bytes()).is_none());
        }
    }

    #[test]
    fn store_package_cannot_supply_a_download() {
        let id = "900000000001";
        let data = SAMPLE
            .replace(ID, id)
            .replace(
                "https://example.org/license",
                &format!("ms-windows-store://pdp/?ProductId={id}"),
            )
            .replace(
                r#""InstallerType":"exe""#,
                r#""InstallerType":"msstore","MSStoreProductIdentifier":"900000000001""#,
            );
        let product = manifest(id, "DE", data.as_bytes()).unwrap();
        assert!(product.installer.is_none());
        assert!(!product.license.contains("ms-windows-store:"));
    }
}

#[cfg(test)]
#[path = "microsoft/registration_tests.rs"]
mod registration_tests;
