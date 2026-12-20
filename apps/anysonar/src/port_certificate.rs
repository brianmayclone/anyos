//! Bounded certificate metadata and established X.509 chain validation.
use anyos_std::{format,String,Vec};

fn tlv(data:&[u8])->Option<(u8,&[u8],usize)> {
    let tag=*data.first()?; let first=*data.get(1)?;
    let (n,header)=if first<128 {(first as usize,2)}else{
        let count=(first&127) as usize;
        if count==0 || count>4 {return None;}
        let mut n=0usize;for b in data.get(2..2+count)? {n=n.checked_mul(256)?.checked_add(*b as usize)?;}
        (n,2+count)
    };
    let end=header.checked_add(n)?;
    Some((tag,data.get(header..end)?,end))
}
fn items(mut data:&[u8])->Vec<(u8,&[u8])> {
    let mut out=Vec::new();
    while !data.is_empty() && out.len()<256 {
        let Some((tag,value,n))=tlv(data) else {break};
        out.push((tag,value)); data=&data[n..];
    }
    out
}
fn text(data:&[u8])->String {
    String::from_utf8_lossy(data).chars().filter(|c|!c.is_control()).take(253).collect()
}
pub fn names(der:&[u8])->Option<String> {
    let (tag,cert,_)=tlv(der)?;if tag!=0x30 {return None;}
    let (tag,tbs,_)=tlv(cert)?;if tag!=0x30 {return None;}
    let fields=items(tbs);let skip=if fields.first()?.0==0xa0 {1}else{0};
    let (tag,subject)=*fields.get(skip+4)?;if tag!=0x30 {return None;}
    let mut cn=String::new();
    for (_,set) in items(subject) {for (_,seq) in items(set) {
        let attr=items(seq);
        if attr.first()==Some(&(6,&[0x55,4,3][..])) {if let Some((tag,val))=attr.get(1) {if matches!(tag,0x0c|0x13|0x16) {cn=text(val);}}}
    }}
    let mut san=Vec::new();
    for (tag,field) in fields.iter().skip(skip+6) {
        if *tag!=0xa3 {continue;}
        let Some((0x30,extensions,_))=tlv(field) else {continue};
        for (_,extension) in items(extensions) {
            let e=items(extension);
            if e.first()!=Some(&(6,&[0x55,0x1d,0x11][..])) {continue;}
            let Some((_,octets))=e.iter().find(|e|e.0==4) else {continue};
            let Some((0x30,names,_))=tlv(octets) else {continue};
            for (tag,value) in items(names) {if san.len()>=16 {break;}
                match tag {0x82=>san.push(text(value)),0x87 if value.len()==4=>san.push(format!("{}.{}.{}.{}",value[0],value[1],value[2],value[3])),
                    0x87 if value.len()==16=> {let groups:Vec<String>=value.chunks(2).map(|b|format!("{:x}",u16::from_be_bytes([b[0],b[1]]))).collect();san.push(groups.join(":"));},_=>{}}
            }
        }
    }
    let issuer=fields.get(skip+2).map(|(_,v)| distinguished(v)).unwrap_or_default();
    let validity=fields.get(skip+3).map(|(_,v)|items(v).iter().map(|(_,v)|text(v)).collect::<Vec<_>>().join(" – ")).unwrap_or_default();
    let self_issued=fields.get(skip+2).map(|(_,v)|*v==subject).unwrap_or(false);
    Some(format!("Aussteller {} · Zeitraum {} · selbst ausgestellt {} · CN: {} · SAN: {} · nicht als vertrauenswürdig geprüft",issuer,validity,if self_issued{"ja (Signatur ungeprüft)"}else{"nein"},if cn.is_empty(){"—"}else{&cn},if san.is_empty(){String::from("—")}else{san.join(", ")}))
}

fn distinguished(data:&[u8])->String {
 let mut out=Vec::new();for (_,set) in items(data) {for (_,seq) in items(set) {let attr=items(seq);if let Some((_,v))=attr.get(1){out.push(text(v));}}}out.join(", ")
}

/// RFC 6125-style DNS wildcard matching, limited to a complete leftmost label.
pub fn dns_matches(pattern:&str,host:&str)->bool {
 let p=pattern.trim_end_matches('.').to_ascii_lowercase();let h=host.trim_end_matches('.').to_ascii_lowercase();
 if let Some(suffix)=p.strip_prefix("*."){if suffix.split('.').count()<2{return false;}if let Some((label,tail))=h.split_once('.'){return !label.is_empty()&&tail==suffix;}return false;}
 !p.contains('*')&&p==h
}
/// Canonical UTC timestamp from DER UTCTime/GeneralizedTime; rejects bad dates.
pub fn utc_date(value:&str)->Option<[u32;6]>{
 let b=value.as_bytes();if !value.ends_with('Z')||!matches!(b.len(),13|15){return None;}
 let offset=if b.len()==13{0}else{2};
 let number=|start:usize,n:usize|->Option<u32>{let s=value.get(start..start+n)?;if !s.bytes().all(|b|b.is_ascii_digit()){return None;}s.parse().ok()};
 let y=if offset==0{let y=number(0,2)?;if y>=50{1900+y}else{2000+y}}else{number(0,4)?};
 let m=number(2+offset,2)?;let d=number(4+offset,2)?;let hh=number(6+offset,2)?;let mm=number(8+offset,2)?;let ss=number(10+offset,2)?;
 let leap=y%4==0&&(y%100!=0||y%400==0);let days=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2=>if leap{29}else{28},_=>return None};
 if d==0||d>days||hh>23||mm>59||ss>59{return None;}Some([y,m,d,hh,mm,ss])
}

