extern crate alloc;
extern crate self as anyos_std;
pub use std::{format,string::String,vec::Vec};
mod util {pub fn now_ms()->u32{0}pub fn sleep(_:u32){}}
mod net{pub fn tcp_connect(_:&[u8;4],_:u16,_:u32)->u32{u32::MAX}pub fn tcp_send(_:u32,_:&[u8])->u32{0}pub fn tcp_recv_available(_:u32)->u32{0}pub fn tcp_recv(_:u32,_:&mut[u8])->u32{0}pub fn tcp_close(_:u32){}}
mod port_tls{pub fn options(_:core::net::IpAddr,_:u16,_:&str,_:usize)->(String,Vec<u8>){(String::new(),Vec::new())}}
#[path="../apps/anysonar/src/file_discovery.rs"]mod discovery;
#[test]fn banners(){assert!(discovery::ftp_banner(b"220 Service ready\r\n"));assert!(!discovery::ftp_banner(b"HTTP/1.1 220 Foo\r\n"));assert!(discovery::ssh_banner(b"SSH-2.0-OpenSSH\r\n"));assert!(!discovery::ssh_banner(b"SSH service"));}
#[test]fn dav(){assert!(discovery::dav_response(b"HTTP/1.1 200 OK\r\nDAV: 1,2\r\n\r\n"));assert!(!discovery::dav_response(b"HTTP/1.1 200 OK\r\nServer: DAV\r\n\r\n"));assert!(!discovery::dav_response(b"HTTP/1.1 200 OK\r\n\r\nDAV: 1\r\n"));}

mod drive_transport { pub struct Stream; impl Stream {pub fn connect(_:&str,_:u16,_:bool)->Result<Self,String>{Err("stub".into())}pub fn ip(&self)->core::net::IpAddr{unreachable!("stub cannot connect")}pub fn start_tls(&mut self)->Result<(),String>{Err("stub".into())}pub fn write_all(&mut self,_:&[u8])->Result<(),String>{Err("stub".into())}pub fn read(&mut self,_:&mut[u8])->Result<usize,String>{Ok(0)}pub fn read_line(&mut self,_:usize)->Result<String,String>{Err("stub".into())}}}
#[test]fn framing(){assert_eq!(discovery::http_body("HTTP/1.1 207 Multi\r\nTransfer-Encoding: chunked",b"3\r\nabc\r\n0\r\n\r\n").unwrap(),b"abc");assert!(discovery::http_body("HTTP/1.1 207\r\nContent-Length: 4",b"abc").is_err());assert!(discovery::http_body("HTTP/1.1 207\r\nContent-Length: 3\r\nTransfer-Encoding: chunked",b"abc").is_err());assert!(discovery::http_body("HTTP/1.1 207\r\nTransfer-Encoding: chunked",b"4\r\nabc").is_err());}

#[test]fn ftp_path(){assert_eq!(discovery::decode_ftp_path("/B%C3%BCro%20Team").unwrap(),"/Büro Team");for p in ["/%0d","/%0A","/%00","/%xx","/%"]{assert!(discovery::decode_ftp_path(p).is_err());}}
