//! rustc --edition 2021 --test tests/finder_clipboard.rs
extern crate self as anyos_std;
extern crate self as libdesktop;
pub use std::{string::String, vec::Vec};

#[path = "../libs/libdesktop/src/uri_list.rs"]
mod uri_list;
#[path = "../system/compositor/finder/src/clipboard.rs"]
mod clipboard;

#[test]
fn external_files_are_always_copied_in_order() {
    let paths = vec![String::from("/one file.txt"), String::from("/grün.txt")];
    let list = clipboard::encode(&paths).unwrap();
    assert_eq!(list, b"file:///one%20file.txt\r\nfile:///gr%C3%BCn.txt\r\n");
    let mut files = clipboard::Files::default();
    assert!(files.cut(Some(7), paths.clone()));
    assert_eq!(files.sources(Some(8), || Some(list)), Some((paths, false)));
    assert!(files.sources(Some(7), || None).is_none());
}

#[test]
fn unknown_sequence_cancels_the_cut_even_if_it_returns_later() {
    let mut files = clipboard::Files::default();
    assert!(!files.cut(None, vec!["/one".into()]));
    assert!(!files.cut(Some(0), vec!["/one".into()]));
    assert!(files.cut(Some(8), vec!["/one".into()]));
    assert!(files.sources(None, || None).is_none());
    assert!(files.sources(Some(8), || None).is_none());
}

#[test]
fn rename_and_finish_only_affect_the_local_move() {
    let mut files = clipboard::Files::default();
    files.cut(Some(5), vec!["/a".into()]);
    files.renamed("/a", "/b");
    let (paths, moving) = files.sources(Some(5), || panic!()).unwrap();
    assert!(moving);
    assert_eq!(paths, ["/b"]);
    files.moved(&paths);
    assert!(files.sources(Some(5), || panic!()).is_none());
    assert!(files.sources(Some(6), || Some(b"file:///x".to_vec())).is_some());
}

#[test]
fn reject_oversize_or_incomplete_lists_without_a_prefix() {
    let mut files = clipboard::Files::default();
    let long = format!("/{}", "x".repeat(255));
    assert!(clipboard::encode(&[long.clone()]).is_none());
    assert!(clipboard::encode(&vec!["/a b".into(); 6000]).is_none());
    for bytes in [
        format!("file:///ok\r\nfile://{long}").into_bytes(),
        b"file:///ok\r\nfile://other/item".to_vec(),
        b"file:///ok\r\n".repeat(6000),
    ] {
        assert!(files.sources(Some(1), || Some(bytes)).is_none());
    }
}

#[test]
fn old_list_stays_hidden_after_timeout_or_completed_cut() {
    let old = || Some(b"file:///old\r\n".to_vec());
    for finished in [false, true] {
        let mut files = clipboard::Files::default();
        files.cut(Some(7), vec!["/new".into()]);
        if finished {
            files.moved(&["/new".into()]);
        }
        for sequence in [None, None, Some(7)] {
            assert!(files.sources(sequence, old).is_none());
        }
        assert_eq!(files.sources(Some(8), old), Some((vec!["/old".into()], false)));
    }
}

#[test]
fn old_desktop_can_supply_copies_without_a_local_cut() {
    let mut files = clipboard::Files::default();
    let list = || Some(b"file:///external\r\n".to_vec());
    assert_eq!(files.sources(None, list), Some((vec!["/external".into()], false)));
}

#[test]
fn timeout_during_preflight_cancels_the_move_but_keeps_the_barrier() {
    let mut files = clipboard::Files::default();
    files.cut(Some(5), vec!["/new".into()]);
    assert!(files.sources(Some(5), || panic!()).unwrap().1);
    assert!(!files.unchanged(Some(5), None));
    assert!(files.sources(Some(5), || Some(b"file:///old".to_vec())).is_none());
}
