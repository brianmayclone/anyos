extern crate alloc;
extern crate self as anyos_std;
pub use std::{format,string::String,vec::Vec};
mod util{pub struct Lock<T>(std::sync::Mutex<T>);impl<T> Lock<T>{pub const fn new(v:T)->Self{Self(std::sync::Mutex::new(v))}pub fn lock(&self)->std::sync::MutexGuard<'_,T>{self.0.lock().unwrap()}}pub fn resolve(_: &str)->Option<[u8;4]>{None}pub fn now_ms()->u32{0}pub fn sleep(_:u32){}}
mod net{pub fn tcp_connect(_:&[u8;4],_:u16,_:u32)->u32{u32::MAX}pub fn tcp_send(_:u32,_:&[u8])->u32{u32::MAX}pub fn tcp_recv_available(_:u32)->u32{u32::MAX}pub fn tcp_recv(_:u32,_:&mut[u8])->u32{u32::MAX}pub fn tcp_close(_:u32){}}
#[path="../apps/anysonar/src/storage_discovery.rs"]mod storage;
#[test]fn target_keys(){assert_eq!(storage::target_names(b"TargetName=iqn.2026-01.test:disk\0TargetAddress=host:3260,1\0TargetName=iqn.2026-01.test:disk\0"),vec!["iqn.2026-01.test:disk"]);}
#[test]fn rejects_uri_injection(){assert!(storage::target_names(b"TargetName=iqn.test/a?password=x\0TargetName=\0").is_empty());}
#[test]fn no_port_only_claim(){assert!(storage::discover([127,0,0,1]).is_empty());}
#[test]fn nvme_record(){let mut b=vec![0;2048];b[8]=1;b[1024]=3;b[1025]=1;b[1026]=2;b[1056..1060].copy_from_slice(b"4420");b[1280..1288].copy_from_slice(b"nqn.test");b[1536..1545].copy_from_slice(b"192.0.2.1");assert_eq!(storage::nvme_records(&b).unwrap(),vec!["nvme+tcp://192.0.2.1:4420/nqn.test"]);b[8]=65;assert!(storage::nvme_records(&b).is_none());}
#[test]fn inspect_rejects_invalid(){for s in ["http://host/","iscsi://u:p@host/","nvme+tcp://host:0/","iscsi://host:abc/","iscsi://host\r\n/"]{assert!(storage::inspect(s).is_err());}}
