#[path="domain_compare.rs"] mod domain_compare;
use crate::{App,util::{Lock,Pool},ui::{self,Rect,Act,BtnStyle}};
use anyos_std::String;
static HOST:Lock<String>=Lock::new(String::new());
static CA:Lock<String>=Lock::new(String::new());
static RESULT:Lock<String>=Lock::new(String::new());
static RUN:core::sync::atomic::AtomicBool=core::sync::atomic::AtomicBool::new(false);
use core::sync::atomic::Ordering;
fn hostname(input:&str)->Result<String,&'static str>{
 let text=input.trim();let text=text.strip_prefix("https://").or_else(||text.strip_prefix("http://")).unwrap_or(text);let text=text.split('/').next().unwrap_or("");
 if text.is_empty()||text.len()>253||text.bytes().any(|b|b.is_ascii_control()||b.is_ascii_whitespace()||b==b'@'){return Err("Hostname, IP oder HTTP(S)-URL eingeben");}
 if text.contains(':')&&crate::address::Target::parse(text).is_err(){return Err("Port separat nicht unterstützt; HTTPS nutzt 443");}
 Ok(String::from(text))
}
pub fn start(pool:&mut Pool,host:&str,ca:&str)->Result<(),&'static str>{
 let host=hostname(host)?;
 if RUN.swap(true,Ordering::AcqRel){return Err("Zertifikatsabfrage läuft");}
 *HOST.lock()=host;*CA.lock()=String::from(ca);*RESULT.lock()=String::from("Zertifikat wird gelesen…");
 if !pool.spawn(run,"sonar-cert"){RUN.store(false,Ordering::Release);return Err("Worker konnte nicht starten");}Ok(())
}
fn run(){let host=HOST.lock().clone();let mut path=CA.lock().clone();
 if path.is_empty(){path=String::from("/System/etc/ssl/certs/ca-certificates.crt");}
 let mut roots=load_roots(&path);if roots.is_empty()&&path=="/System/etc/ssl/certs/ca-certificates.crt" { roots=crate::port_certificate::trust_roots(include_bytes!("../resources/ca-certificates.crt")); }let mut clock=[0u8;8];let time_ok=anyos_std::sys::time(&mut clock)!=u32::MAX;
 let days=crate::port_certificate::calendar_days(u16::from_le_bytes([clock[0],clock[1]]) as u32,clock[2] as u32,clock[3] as u32);
 let result=match crate::util::resolve_target(&host){Ok(t)=>{if roots.is_empty(){String::from("Keine CA verfügbar. Explizite PEM-/DER-CA-Datei angeben; kein Vertrauensurteil.")}else if !time_ok||days.is_none(){String::from("Systemzeit ungültig; Zertifikat nicht geprüft")}else{crate::port_tls::inspect_verified_target(&t,443,&host,&roots,days.unwrap(),clock[4] as u32*3600+clock[5] as u32*60+clock[6] as u32)}},Err(e)=>e};*RESULT.lock()=result;RUN.store(false,Ordering::Release);}
