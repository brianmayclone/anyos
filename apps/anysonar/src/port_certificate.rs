//! Bounded certificate metadata; no trust or cryptographic strength assessment.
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
    Some(format!("CN: {} · SAN: {} · nicht als vertrauenswürdig geprüft",if cn.is_empty(){"—"}else{&cn},if san.is_empty(){String::from("—")}else{san.join(", ")}))
}
