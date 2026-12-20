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
pub fn inspect(ip:[u8;4],port:u16,host:&str)->(String,String) {
    let fd=anyos_std::net::tcp_connect(&ip,port,1200);
    if fd==u32::MAX {return (String::from("TLS-Metadaten: Verbindung fehlgeschlagen"),String::new());}
    SOCKETS.lock().push((fd,util::now_ms().wrapping_add(5000)));
    libtls::set_transport(send,recv,util::sleep,anyos_std::sys::random);
    let handle=libtls::connect(fd,host);
    let result=if handle>0 {
        let cert=libtls::peer_certificate(handle as u32);
        libtls::close(handle as u32);
        (port_certificate::names(&cert).unwrap_or_else(||String::from("TLS verbunden · Zertifikatnamen nicht verfügbar · Vertrauen nicht geprüft")),port_rules::raw_text(&cert))
    }else{(String::from("TLS-Zertifikat nicht gelesen (Handshake/Timeout); kein Urteil über das Zertifikat"),String::new())};
    SOCKETS.lock().retain(|s|s.0!=fd);
    anyos_std::net::tcp_close(fd);
    result
}
/// One bounded HTTPS GET for product identification. Returns the certificate
/// names and up to `limit` bytes of the raw response. No trust decision is
/// made and nothing is sent but the request line and `Host`.
pub fn get(ip:[u8;4],port:u16,host:&str,path:&str,limit:usize)->(String,Vec<u8>) {
    let fd=anyos_std::net::tcp_connect(&ip,port,1200);
    if fd==u32::MAX {return (String::new(),Vec::new());}
    SOCKETS.lock().push((fd,util::now_ms().wrapping_add(3500)));
    libtls::set_transport(send,recv,util::sleep,anyos_std::sys::random);
    let handle=libtls::connect(fd,host);
    let mut cert=String::new();
    let mut data=Vec::new();
    if handle>0 {
        let h=handle as u32;
        cert=port_certificate::names(&libtls::peer_certificate(h)).unwrap_or_default();
        let request=anyos_std::format!("GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: anysonar/1.0\r\nConnection: close\r\n\r\n",path,host);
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