fn load_roots(path:&str)->anyos_std::Vec<anyos_std::Vec<u8>>{
 let fd=anyos_std::fs::open(path,0);if fd==u32::MAX{return anyos_std::Vec::new();}let mut bytes=anyos_std::Vec::new();let mut buf=[0u8;4096];while bytes.len()<=1024*1024{let n=anyos_std::fs::read(fd,&mut buf) as usize;if n==0||n>buf.len(){break;}bytes.extend_from_slice(&buf[..n]);}anyos_std::fs::close(fd);if bytes.len()>1024*1024{return anyos_std::Vec::new();}crate::port_certificate::trust_roots(&bytes)
}
pub fn draw_tools(app:&mut App,area:Rect){
 let b=crate::page_sonar::header(app,area,"Alltagswerkzeuge","IPv4/IPv6 berechnen und DNS/Zertifikate prüfen");
 app.want_field(crate::TF_SUBNET,Rect::new(b.x,b.y,b.w/2-8,34),"IP/Präfix");
 app.want_field(crate::TF_CERT,Rect::new(b.x+b.w/2,b.y,b.w/2-8,34),"TLS-Hostname · Port 443");
 ui::button(&mut app.ui,Rect::new(b.x,b.y+48,190,34),"Zertifikat lesen",Act::CertStart,BtnStyle::Primary,!RUN.load(Ordering::Acquire));
 let compact=b.w<425;
 let ca_x=if compact {b.x}else{b.x+205};
 let ca_y=b.y+if compact {90}else{48};
 let ca_w=if compact {b.w}else{b.w-205};
 app.want_field(crate::TF_CERT_CA,Rect::new(ca_x,ca_y,(ca_w-120).max(1),34),"CA-Datei PEM/DER (leer = System)");
 ui::button(&mut app.ui,Rect::new(ca_x+ca_w-110,ca_y,110,34),"Durchsuchen",Act::CertChoosePath,BtnStyle::Secondary,true);
 let b=if compact {Rect::new(b.x,b.y+48,b.w,b.h-48)}else{b};
 ui::button(&mut app.ui,Rect::new(b.x,b.y+90,180,30),"Domain prüfen",Act::DomainStart,BtnStyle::Secondary,!RUN.load(Ordering::Acquire));
 ui::button(&mut app.ui,Rect::new(b.x+190,b.y+90,260,30),if PUBLIC.load(Ordering::Acquire){"Cloudflare-Vergleich: an"}else{"Cloudflare-Vergleich: aus"},Act::DomainConsent,BtnStyle::Secondary,!RUN.load(Ordering::Acquire));
 ui::button(&mut app.ui,Rect::new(b.x+460,b.y+90,140,30),"ARP prüfen",Act::SubnetProbe,BtnStyle::Secondary,!RUN.load(Ordering::Acquire));
 ui::button(&mut app.ui,Rect::new(b.x,b.y+124,110,30),"Kopieren",Act::ToolsCopy,BtnStyle::Secondary,true);
 ui::button(&mut app.ui,Rect::new(b.x,b.y+160,220,30),if app.report_private{"Bericht: mit Zieldaten"}else{"Bericht: geschwärzt"},Act::ReportPrivate,BtnStyle::Secondary,true);
 ui::button(&mut app.ui,Rect::new(b.x+230,b.y+160,180,30),"Bericht kopieren",Act::ReportCopy,BtnStyle::Secondary,true);
 ui::button(&mut app.ui,Rect::new(b.x+420,b.y+160,180,30),"Bericht speichern",Act::ReportSave,BtnStyle::Secondary,true);
 let input=app.field_text(crate::TF_SUBNET); let cert=RESULT.lock().clone();
 crate::page_tools::draw(&mut app.ui,Rect::new(b.x,b.y+202,b.w,b.h-202),&input,&cert);
}
pub fn draw_speed(app:&mut App,area:Rect){
 let area=Rect::new(area.x,area.y+20,area.w,area.h-20);
 let running=crate::speed::STATE.lock().running;
 let w=(area.w-16)/2;
 app.want_field(crate::TF_SPEED,Rect::new(area.x,area.y,(w-120).max(1),32),"Testlaufwerk (Ordner)");
 ui::button(&mut app.ui,Rect::new(area.x+w-110,area.y,110,32),"Durchsuchen",Act::SpeedChoosePath,BtnStyle::Secondary,!running);
 ui::button(&mut app.ui,Rect::new(area.x+w+16,area.y,180,32),"Laufwerk messen",Act::SpeedStart,BtnStyle::Primary,!running);
 app.want_field(crate::TF_SPEED_HOST,Rect::new(area.x,area.y+56,w,32),"LAN-Gegenstelle (Client)");
 app.want_field(crate::TF_SPEED_PORT,Rect::new(area.x+w+16,area.y+56,95,32),"TCP-Port");
 ui::button(&mut app.ui,Rect::new(area.x,area.y+104,180,32),"LAN-Test starten",Act::SpeedPeerClient,BtnStyle::Primary,!running);
 ui::button(&mut app.ui,Rect::new(area.x+190,area.y+104,180,32),"Testserver starten",Act::SpeedPeerServer,BtnStyle::Secondary,!running);
 app.want_field(crate::TF_SPEED_URL,Rect::new(area.x,area.y+156,area.w.min(650),32),"Eigener HTTP-GET/POST-Messendpunkt");
 ui::button(&mut app.ui,Rect::new(area.x,area.y+200,230,32),if app.speed_consent{"Endpunkt bestätigt"}else{"Testendpunkt zustimmen"},Act::SpeedConsent,BtnStyle::Secondary,!running);
 ui::button(&mut app.ui,Rect::new(area.x+240,area.y+200,150,32),"HTTP messen",Act::SpeedHttp,BtnStyle::Primary,!running&&app.speed_consent);
 ui::button(&mut app.ui,Rect::new(area.x+400,area.y+200,120,32),"Abbrechen",Act::SpeedStop,BtnStyle::Secondary,running);
 crate::page_speed::draw(&mut app.ui.fb,Rect::new(area.x,area.y+246,area.w,area.h-246));
}

