extern crate alloc;
extern crate self as anyos_std;
pub use alloc::{format,string::String,vec::Vec};
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path="../apps/anysonar/src/port_certificate.rs"] mod certificate;
#[test] fn dns_boundaries(){assert!(certificate::dns_matches("*.example.org","a.example.org"));assert!(!certificate::dns_matches("*.example.org","a.b.example.org"));assert!(!certificate::dns_matches("*.org","example.org"));assert!(certificate::dns_matches("EXAMPLE.org","example.org."));}
#[test] fn dates(){assert_eq!(certificate::utc_date("491231235959Z").unwrap()[0],2049);assert_eq!(certificate::utc_date("500101000000Z").unwrap()[0],1950);assert!(certificate::utc_date("20230229000000Z").is_none());assert!(certificate::utc_date("20240229000000Z").is_some());assert!(certificate::utc_date("20240101240000Z").is_none());}
#[test] fn malformed(){for value in [&[][..],&[0x30,0x80],&[0x30,0xff]]{assert!(certificate::names(value).is_none());}}
#[test]fn ip_requires_exact_san(){
 fn tlv(tag:u8,data:Vec<u8>)->Vec<u8>{let mut out=vec![tag,data.len() as u8];out.extend(data);out}
 let names=tlv(0x30,tlv(0x87,vec![127,0,0,1]));let mut ext=tlv(6,vec![0x55,0x1d,0x11]);ext.extend(tlv(4,names));let cert=tlv(0x30,tlv(0x30,tlv(0xa3,tlv(0x30,tlv(0x30,ext)))));
 assert!(certificate::ip_san_matches(&cert,"127.0.0.1".parse().unwrap()));assert!(!certificate::ip_san_matches(&cert,"127.0.0.2".parse().unwrap()));assert!(!certificate::ip_san_matches(&cert,"::1".parse().unwrap()));
}
