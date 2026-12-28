//! Orders to a running server.
extern crate alloc;

#[path = "../../libs/libforger/src/net/orders.rs"]
mod orders;
use orders::{read, Order};

#[test]
fn orders_are_understood() {
    assert_eq!(read("stop\r"), Some(Order::Stop));
    assert_eq!(read("  who "), Some(Order::Who));
    assert_eq!(read("say  Good evening, all"), Some(Order::Say("Good evening, all".into())));
    assert_eq!(read("ban Runa vom Berg"), Some(Order::Ban("Runa vom Berg".into())));
}

#[test]
fn half_orders_do_nothing() {
    for line in ["", "ban", "kick  ", "stop now", "Stop", "stopp", "say a\u{7}b"] {
        assert_eq!(read(line), None, "{line:?}");
    }
}

#[test]
fn a_written_order_reads_the_same() {
    for line in ["stop", "save", "who", "say Good evening, all", "kick Runa", "ban Runa vom Berg", "pardon A", "forget B", "trust C", "distrust D"] {
        assert_eq!(read(line).unwrap().write(), line);
    }
}
