//! Combine catalog offers into application rows without depending on UI state.
//! The caller supplies tab eligibility and search relevance separately. Package
//! indices remain valid for the current catalog, including the version picker.

use crate::identity::{self, Platform};
use alloc::{collections::BTreeMap, vec, vec::Vec};
use core::cmp::Reverse;

pub struct Offer<'a> {
    pub platform: Platform,
    pub id: &'a str,
    /// Failed (0), started (1), limited (2), tested (3), or no evidence.
    pub level: Option<u8>,
    pub eligible: bool,
    /// Lower is better. None means this version did not match the query.
    pub rank: Option<u8>,
}

pub struct Group {
    /// All versions, highest ranked first, regardless of tab or query.
    pub variants: Vec<usize>,
    /// Best version for the current tab (e.g. an installed version).
    pub selected: usize,
}

/// A default choice can be untested. A recommendation needs a task test.
pub fn recommend(position: usize, level: Option<u8>) -> bool {
    position == 0 && matches!(level, Some(2 | 3))
}

#[test]
fn ranking_alone_is_not_a_recommendation() {
    for level in [None, Some(0), Some(1)] {
        assert!(!recommend(0, level));
    }
    for level in [Some(2), Some(3)] {
        assert!(recommend(0, level));
        assert!(!recommend(1, level));
    }
}

/// Search thousands of package summaries without allocating two Strings per row.
pub fn matches_search(text: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if query.is_ascii() {
        return text
            .as_bytes()
            .windows(query.len())
            .any(|candidate| candidate.eq_ignore_ascii_case(query.as_bytes()));
    }
    text.to_lowercase().contains(query.to_lowercase().as_str())
}

