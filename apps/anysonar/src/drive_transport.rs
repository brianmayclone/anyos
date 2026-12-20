//! Finite file-client transport. TLS credentials follow chain/hostname/time validation.
use anyos_std::{String,Vec};
use crate::{util,port_tls,port_certificate};
pub struct Stream {fd:u32,tls:Option<u32>,host:String,ip:core::net::IpAddr,started:u32,poisoned:bool}
impl Stream {
 pub fn connect(host:&str,port:u16,tls:bool)->Result<Self,String>{
  let target=util::resolve_target(host)?;util::validate_target(&target)?;
  let fd=util::connect_ip(target.ip,port,1200);if fd==u32::MAX{return Err("Verbindung fehlgeschlagen".into());}
  let mut stream=Self{fd,tls:None,host:host.into(),ip:target.ip,started:util::now_ms(),poisoned:false};
  if tls{stream.start_tls()?;}Ok(stream)
 }
 pub fn ip(&self)->core::net::IpAddr{self.ip}
 fn alive(&self)->Result<(),String>{if self.poisoned{return Err("TLS-Verbindung nicht validiert".into());}if util::now_ms().wrapping_sub(self.started)>=15000{Err("Verbindungszeit überschritten".into())}else{Ok(())}}
 pub fn start_tls(&mut self)->Result<(),String>{
  self.alive()?;if self.tls.is_some(){return Err("TLS bereits aktiv".into());}
  self.poisoned=true;
  port_tls::track_transport(self.fd,15000u32.saturating_sub(util::now_ms().wrapping_sub(self.started)));
  let handle=libtls::connect(self.fd,&self.host);if handle<=0{return Err("TLS-Handshake fehlgeschlagen".into());}self.tls=Some(handle as u32);
  let roots=roots();let mut clock=[0u8;8];
  if anyos_std::sys::time(&mut clock)==u32::MAX{return Err("Systemzeit fehlt".into());}
  let days=port_certificate::calendar_days(u16::from_le_bytes([clock[0],clock[1]]) as u32,clock[2]as u32,clock[3]as u32).ok_or_else(||String::from("Systemzeit ungültig"))?;
  let seconds=clock[4]as u32*3600+clock[5]as u32*60+clock[6]as u32;
  let chain=libtls::peer_chain(handle as u32);
  if !roots.iter().any(|root|port_certificate::verify_chain(&chain,root,&self.host,days,seconds).is_ok()){return Err("TLS-Zertifikat nicht vertrauenswürdig oder falscher Host/Zeitraum".into());}
  self.poisoned=false;self.alive()
 }
 pub fn write_all(&mut self,data:&[u8])->Result<(),String>{let mut pos=0;while pos<data.len(){self.alive()?;let n=if let Some(t)=self.tls{libtls::send(t,&data[pos..])}else{let n=anyos_std::net::tcp_send(self.fd,&data[pos..]);if n==u32::MAX{-1}else{n as i32}};if n<0{return Err("Senden fehlgeschlagen".into());}if n==0{util::sleep(5);}else{pos+=n as usize;}}Ok(())}
 pub fn read(&mut self,buf:&mut[u8])->Result<usize,String>{if buf.is_empty(){return Ok(0);}loop{self.alive()?;if let Some(t)=self.tls{let n=libtls::recv(t,buf);return if n<0{Err("TLS-Lesen fehlgeschlagen".into())}else{Ok(n as usize)};}let available=anyos_std::net::tcp_recv_available(self.fd);if available>=u32::MAX-1{return Ok(0);}if available>0{let n=anyos_std::net::tcp_recv(self.fd,buf);return if n==u32::MAX{Err("Lesen fehlgeschlagen".into())}else{Ok(n as usize)};}util::sleep(5);}}
 pub fn read_line(&mut self,limit:usize)->Result<String,String>{let mut bytes=Vec::new();while bytes.len()<limit{let mut one=[0];if self.read(&mut one)?==0{return Err("Verbindung vor Zeilenende geschlossen".into());}bytes.push(one[0]);if one[0]==b'\n'{return String::from_utf8(bytes).map_err(|_|"Antwort ist kein UTF-8".into());}}Err("Antwortzeile zu lang".into())}
}
impl Drop for Stream{fn drop(&mut self){if let Some(t)=self.tls{libtls::close(t);}port_tls::untrack_transport(self.fd);anyos_std::net::tcp_close(self.fd);}}
fn roots()->Vec<Vec<u8>>{
 let mut bytes=Vec::new();let fd=anyos_std::fs::open("/System/etc/ssl/certs/ca-certificates.crt",0);
 if fd!=u32::MAX{let mut buf=[0u8;4096];while bytes.len()<=1024*1024{let n=anyos_std::fs::read(fd,&mut buf)as usize;if n==0||n>buf.len(){break;}bytes.extend_from_slice(&buf[..n]);}anyos_std::fs::close(fd);}
 if bytes.len()>1024*1024{return Vec::new();}let parsed=port_certificate::trust_roots(&bytes);if parsed.is_empty(){port_certificate::trust_roots(include_bytes!("../resources/ca-certificates.crt"))}else{parsed}
}
