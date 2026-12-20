extern crate alloc;
#[path="../libs/libtls/src/peer_certificate.rs"] mod certificate;
fn message(body:Vec<u8>)->Vec<u8>{let n=body.len();let mut out=vec![11,(n>>16) as u8,(n>>8) as u8,n as u8];out.extend(body);out}
#[test]fn tls12_chain(){let msg=message(vec![0,0,8,0,0,1,0x30,0,0,1,0x31]);assert_eq!(certificate::chain(&msg,false),vec![1,0,0,0,0x30,1,0,0,0,0x31]);assert_eq!(certificate::leaf(&msg,false),vec![0x30]);}
#[test]fn tls13_extensions(){let msg=message(vec![0,0,0,6,0,0,1,0x30,0,0]);assert_eq!(certificate::chain(&msg,true),vec![1,0,0,0,0x30]);}
#[test]fn truncated_rejected(){let msg=message(vec![0,0,5,0,0,2,0x30]);assert!(certificate::chain(&msg,false).is_empty());assert!(certificate::chain(&[11,0,0,255],false).is_empty());}
