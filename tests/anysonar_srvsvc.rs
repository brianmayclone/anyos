extern crate alloc;
#[path = "../kernel/src/fs/smbfs/srvsvc.rs"]
mod wire;
fn packet(words: &[u32]) -> Vec<u8> {
    let mut b = vec![5, 0, 2, 3, 16, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0];
    b.extend_from_slice(&[0; 8]);
    for w in words {
        b.extend_from_slice(&w.to_le_bytes());
    }
    let n = b.len() as u16;
    b[8..10].copy_from_slice(&n.to_le_bytes());
    b
}
#[test]
fn empty_reply() {
    assert_eq!(
        wire::parse(&packet(&[0, 0, 1, 0, 0, 0, 0, 0])),
        Some(vec![])
    );
}
#[test]
fn malformed_replies_rejected() {
    for n in 0..48 {
        assert!(wire::parse(&vec![0; n]).is_none());
    }
    assert!(wire::parse(&packet(&[0, 0, 1, 257, 1])).is_none());
    assert!(wire::parse(&packet(&[0, 0, 1, 0, 0, 0, 0, 234])).is_none());
}
#[test]
fn frames_have_boundaries() {
    let bind = wire::bind();
    assert_eq!(u16::from_le_bytes([bind[8], bind[9]]) as usize, bind.len());
    let request = wire::request();
    assert!(wire::frame(&request, 0, 2).is_some());
    assert!(wire::frame(&request, 0, 1).is_none());
}
#[test]
fn decodes_unicode_share() {
    let mut p = packet(&[0, 0, 1, 1, 1, 1, 1, 5, 0, 5]);
    p.extend_from_slice(&[b'D', 0, b'a', 0, b't', 0, b'a', 0, 0, 0, 0, 0]);
    for w in [1u32, 0, 0] {
        p.extend_from_slice(&w.to_le_bytes());
    }
    let n = p.len() as u16;
    p[8..10].copy_from_slice(&n.to_le_bytes());
    assert_eq!(wire::parse(&p), Some(vec![String::from("Data")]));
    for i in 0..p.len() {
        assert!(wire::parse(&p[..i]).is_none());
    }
}
#[test]
fn resume_handle_is_required_for_more_data() {
 let p=packet(&[0,0,1,0,0,1,1,123,234]);
 assert_eq!(wire::parse_page(&p),Some((vec![],Some(123))));
 assert!(wire::parse(&p).is_none());
 assert!(wire::parse_page(&packet(&[0,0,1,0,0,1,0,234])).is_none());
 let request=wire::request_page(123);
 assert_eq!(&request[request.len()-8..],&[4,0,2,0,123,0,0,0]);
}

#[test]fn impacket_level1_fixture(){let hex="0100000001000000e6d600000100000077b40000010000001678000000000000325f000005000000000000000500000044004100540041000000abab05000000000000000500000054006500730074000000bfbf010000000000000000000000";let data:Vec<u8>=hex.as_bytes().chunks_exact(2).map(|b|u8::from_str_radix(core::str::from_utf8(b).unwrap(),16).unwrap()).collect();let mut p=packet(&[]);p.extend_from_slice(&data);let n=p.len()as u16;p[8..10].copy_from_slice(&n.to_le_bytes());assert_eq!(wire::parse(&p),Some(vec![String::from("DATA")]));}