/// Explicit public-DNS consent is passed by the UI for each comparison.
pub fn domain_start(pool:&mut Pool,host:&str,public:bool)->Result<(),&'static str>{
 let host=hostname(host)?;
 if RUN.swap(true,Ordering::AcqRel){return Err("Werkzeug läuft bereits");}
 *HOST.lock()=host;PUBLIC.store(public,Ordering::Release);
 *RESULT.lock()=String::from("Domain wird geprüft…");
 if !pool.spawn(domain_run,"sonar-domain"){RUN.store(false,Ordering::Release);return Err("Worker konnte nicht starten");}Ok(())
}
pub static PUBLIC:core::sync::atomic::AtomicBool=core::sync::atomic::AtomicBool::new(false);
fn domain_run(){
 use anyos_std::{format,Vec};
 let host=HOST.lock().clone();let cfg=crate::util::net_cfg();let cfg6=crate::util::net_cfg6();
 let use_v6=cfg.ip==[0;4]&&cfg6.dns!=[0;16];
 let system=if use_v6{core::net::IpAddr::from(cfg6.dns)}else{core::net::IpAddr::from(cfg.dns)};
 let reference=if use_v6{"2606:4700:4700::1111".parse().unwrap()}else{core::net::IpAddr::from([1,1,1,1])};
 let public=PUBLIC.load(Ordering::Acquire);let mut compared=false;let mut complete=true;let mut differs=false;
 let mut comparison=domain_compare::Comparison::default();
 let mut lines=Vec::new();
 for ty in [crate::dns::T_A,crate::dns::T_AAAA,crate::dns::T_CNAME,crate::dns::T_MX,crate::dns::T_NS,crate::dns::T_TXT] {
   let local=crate::dns::query_ip(system,&host,ty,1500);
   match local {
    Ok(a)=>{
      let mut values:Vec<String>=a.records.iter().filter(|r|r.section==0&&r.rtype==ty).map(|r|r.data.clone()).collect();values.sort();values.dedup();
      lines.push(format!("{} {} · {}",crate::dns::type_name(ty),crate::dns::rcode_name(a.rcode),values.join(", ")));
      if !matches!(a.rcode,0|3){complete=false;}
      if public {match crate::dns::query_ip(reference,&host,ty,1500){
       Ok(other)=>{let local_values=a.records.iter().filter(|r|r.section==0&&r.rtype==ty).map(|r|r.data.clone()).collect();let reference_values=other.records.iter().filter(|r|r.section==0&&r.rtype==ty).map(|r|r.data.clone()).collect();comparison.observe(Some((a.rcode,local_values)),Some((other.rcode,reference_values)));compared=true;if !matches!(other.rcode,0|3){complete=false;}let mut external:Vec<String>=other.records.iter().filter(|r|r.section==0&&r.rtype==ty).map(|r|r.data.clone()).collect();external.sort();external.dedup();differs|=a.rcode!=other.rcode||values!=external;},
       Err(e)=>{comparison.observe(None,None);complete=false;lines.push(format!("Öffentlicher Resolver nicht geprüft: {}",e));}
      }}
      if a.rcode==3 {lines.push(String::from("Domain laut Systemresolver nicht vorhanden (NXDOMAIN)."));break;}
    },Err(e)=>{comparison.observe(None,None);complete=false;lines.push(format!("System-DNS: {}",e));}
   }
 }
 if let Some(active)=comparison.evidence(public){crate::security::observe(&host,"dns-difference","DNS-Resolver liefern unterschiedliche Antworten","CDN, Cache und Filter prüfen. Unterschied ist kein Manipulationsnachweis.",3,active);}
 if differs{lines.push(String::from("Resolver unterscheiden sich. CDN, Cache oder Filter möglich; kein Manipulationsnachweis."));}
 if !complete&&public{lines.push(String::from("DNS-Vergleich unvollständig; frühere Hinweise bleiben erhalten."));}
 if let Ok(target)=crate::util::resolve_target(&host){
  if target.zone.is_none(){let https=crate::util::connect_ip(target.ip,443,1500);if https!=u32::MAX{anyos_std::net::tcp_close(https);lines.push(String::from("HTTPS-Port 443 von hier erreichbar"));}else{lines.push(String::from("HTTPS-Port 443 von hier nicht erreichbar"));}let fd=crate::util::connect_ip(target.ip,80,1500);if fd!=u32::MAX{let req=format!("HEAD / HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",host);let n=anyos_std::net::tcp_send(fd,req.as_bytes());let deadline=crate::util::now_ms();let mut buf=[0u8;512];let mut status=String::from("HTTP-Verbindung möglich, keine Antwort");if n==req.len() as u32 {while crate::util::now_ms().wrapping_sub(deadline)<2000{if anyos_std::net::tcp_recv_available(fd)>0{let got=anyos_std::net::tcp_recv(fd,&mut buf) as usize;if got<=buf.len(){status=String::from(core::str::from_utf8(&buf[..got]).unwrap_or("").lines().next().unwrap_or("Unlesbare HTTP-Antwort"));}break;}crate::util::sleep(10);}}anyos_std::net::tcp_close(fd);lines.push(status);}else{lines.push(String::from("HTTP von hier nicht erreichbar. Aussage gilt nur für diesen Standort."));}}
 }
 *RESULT.lock()=lines.join(" · ");RUN.store(false,Ordering::Release);
}