/// An exact product search should not return plug-ins or programs which
/// merely mention it. Equal names from different publishers remain separate.
pub fn search(offers: &[Offer<'_>], query: &str) -> Vec<Group> {
    let mut rows = group(offers);
    if !query.is_empty()
        && rows.iter().any(|row| {
            row.variants.iter().any(|&i| {
                let item = &offers[i];
                identity::lookup(item.platform, item.id)
                    .is_some_and(|id| id.eq_ignore_ascii_case(query))
            })
        })
    {
        rows.retain(|row| row.variants.iter().any(|&i| offers[i].rank == Some(0)));
    }
    rows
}

fn preference(offer: &Offer<'_>) -> (Reverse<u8>, Platform) {
    priority(offer.level, offer.platform)
}

fn priority(level: Option<u8>, platform: Platform) -> (Reverse<u8>, Platform) {
    // An untested version comes before one known to fail.
    let score = match level {
        Some(0) => 0,
        Some(level @ 1..=3) => level + 1,
        _ => 1,
    };
    (Reverse(score), platform)
}

/// The last update or removal can hide a row while its detail page stays
/// open. Rebuild that product's cards from current indices, outside the tab.
pub fn catalog_variants<'a>(
    product: &str,
    editions: impl Iterator<Item = (Platform, &'a str, Option<u8>)>,
) -> Vec<usize> {
    let mut matching: Vec<_> = editions
        .enumerate()
        .filter_map(|(index, (platform, id, level))| {
            (identity::lookup(platform, id) == Some(product))
                .then(|| (priority(level, platform), index))
        })
        .collect();
    matching.sort_unstable();
    matching.into_iter().map(|(_, index)| index).collect()
}

pub fn group(offers: &[Offer<'_>]) -> Vec<Group> {
    let mut mapped: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut rows = Vec::new();
    for (index, offer) in offers.iter().enumerate() {
        if let Some(key) = identity::lookup(offer.platform, offer.id) {
            mapped.entry(key).or_default().push(index);
        } else if let Some(rank) = offer.rank {
            // Unmapped entries never merge. Allocate only for visible results.
            if offer.eligible {
                rows.push((
                    rank,
                    index,
                    Group {
                        variants: vec![index],
                        selected: index,
                    },
                ));
            }
        }
    }

    for mut variants in mapped.into_values() {
        let first = variants[0];
        // An alias of another version can locate the installed app, but it
        // cannot change which version is opened or updated from this tab.
        let rank = variants
            .iter()
            .filter(|&&i| offers[i].eligible)
            .filter_map(|&i| offers[i].rank)
            .min()
            .or_else(|| variants.iter().filter_map(|&i| offers[i].rank).min());
        let Some(rank) = rank else { continue };
        variants.sort_by_key(|&i| preference(&offers[i]));
        if let Some(&selected) = variants.iter().find(|&&i| offers[i].eligible) {
            rows.push((rank, first, Group { variants, selected }));
        }
    }
    rows.sort_unstable_by_key(|&(rank, first, _)| (rank, first));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Platform::*;

    fn offer(platform: Platform, id: &str, level: Option<u8>) -> Offer<'_> {
        Offer {
            platform,
            id,
            level,
            eligible: true,
            rank: Some(0),
        }
    }

    #[test]
    fn search_matches_without_splitting_utf8() {
        assert!(matches_search("München Firefox", "FIRE"));
        assert!(matches_search("Übersicht", "über"));
        assert!(matches_search("", ""));
        assert!(!matches_search("München", "munchen"));
    }

    #[test]
    fn tested_versions_beat_unknown_and_failed_ones() {
        let mut versions = [
            offer(Native, "", Some(0)),
            offer(Android, "", None),
            offer(Mac, "", Some(1)),
            offer(Windows, "", Some(2)),
            offer(Linux, "", Some(3)),
        ];
        versions.sort_by_key(preference);
        assert_eq!(
            versions.map(|o| o.platform),
            [Linux, Windows, Mac, Android, Native]
        );
        let mut equal = [Android, Windows, Linux, Mac, Native].map(|p| offer(p, "", None));
        equal.sort_by_key(preference);
        assert_eq!(
            equal.map(|o| o.platform),
            [Native, Linux, Windows, Mac, Android]
        );
    }

    #[test]
    fn firefox_alias_finds_installed_version_without_changing_recommendation() {
        let mut offers = [
            offer(Mac, "org.mozilla.firefox", Some(1)),
            offer(Linux, "firefox-esr", Some(2)),
        ];
        offers[0].rank = None;
        let rows = group(&offers);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].variants, [1, 0]);
        assert_eq!(rows[0].selected, 1);
        offers[1].eligible = false;
        let installed = group(&offers);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].selected, 0);
        assert_eq!(installed[0].variants, [1, 0]);
        offers[0].eligible = false;
        assert!(group(&offers).is_empty());
    }

    #[test]
    fn only_explicit_identities_merge_and_rank_preserves_catalog_order() {
        let mut offers = [
            offer(Android, "org.example.same", None),
            offer(Linux, "org.example.same", None),
            offer(Mac, "org.mozilla.firefox", Some(1)),
            offer(Android, "org.mozilla.klar", None),
            offer(Linux, "firefox-esr", Some(2)),
            offer(Android, "org.example.unmatched", Some(3)),
        ];
        offers[0].rank = Some(3);
        offers[4].rank = Some(4);
        offers[5].rank = None;
        let rows = group(&offers);
        assert_eq!(
            rows.iter().map(|row| row.selected).collect::<Vec<_>>(),
            [1, 4, 3, 0]
        );
        offers[2].eligible = false;
        let rows = group(&offers);
        assert_eq!(
            rows.iter().map(|row| row.selected).collect::<Vec<_>>(),
            [1, 3, 0, 4]
        );
    }

    #[test]
    fn exact_product_search_ignores_description_only_matches() {
        let mut offers = [
            offer(Linux, "firefox-esr", Some(3)),
            offer(Mac, "org.mozilla.firefox", Some(3)),
            offer(Android, "org.mozilla.klar", None),
            offer(Linux, "teams-web", Some(2)),
        ];
        offers[2].rank = Some(1);
        offers[3].rank = Some(4);
        let rows = search(&offers, "Firefox");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].variants, [0, 1]);
        assert_eq!(search(&offers, "fire").len(), 3);
    }

    /// Run with an optimized host test binary and --ignored --nocapture.
    #[test]
    #[ignore]
    fn android_search() {
        use std::{hint::black_box, time::Instant};

        let catalog: Vec<_> = include_str!("../android.tsv")
            .lines()
            .map(|line| {
                let mut fields = line.split('\t');
                let id = fields.next().unwrap();
                let title = fields.next().unwrap();
                let summary = fields.nth(1).unwrap();
                (id, title, summary)
            })
            .collect();
        assert!(catalog.len() >= 6000);
        for query in ["firefox", "a", "org.example.missing"] {
            let mut elapsed = Vec::new();
            let mut matches = 0;
            for _ in 0..31 {
                let start = Instant::now();
                let offers: Vec<_> = black_box(&catalog)
                    .iter()
                    .map(|&(id, title, summary)| {
                        let matched = [id, title, summary]
                            .iter()
                            .any(|text| matches_search(text, query));
                        let rank = matched.then(|| crate::catalog::rank(title, title, query));
                        Offer {
                            rank,
                            ..offer(Android, id, None)
                        }
                    })
                    .collect();
                matches = black_box(group(&offers)).len();
                elapsed.push(start.elapsed());
            }
            elapsed.sort_unstable();
            eprintln!(
                "{} Android offers, {query:?}, {matches} rows, median {:?} over {} searches",
                catalog.len(),
                elapsed[elapsed.len() / 2],
                elapsed.len()
            );
            if query == "firefox" {
                assert!(matches > 0);
            }
        }
    }
}
