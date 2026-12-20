extern crate self as anyos_std;
pub use std::{string::String, vec::Vec};
mod util {
    pub fn sleep(_: u32) {}
}
mod sys {
    pub fn uptime_ms() -> u32 {
        0
    }
}
mod net {
    pub fn tcp_connect(_: &[u8; 4], _: u16, _: u32) -> u32 {
        u32::MAX
    }
    pub fn tcp_send(_: u32, _: &[u8]) -> u32 {
        0
    }
    pub fn tcp_recv_available(_: u32) -> u32 {
        0
    }
    pub fn tcp_recv(_: u32, _: &mut [u8]) -> u32 {
        0
    }
    pub fn tcp_close(_: u32) {}
}
#[path = "../apps/anysonar/src/nfs_discovery.rs"]
mod nfs;
fn word(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_be_bytes());
}
fn text(v: &mut Vec<u8>, s: &str) {
    word(v, s.len() as u32);
    v.extend(s.as_bytes());
    while v.len() % 4 != 0 {
        v.push(0);
    }
}
#[test]
fn exports_and_groups() {
    let mut b = Vec::new();
    word(&mut b, 1);
    text(&mut b, "/data");
    word(&mut b, 1);
    text(&mut b, "clients");
    word(&mut b, 0);
    word(&mut b, 0);
    assert_eq!(nfs::parse_exports(&b).unwrap(), vec!["/data"]);
}
#[test]
fn empty() {
    assert!(nfs::parse_exports(&[0; 4]).unwrap().is_empty());
}
#[test]
fn malformed() {
    assert!(nfs::parse_exports(&[1, 0]).is_err());
    assert!(nfs::parse_exports(&[0, 0, 0, 2]).is_err());
    let mut b = vec![];
    word(&mut b, 1);
    text(&mut b, "relative");
    word(&mut b, 0);
    word(&mut b, 0);
    assert!(nfs::parse_exports(&b).is_err());
}
#[test]
fn trailing() {
    assert!(nfs::parse_exports(&[0; 8]).is_err());
}

#[test]
fn duplicate_nodes_still_obey_wire_limit() {
    let mut b=Vec::new();
    for _ in 0..257 { word(&mut b,1);text(&mut b,"/same");word(&mut b,0); }
    word(&mut b,0);
    assert!(nfs::parse_exports(&b).is_err());
}
#[test]
fn duplicate_paths_deduplicated() {
    let mut b=Vec::new();
    for _ in 0..2 {word(&mut b,1);text(&mut b,"/same");word(&mut b,0);}
    word(&mut b,0);
    assert_eq!(nfs::parse_exports(&b).unwrap(),vec!["/same"]);
}
#[test]
fn invalid_paths_and_truncated_padding_rejected() {
    for path in ["/line\nbreak","/zero\0byte"] {
        let mut b=Vec::new();word(&mut b,1);text(&mut b,path);word(&mut b,0);word(&mut b,0);
        assert!(nfs::parse_exports(&b).is_err());
    }
    let mut b=Vec::new();word(&mut b,1);word(&mut b,2);b.extend(b"/a");
    assert!(nfs::parse_exports(&b).is_err());
}
