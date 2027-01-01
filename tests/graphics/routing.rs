//! rustc --edition 2021 --test --extern libgpu_abi=build/liblibgpu_abi.rlib tests/graphics/routing.rs
extern crate alloc;
#[path = "../../drivers/gpu/routing.rs"]
mod routing;
use routing::{bdf, Routes};

#[test]
fn pci_addresses_include_bus_slot_and_function() {
    assert_eq!(bdf(0, 0, 0), 0);
    assert_eq!(bdf(255, 31, 7), 0xffff);
    assert_ne!(bdf(0, 3, 0), bdf(0, 3, 1));
    assert_ne!(bdf(0, 3, 0), bdf(1, 3, 0));
}

#[test]
fn probe_then_prefer_then_pin() {
    let mut routes = Routes::new();
    assert_eq!(routes.get(1, true), (true, false));
    assert!(routes.choose(1, Some(false)));
    assert_eq!(routes.pin(1, true), Some(false));
    assert!(!routes.choose(1, None));
    assert!(!routes.choose(1, Some(true)));
    assert_eq!(routes.pin(1, true), Some(false));
    assert_eq!(routes.pin(2, true), Some(true));
    assert_eq!(routes.pin(2, false), Some(true));
    assert_eq!(routes.retire(1), Some(false));
    assert_eq!(routes.retire(1), None);
    assert_eq!(routes.get(2, true), (true, true));
    assert!(routes.choose(1, Some(true)));
    assert_eq!(routes.retire(1), Some(true));
    assert_eq!(routes.retire(2), Some(true));
}

#[test]
fn video_tracking_and_auto_restore_do_not_bind_a_renderer() {
    let mut routes = Routes::new();
    routes.track(1);
    assert!(routes.choose(1, Some(true)));
    routes.track(1);
    assert_eq!(routes.get(1, false), (true, false));
    assert!(routes.choose(1, None));
    assert_eq!(routes.get(1, false), (false, false));
    assert_eq!(routes.get(1, true), (true, false));
    assert_eq!(routes.pin(1, false), Some(false));
    routes.track(1);
    assert_eq!(routes.get(1, true), (false, true));
    assert!(!routes.choose(0, Some(false)));
    assert_eq!(routes.pin(0, false), None);
}

#[test]
fn many_owners_retire_independently() {
    let mut routes = Routes::new();
    for i in 1..=512 {
        assert_eq!(routes.pin(i, i % 2 == 0), Some(i % 2 == 0));
    }
    for i in (1..=512).step_by(2) {
        assert_eq!(routes.retire(i), Some(false));
    }
    for i in (2..=512).step_by(2) {
        assert_eq!(routes.retire(i), Some(true));
    }
    assert_eq!(routes.retire(2), None);
}

mod choice {
    use super::routing::choice::{kind, listed, rank, second, Card, Kind, Renderer, Wish};

    const INTEL: Card = Card { bdf: 0x0010, vendor: 0x8086, device: 0x191b };
    const NVIDIA: Card = Card { bdf: 0x0100, vendor: 0x10de, device: 0x1436 };

    const FAST: Wish = Wish::Performance;
    fn on(card: Card) -> Renderer {
        Renderer { card: Some(card), usable: true }
    }
    fn off(card: Card) -> Renderer {
        Renderer { usable: false, ..on(card) }
    }

    #[test]
    fn integrated_and_separate_cards() {
        assert_eq!(kind(0x0010, 0x8086, 0x191b), Kind::Integrated);
        assert_eq!(kind(0x0300, 0x8086, 0x56a0), Kind::Discrete); // Arc A770
        assert_eq!(kind(0x0400, 0x1002, 0x1681), Kind::Integrated);
        assert_eq!(kind(0x0008, 0x1002, 0x9999), Kind::Integrated);
        assert_eq!(kind(0x0300, 0x1002, 0x73bf), Kind::Discrete);
        assert_eq!(kind(0x0100, 0x10de, 0x1436), Kind::Discrete);
        assert_eq!(kind(0x0020, 0x1af4, 0x1050), Kind::Other);
    }

    #[test]
    fn the_faster_card_draws_in_either_order() {
        assert!(second(on(INTEL), on(NVIDIA), FAST, false));
        assert!(!second(on(NVIDIA), on(INTEL), FAST, false));
    }

    #[test]
    fn saving_power_takes_the_card_in_the_processor() {
        assert!(!second(on(INTEL), on(NVIDIA), Wish::Saving, false));
        assert!(second(on(NVIDIA), on(INTEL), Wish::Saving, false));
        assert!(second(off(INTEL), on(NVIDIA), Wish::Saving, false), "the only one that can draw");
        let twin = Card { bdf: 0x0200, ..NVIDIA };
        assert!(!second(on(NVIDIA), on(twin), Wish::Saving, false), "equal ones stay with the screen");
    }

