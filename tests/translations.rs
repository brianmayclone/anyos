//! Every text of every language must come out of the catalogue as it is in the
//! JSON file. Needs python3, run from the repository root.
#![allow(dead_code)]
extern crate alloc;
#[path = "../libs/stdlib/src/catalog.rs"]
mod catalog;
use catalog::Catalog;
use std::{collections::BTreeMap, path::PathBuf, process::Command};

#[path = "../libs/stdlib/src/i18n/languages.rs"]
mod languages;

#[test]
fn language_ids_survive_partial_media() {
    assert_eq!(languages::choices(|_| true).1, [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(languages::choices(|code| code == "pl"), ("English|Polski".into(), vec![0, 6]));
    assert_eq!(languages::choices(|code| code == "es"), ("English|Español".into(), vec![0, 5]));
    assert_eq!(languages::polish_month(12), "grudnia");
}

const SOURCE: &str = "sysroot/System/translations";

fn size(lang: &str) -> u32 {
    std::fs::metadata(format!("{SOURCE}/{lang}.json")).unwrap().len() as u32
}

fn built(test: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("anyos-translations-{}-{test}", std::process::id()));
    let done = Command::new("python3").args(["scripts/build_translations.py", SOURCE]).arg(&folder).status().unwrap();
    assert!(done.success());
    folder
}

/// The texts as Python reads them, separated by bytes that no text contains.
fn expected(lang: &str) -> BTreeMap<String, String> {
    let script = "import json,sys\nd=json.load(open(sys.argv[1],encoding='utf-8'))\n\
        sys.stdout.buffer.write('\\x01'.join(k+'\\x02'+v for k,v in d.items() if isinstance(v,str)).encode())";
    let out = Command::new("python3").args(["-c", script, &format!("{SOURCE}/{lang}.json")]).output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().split('\u{1}')
        .map(|pair| pair.split_once('\u{2}').map(|(k, v)| (k.into(), v.into())).unwrap()).collect()
}

#[test]
fn every_text_of_every_language() {
    let folder = built("all");
    for lang in &languages::CODES[1..] {
        let lang = *lang;
        if matches!(lang, "es" | "pl") && !std::path::Path::new(SOURCE).join(format!("{lang}.json")).exists() { continue; }
        let mut texts = if lang == "gsw" { expected("de") } else { BTreeMap::new() };
        texts.extend(expected(lang));
        let fallback = if lang == "gsw" { size("de") } else { 0 };
        let bytes = std::fs::read(folder.join(format!("{lang}.cat"))).unwrap();
        let catalog = Catalog::new(bytes, size(lang), fallback).unwrap();
        assert!(texts.len() > 1000);
        for (key, text) in &texts {
            assert_eq!(catalog.get(key), Some(text.as_str()), "{lang}: {key}");
        }
        for missing in ["", "\0", "No such text \u{1}", "\u{10ffff}"] {
            assert_eq!(catalog.get(missing), texts.get(missing).map(String::as_str));
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn changed_or_damaged_files_are_not_used() {
    let folder = built("bad");
    let good = std::fs::read(folder.join("de.cat")).unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    let own = size("de");
    assert!(Catalog::new(good.clone(), own + 1, 0).is_none(), "the JSON file was changed");
    assert!(Catalog::new(good.clone(), own, 1).is_none(), "the fallback was changed");
    assert!(Catalog::new(Vec::new(), own, 0).is_none());
    for len in 0..64 {
        assert!(Catalog::new(good[..len].to_vec(), own, 0).is_none());
    }
    // Cut off or overwritten later on: no wrong memory access and no panic
    for at in [good.len() / 3, good.len() / 2, good.len() - 1] {
        if let Some(cut) = Catalog::new(good[..at].to_vec(), own, 0) {
            for key in ["Save", "Cancel", "zzz", "A"] {
                let _ = cut.get(key);
            }
        }
    }
    let mut wild = good;
    for byte in &mut wild[24..] {
        *byte = 0xff;
    }
    assert_eq!(Catalog::new(wild, own, 0).unwrap().get("Save"), None);
}
