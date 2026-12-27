extern crate alloc;

#[path = "../../apps/surf/src/mailboxes.rs"]
mod mailboxes;
#[path = "../../apps/surf/src/page_numbers.rs"]
mod page_numbers;

use mailboxes::Mailboxes;
use page_numbers::PageNumbers;

#[test]
fn results_of_a_closed_tab_hold_up_nobody() {
    let pages = PageNumbers::new();
    let mut boxes = Mailboxes::new();
    let (closed, open) = (pages.follow(0), pages.follow(0));
    boxes.put(closed, "early");
    boxes.put(open, "a");
    pages.end(closed);
    boxes.keep(|page| pages.is_valid(page));
    // The remaining tab has moved up. Its page kept the number.
    assert_eq!(boxes.take(open), ["a"]);
    assert!(boxes.is_empty());
}

#[test]
fn every_page_gets_its_results_in_order() {
    let mut boxes = Mailboxes::new();
    for item in 0..200 {
        boxes.put(item % 40, item);
    }
    assert_eq!(boxes.take(39), [39, 79, 119, 159, 199]);
    assert_eq!(boxes.take_one(3, 1), Some(43));
    assert_eq!(boxes.take_one(3, 9), None);
    assert_eq!(boxes.of(3), [3, 83, 123, 163]);
    let taken = boxes.take(3);
    boxes.put(3, 1000);
    boxes.put_back(3, taken[2..].to_vec());
    assert_eq!(boxes.of(3), [123, 163, 1000]);
    boxes.put_back(39, Vec::new());
    assert!(boxes.of(39).is_empty());
    for page in 0..40 {
        boxes.take(page);
    }
    assert!(boxes.is_empty());
    boxes.put(1, 1);
    assert_eq!(boxes.take_one(1, 0), Some(1));
    assert!(boxes.is_empty());
}
