extern crate alloc;

#[path = "../../apps/surf/src/page_numbers.rs"]
mod page_numbers;

use page_numbers::PageNumbers;

#[test]
fn a_page_stays_valid_while_other_tabs_navigate() {
    let pages = PageNumbers::new();
    let first = pages.follow(0);
    let second = pages.follow(0);
    assert!(pages.is_valid(first) && pages.is_valid(second));
    let next = pages.follow(second);
    assert!(pages.is_valid(first) && !pages.is_valid(second) && pages.is_valid(next));
    pages.end(first);
    assert!(!pages.is_valid(first) && pages.is_valid(next));
    assert!(!pages.is_valid(0));
}
