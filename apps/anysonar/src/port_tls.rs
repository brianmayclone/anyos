//! TLS metadata using the established TLS library and finite I/O deadlines.
use crate::{util,port_certificate,port_rules};
use anyos_std::{String,Vec};
static SOCKETS: util::Lock<Vec<(u32,u32)>>=util::Lock::new(Vec::new());
fn remaining(fd:u32)->bool {
    SOCKETS.lock().iter().find(|s|s.0==fd).map(|s|s.1.wrapping_sub(util::now_ms()) as i32>0).unwrap_or(false)
}
fn send(fd:u32,data:&[u8])->i32 {
    if !remaining(fd) {return -1;}
    let n=anyos_std::net::tcp_send(fd,data); if n==u32::MAX {-1}else{n as i32}
}
fn recv(fd:u32,buf:&mut[u8])->i32 {
    while remaining(fd) {
        let available=anyos_std::net::tcp_recv_available(fd);
        if available>=u32::MAX-1 {return -1;}
        if available>0 {
            let n=anyos_std::net::tcp_recv(fd,buf);return if n==u32::MAX {-1}else{n as i32};
        }
        util::sleep(10);
    }
    -1
}
pub fn inspect(ip:impl Into<core::net::IpAddr>,port:u16,host:&str)->(String,String) {
    let fd=util::connect_ip(ip.into(),port,1200);
    if fd==u32::MAX {return (String::from("TLS metadata: connection failed"),String::new());}
    SOCKETS.lock().push((fd,util::now_ms().wrapping_add(5000)));
    libtls::set_transport(send,recv,util::sleep,anyos_std::sys::random);
    let handle=libtls::connect_to_inspect(fd,host);
    let result=if handle>0 {
        let cert=libtls::peer_certificate(handle as u32);
        libtls::close(handle as u32);
        (port_certificate::names(&cert).unwrap_or_else(||String::from("TLS connected · certificate names not available · trust not checked")),port_rules::raw_text(&cert))
    }else{(String::from("TLS certificate not read (handshake/timeout); no verdict on the certificate"),String::new())};
    SOCKETS.lock().retain(|s|s.0!=fd);
    anyos_std::net::tcp_close(fd);
    result
}
/// One bounded HTTPS GET for product identification. Returns the certificate
/// names and up to `limit` bytes of the raw response. No trust decision is
/// made and nothing is sent but the request line and `Host`.
pub fn get(ip:impl Into<core::net::IpAddr>,port:u16,host:&str,path:&str,limit:usize)->(String,Vec<u8>) {
 request_method(ip,port,host,path,limit,"GET")
}
pub fn options(ip:impl Into<core::net::IpAddr>,port:u16,host:&str,limit:usize)->(String,Vec<u8>) {request_method(ip,port,host,"/",limit,"OPTIONS")}
fn request_method(ip:impl Into<core::net::IpAddr>,port:u16,host:&str,path:&str,limit:usize,method:&str)->(String,Vec<u8>) {
    let fd=util::connect_ip(ip.into(),port,1200);
    if fd==u32::MAX {return (String::new(),Vec::new());}
    SOCKETS.lock().push((fd,util::now_ms().wrapping_add(3500)));
    libtls::set_transport(send,recv,util::sleep,anyos_std::sys::random);
    let handle=libtls::connect_to_inspect(fd,host);
    let mut cert=String::new();
    let mut data=Vec::new();
    if handle>0 {
        let h=handle as u32;
        cert=port_certificate::names(&libtls::peer_certificate(h)).unwrap_or_default();
        let authority=crate::address::Target::parse(host).map(|t|t.authority(port)).unwrap_or_else(|_|anyos_std::format!("{}:{}",host,port));
        let request=anyos_std::format!("{} {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: anysonar/1.0\r\nConnection: close\r\n\r\n",method,path,authority);
        if libtls::send(h,request.as_bytes())>0 {
            let mut buf=[0u8;1024];
            while data.len()<limit {
                let n=libtls::recv(h,&mut buf);
                if n<=0 {break;}
                data.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
            }
        }
        libtls::close(h);
    }
    SOCKETS.lock().retain(|s|s.0!=fd);
    anyos_std::net::tcp_close(fd);
    data.truncate(limit);
    (cert,data)
}

/// Diagnostic handshake and explicit-anchor verification. Application TLS policy is unchanged.
pub fn inspect_verified(ip:core::net::IpAddr,host:&str,roots:&[Vec<u8>],days:u32,seconds:u32)->String {
 inspect_verified_at(ip,443,host,roots,days,seconds)
}
/// Validate scope before connecting. The active backend maps loopback to 2 and physical link to 1.
pub fn inspect_verified_target(target:&crate::address::Target,port:u16,host:&str,roots:&[Vec<u8>],days:u32,seconds:u32)->String {
 if let Err(error)=util::validate_target(target){return error;}
 let canonical=if crate::address::Target::parse(host).is_ok(){anyos_std::format!("{}",target.ip)}else{String::from(host)};
 inspect_verified_at(target.ip,port,&canonical,roots,days,seconds)
}
pub fn inspect_verified_at(ip:core::net::IpAddr,port:u16,host:&str,roots:&[Vec<u8>],days:u32,seconds:u32)->String {
 let fd=util::connect_ip(ip,port,1200);if fd==u32::MAX{return String::from("TLS connection failed");}
 SOCKETS.lock().push((fd,util::now_ms().wrapping_add(5000)));
 libtls::set_transport(send,recv,util::sleep,anyos_std::sys::random);
 let handle=libtls::connect_to_inspect(fd,host);
 let result=if handle>0 {let cert=libtls::peer_certificate(handle as u32);let negotiated=libtls::negotiated(handle as u32);let chain=libtls::peer_chain(handle as u32);libtls::close(handle as u32);
 let mut metadata=port_certificate::names(&cert).unwrap_or_default();
 if let Some((_,end))=port_certificate::validity(&cert){if let Some(last)=port_certificate::calendar_days(end[0],end[1],end[2]){metadata.push_str(&tr!(" · valid until {}-{}-{} · {} days",format_args!("{:04}", end[0]),format_args!("{:02}", end[1]),format_args!("{:02}", end[2]),last as i64-days as i64));}}
 let mut validation=Err(62);for root in roots {validation=port_certificate::verify_chain(&chain,root,host,days,seconds);if validation.is_ok(){break;}}
 if validation.is_ok(){metadata=metadata.replace(" · trust not checked","");}
 let text=match validation {Ok(())=>String::from("Trust, host name and validity confirmed against the selected CA"),Err(code)=>tr!("Certificate check failed (BearSSL {})",code)};
 crate::security::observe(host,"certificate-validation","Certificate check failed","Check certificate chain, host name, system time and the selected CA.",8,validation.is_err());
 tr!("{} · {} · {}",text,negotiated,metadata)
 }else{String::from("TLS handshake failed; certificate not checked")};
 SOCKETS.lock().retain(|s|s.0!=fd);anyos_std::net::tcp_close(fd);result
}

/// Register a file-client socket using the same immutable TLS callbacks as diagnostics.
pub fn track_transport(fd:u32,timeout:u32){
 SOCKETS.lock().push((fd,util::now_ms().wrapping_add(timeout.min(15000))));
 libtls::set_transport(send,recv,util::sleep,anyos_std::sys::random);
}
pub fn untrack_transport(fd:u32){SOCKETS.lock().retain(|s|s.0!=fd);}