pub fn subnet_probe(pool:&mut Pool,input:&str)->Result<(),&'static str>{
 let subnet=crate::subnet::calculate(input)?;let core::net::IpAddr::V4(ip)=subnet.address else{return Err("ARP-Probe gilt nur für IPv4");};
 let cfg=crate::util::net_cfg();let octets=ip.octets();if !crate::util::is_root() && !octets.iter().zip(cfg.ip).zip(cfg.mask).all(|((&a,b),m)|a&m==b&m){return Err("ARP-Probe nur im eigenen Netz");}
 if RUN.swap(true,Ordering::AcqRel){return Err("Werkzeug läuft bereits");}
 *HOST.lock()=anyos_std::format!("{}",ip);if !pool.spawn(probe_run,"sonar-arp"){RUN.store(false,Ordering::Release);return Err("Worker konnte nicht starten");}Ok(())
}
fn probe_run(){
 let host=HOST.lock().clone();let result=if let Ok(ip)=host.parse::<core::net::Ipv4Addr>(){let octets=ip.octets();if anyos_std::net::arp_sweep(&octets,1)==u32::MAX{String::from("ARP-Probe verweigert oder fehlgeschlagen")}else{crate::util::sleep(1200);let seen=anyos_std::net::arp_table_aged().iter().any(|e|e.ip==octets);if seen{String::from("Adresse im ARP-Cache belegt. Nicht als statische Adresse verwenden.")}else{String::from("Keine ARP-Antwort beobachtet. Das beweist keine freie Adresse; schlafende Geräte und DHCP-Belegung prüfen.")}}}else{String::from("Ungültige Adresse")};*RESULT.lock()=result;RUN.store(false,Ordering::Release);
}

pub fn report()->String{RESULT.lock().clone()}

/// Explicit isolated fixture entry point. Never imports its CA into user trust.
pub fn acceptance(endpoint:&str,ca_path:&str){
 let Ok(endpoint)=endpoint.parse::<core::net::SocketAddr>() else{anyos_std::println!("TOOLS_SELFTEST_FAIL endpoint {:?}",endpoint);return;};
 let roots=load_roots(ca_path);if roots.is_empty(){anyos_std::println!("TOOLS_SELFTEST_FAIL fixture-ca");return;}
 let mut clock=[0u8;8];if anyos_std::sys::time(&mut clock)==u32::MAX{anyos_std::println!("TOOLS_SELFTEST_FAIL clock");return;}
 let Some(days)=crate::port_certificate::calendar_days(u16::from_le_bytes([clock[0],clock[1]]) as u32,clock[2] as u32,clock[3] as u32)else{return;};let seconds=clock[4] as u32*3600+clock[5] as u32*60+clock[6] as u32;
 let good=crate::port_tls::inspect_verified_at(endpoint.ip(),endpoint.port(),"localhost",&roots,days,seconds);
 let wrong=crate::port_tls::inspect_verified_at(endpoint.ip(),endpoint.port(),"wrong.invalid",&roots,days,seconds);
 let expired=crate::port_tls::inspect_verified_at(endpoint.ip(),endpoint.port(),"localhost",&roots,days+30,seconds);
 let ok=good.contains("gegen gewählte CA bestätigt")&&wrong.contains("BearSSL 56")&&expired.contains("BearSSL 54");
 anyos_std::println!("TLS_FIXTURE good={} wrong={} expired={}",good,wrong,expired);
 anyos_std::println!("TOOLS_SELFTEST_{}",if ok{"OK"}else{"FAIL"});
}
