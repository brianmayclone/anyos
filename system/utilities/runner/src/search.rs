// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Search and category grouping — programs together with files.

use crate::apps::AppEntry;
use crate::files::Files;
use libsearch::kind::Kind;
use anyos_std::{String, Vec};

pub enum SearchResult {
    Task,
    App {
        app_idx: usize,
    },
    File {
        name: String,
        path: String,
        kind: Kind,
        size: u64,
    },
}

impl SearchResult {
    pub fn display_name<'a>(&'a self, apps: &'a [AppEntry]) -> &'a str {
        match self {
            SearchResult::Task => anyos_std::i18n::t("Run with local intelligence"),
            SearchResult::App { app_idx } => &apps[*app_idx].name,
            SearchResult::File { name, .. } => name,
        }
    }

    pub fn category(&self) -> Category {
        match self {
            SearchResult::App { .. } => Category::Apps,
            SearchResult::Task => Category::Task,
            SearchResult::File { kind, .. } => Category::from_kind(*kind),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Task,
    Apps,
    Documents,
    Images,
    Folders,
    Other,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Apps => anyos_std::i18n::t("Applications"),
            Category::Task => anyos_std::i18n::t("Task"),
            Category::Documents => anyos_std::i18n::t("Documents"),
            Category::Images => anyos_std::i18n::t("Images"),
            Category::Folders => anyos_std::i18n::t("Folders"),
            Category::Other => anyos_std::i18n::t("Other"),
        }
    }

    fn from_kind(kind: Kind) -> Category {
        match kind {
            Kind::Document => Category::Documents,
            Kind::Image => Category::Images,
            Kind::Folder => Category::Folders,
            _ => Category::Other,
        }
    }

    fn order(self) -> u8 {
        match self {
            Category::Apps => 0,
            Category::Task => 0,
            Category::Documents => 1,
            Category::Images => 2,
            Category::Folders => 3,
            Category::Other => 4,
        }
    }
}

const MAX_APPS: usize = 5;
const MAX_PER_FILE_CAT: usize = 4;

/// Programs only.
pub fn filter_apps(apps: &[AppEntry], query: &str) -> Vec<SearchResult> {
    let qb = query.trim().as_bytes();
    // Rank before truncating. A full name such as "Settings" must
    // outrank "FTP Settings" even if five partial matches sort first.
    // Groups retain the sorted app order without sorting on each key.
    let mut groups = [[0usize; MAX_APPS]; 4];
    let mut lengths = [0usize; 4];
    for (i, app) in apps.iter().enumerate() {
        let names = [app.name.as_bytes(), app.original.as_bytes()];
        let rank = if names.iter().any(|n| n.eq_ignore_ascii_case(qb)) {
            0
        } else if names.iter().any(|n| n.get(..qb.len()).is_some_and(|s| s.eq_ignore_ascii_case(qb))) {
            1
        } else if app.keywords.split(',').any(|s| s.trim().as_bytes().eq_ignore_ascii_case(qb)) {
            2
        } else if names.iter().any(|n| contains_ci(n, qb)) || app.keywords.split(',').any(|s| contains_ci(s.as_bytes(), qb)) {
            3
        } else {
            continue;
        };
        if lengths[rank] < MAX_APPS {
            groups[rank][lengths[rank]] = i;
            lengths[rank] += 1;
        }
    }
    let mut results = Vec::new();
    if crate::intent::candidate(query) && lengths[0] == 0 {
        results.push(SearchResult::Task);
    }
    for (group, n) in groups.iter().zip(lengths) {
        for &app_idx in &group[..n] {
            results.push(SearchResult::App { app_idx });
            if results.len() == MAX_APPS { return results; }
        }
    }
    results
}

/// Programs and files.
pub fn filter_all(apps: &[AppEntry], files: Option<&Files>, query: &str) -> Vec<SearchResult> {
    let mut results = filter_apps(apps, query);
    if let Some(files) = files.filter(|_| wants_files(query)) {
        let mut doc_count = 0usize;
        let mut img_count = 0usize;
        let mut dir_count = 0usize;
        let mut other_count = 0usize;

        for hit in files.search(query) {
            let cat = Category::from_kind(hit.kind);
            let count = match cat {
                Category::Documents => &mut doc_count,
                Category::Images => &mut img_count,
                Category::Folders => &mut dir_count,
                _ => &mut other_count,
            };
            if *count >= MAX_PER_FILE_CAT {
                continue;
            }
            *count += 1;
            results.push(SearchResult::File {
                name: String::from(hit.path.rsplit('/').next().unwrap_or("")),
                path: hit.path,
                kind: hit.kind,
                size: hit.size,
            });
        }
    }

    results.sort_by(|a, b| a.category().order().cmp(&b.category().order()));
    results
}

/// Tasks and mail addresses name no files.
fn wants_files(query: &str) -> bool {
    query.len() >= 2 && !crate::intent::candidate(query) && !query.contains('@')
}

pub fn contains_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    for i in 0..=(haystack.len() - needle.len()) {
        let mut ok = true;
        for j in 0..needle.len() {
            if haystack[i + j].to_ascii_lowercase() != needle[j].to_ascii_lowercase() {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}