    #[test]
    fn equal_cards_stay_with_the_screen() {
        let twin = Card { bdf: 0x0200, ..NVIDIA };
        assert!(!second(on(NVIDIA), on(twin), FAST, false));
        assert!(second(on(NVIDIA), on(twin), Wish::Card(twin), false));
        assert!(!second(on(NVIDIA), on(twin), Wish::Card(NVIDIA), false));
        // It has moved, and nobody can say which one it was.
        assert!(!second(on(NVIDIA), on(twin), Wish::Card(Card { bdf: 0x0500, ..NVIDIA }), false));
    }

    #[test]
    fn the_desktop_stays_with_the_screen() {
        assert!(!second(on(INTEL), on(NVIDIA), FAST, true));
        assert!(!second(on(INTEL), on(NVIDIA), Wish::Card(NVIDIA), true));
        // The other card is the only one that can draw at all.
        assert!(second(off(INTEL), on(NVIDIA), FAST, true));
    }

    #[test]
    fn the_users_card_wins_while_it_works() {
        assert!(!second(on(INTEL), on(NVIDIA), Wish::Card(INTEL), false));
        assert!(second(on(NVIDIA), on(INTEL), Wish::Card(INTEL), false));
        assert!(second(on(INTEL), on(NVIDIA), Wish::Card(Card { bdf: 0x0200, ..NVIDIA }), false), "in another slot");
        assert!(second(off(INTEL), on(NVIDIA), Wish::Card(INTEL), false), "it cannot draw");
        let gone = Card { bdf: 0x0300, vendor: 0x1002, device: 0x73bf };
        assert!(second(on(INTEL), on(NVIDIA), Wish::Card(gone), false));
        assert!(!second(on(NVIDIA), on(INTEL), Wish::Card(gone), false));
    }

    #[test]
    fn a_failed_card_gets_no_work() {
        for preferred in [FAST, Wish::Saving, Wish::Card(INTEL), Wish::Card(NVIDIA)] {
            assert!(!second(on(INTEL), off(NVIDIA), preferred, false));
            assert!(!second(off(INTEL), off(NVIDIA), preferred, false));
        }
        let unknown = Renderer { card: None, usable: false };
        assert!(second(unknown, on(INTEL), FAST, false));
    }

    #[test]
    fn cards_with_the_driver_of_their_maker() {
        // As in a notebook: Intel comes first in the list and shows the picture.
        let text = "card=00:02.0 8086:191b\nname=card=1\nversion=1\nvulkan=/i.json\nvulkan32=/i32.json\n\
                    card=01:00.0 10de:1436\nname=B\nvulkan=/n.json \n";
        let cards = listed(text);
        assert_eq!(cards, [(Some(INTEL), "/i.json"), (Some(NVIDIA), "/n.json")]);
        let first = |preferred| {
            let mut cards = cards.clone();
            cards.sort_by_key(|(card, _)| core::cmp::Reverse(rank(*card, preferred)));
            cards[0].1
        };
        assert_eq!(first(FAST), "/n.json");
        assert_eq!(first(Wish::Saving), "/i.json");
        assert_eq!(first(Wish::Card(INTEL)), "/i.json");
        assert_eq!(first(Wish::Card(NVIDIA)), "/n.json");
        assert_eq!(first(Wish::Card(Card { bdf: 0x0300, ..INTEL })), "/i.json", "in another slot");
        assert_eq!(first(Wish::Card(Card { bdf: 0x0300, vendor: 0x1002, device: 0x73bf })), "/n.json");
        // Two cards with one package stay two choices.
        let twins = listed("card=01:00.0 10de:1436\nvulkan=/n\ncard=02:00.0 10de:1436\nvulkan=/n\n");
        assert!(twins.len() == 2 && twins[0] != twins[1] && twins[0].1 == twins[1].1);
        let other = Wish::Card(twins[1].0.unwrap());
        assert!(rank(twins[1].0, other) > rank(twins[0].0, other));
        // Nobody knows which card it is, or it has no Vulkan driver.
        assert_eq!(listed("vulkan=C:\\a.json\n"), [(None, "C:\\a.json")]);
        assert_eq!(listed("card=01:00 10de:1436\nvulkan=/a\ncard=01:00.0 10de:1436\n"), [(None, "/a")]);
        let one = listed("vulkan=/a\ncard=01:00.0 10de:1436\nvulkan=/b\ncard=broken\nvulkan=/c\n");
        assert_eq!(one.iter().map(|(_, path)| *path).collect::<Vec<_>>(), ["/b"], "a service without a card of its own");
    }
}