/// Verify an explicitly anchored DER chain with BearSSL. `days` is the
/// proleptic Gregorian day count since year 0, as required by BearSSL.
/// No network retrieval or trust-on-first-use is performed.
pub fn verify_chain(chain:&[u8],root:&[u8],host:&str,days:u32,seconds:u32)->Result<(),u32>{
 if chain.is_empty()||chain.len()>1024*1024||root.is_empty()||root.len()>65536||host.is_empty()||host.len()>253||host.contains('\0')||seconds>=86400{return Err(0xffff);}
 let literal=host.trim_start_matches('[').trim_end_matches(']').parse::<core::net::IpAddr>().ok();
 if let Some(ip)=literal {let Some(n)=chain.get(..4).map(|b|u32::from_le_bytes([b[0],b[1],b[2],b[3]]) as usize) else{return Err(0xffff);};let Some(leaf)=chain.get(4..4+n) else{return Err(0xffff);};if !ip_san_matches(leaf,ip){return Err(56);}}
 let mut hostname=host.as_bytes().to_vec();hostname.push(0);
 unsafe extern "C" {fn anysonar_verify_chain(chain:*const u8,chain_len:usize,root:*const u8,root_len:usize,host:*const u8,days:u32,seconds:u32)->u32;}
 let result=unsafe{anysonar_verify_chain(chain.as_ptr(),chain.len(),root.as_ptr(),root.len(),if literal.is_some(){core::ptr::null()}else{hostname.as_ptr()},days,seconds)};
 if result==0 {Ok(())}else{Err(result)}
}

pub fn trust_roots(data:&[u8])->Vec<Vec<u8>>{
 let mut roots=Vec::new();if data.first()==Some(&0x30){roots.push(data.to_vec());return roots;}
 let Ok(text)=core::str::from_utf8(data) else{return roots;};
 for part in text.split("-----BEGIN CERTIFICATE-----").skip(1).take(256){let Some((encoded,_))=part.split_once("-----END CERTIFICATE-----") else{continue;};let mut value=0u32;let mut bits=0u8;let mut out=Vec::new();let mut valid=true;
 for b in encoded.bytes().filter(|b|!b.is_ascii_whitespace()){if b==b'=' {break;}let n=match b{b'A'..=b'Z'=>b-b'A',b'a'..=b'z'=>b-b'a'+26,b'0'..=b'9'=>b-b'0'+52,b'+'=>62,b'/'=>63,_=>{valid=false;break;}};value=(value<<6)|n as u32;bits+=6;if bits>=8{bits-=8;out.push((value>>bits) as u8);}if out.len()>65536{valid=false;break;}}
 if valid&&out.first()==Some(&0x30){roots.push(out);}
 }roots
}
pub fn calendar_days(year:u32,month:u32,day:u32)->Option<u32>{
 if year<1970||year>9999||month==0||month>12||day==0||day>31{return None;}
 let mut days=719528u32;for y in 1970..year{days+=if y%4==0&&(y%100!=0||y%400==0){366}else{365};}
 for m in 1..month{days+=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,_=>if year%4==0&&(year%100!=0||year%400==0){29}else{28}};}Some(days+day-1)
}
pub fn validity(der:&[u8])->Option<([u32;6],[u32;6])>{
 let (0x30,cert,_)=tlv(der)? else{return None;};let (0x30,tbs,_)=tlv(cert)? else{return None;};let fields=items(tbs);let skip=usize::from(fields.first()?.0==0xa0);let (_,times)=fields.get(skip+3)?;let times=items(times);let first=core::str::from_utf8(times.first()?.1).ok()?;let last=core::str::from_utf8(times.get(1)?.1).ok()?;Some((utc_date(first)?,utc_date(last)?))
}

pub fn ip_san_matches(der:&[u8],ip:core::net::IpAddr)->bool{
 fn san(der:&[u8],ip:core::net::IpAddr)->Option<bool>{let (0x30,cert,_)=tlv(der)? else{return None;};let (0x30,tbs,_)=tlv(cert)? else{return None;};for (tag,field) in items(tbs){if tag!=0xa3{continue;}let (0x30,extensions,_)=tlv(field)? else{return None;};for (_,extension) in items(extensions){let e=items(extension);if e.first()!=Some(&(6,&[0x55,0x1d,0x11][..])){continue;}let (_,octets)=e.iter().find(|e|e.0==4)?;let (0x30,names,_)=tlv(octets)? else{return None;};for (tag,value) in items(names){if tag!=0x87{continue;}let equal=match ip{core::net::IpAddr::V4(v)=>value==v.octets(),core::net::IpAddr::V6(v)=>value==v.octets()};if equal{return Some(true);}}}}Some(false)}san(der,ip).unwrap_or(false)
}
