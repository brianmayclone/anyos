//! Read-only extraction of the leaf certificate from a Certificate message.
//! This exposes metadata, not a certificate validation result.
use alloc::vec::Vec;

fn u24(data: &[u8]) -> Option<usize> {
    let b=data.get(..3)?;
    Some(((b[0] as usize)<<16)|((b[1] as usize)<<8)|b[2] as usize)
}

pub(crate) fn leaf(message: &[u8], tls13: bool) -> Vec<u8> {
    fn parse(message: &[u8], tls13:bool)->Option<&[u8]> {
        if message.first().copied()? != 11 {return None;}
        let length=u24(message.get(1..)?)?;
        let body=message.get(4..4+length)?;
        let offset=if tls13 {1+*body.first()? as usize}else{0};
        let list_len=u24(body.get(offset..)?)?;
        let list=body.get(offset+3..offset+3+list_len)?;
        let n=u24(list)?;
        if n==0 || n>65536 {return None;}
        list.get(3..3+n)
    }
    parse(message,tls13).unwrap_or(&[]).to_vec()
}

/// Bounded DER chain with u32 little-endian certificate lengths.
pub(crate) fn chain(message:&[u8],tls13:bool)->Vec<u8>{
 fn parse(message:&[u8],tls13:bool)->Option<Vec<u8>>{
  if message.first().copied()?!=11{return None;}let body=message.get(4..4+u24(message.get(1..)?)?)?;
  let offset=if tls13{1+*body.first()? as usize}else{0};let mut list=body.get(offset+3..offset+3+u24(body.get(offset..)?)?)?;
  let mut out=Vec::new();let mut count=0;
  while !list.is_empty(){count+=1;if count>16{return None;}let n=u24(list)?;if n==0||n>65536{return None;}let cert=list.get(3..3+n)?;out.extend_from_slice(&(n as u32).to_le_bytes());out.extend_from_slice(cert);list=list.get(3+n..)?;
   if tls13 {let b=list.get(..2)?;let ext=u16::from_be_bytes([b[0],b[1]]) as usize;list=list.get(2+ext..)?;}
  }Some(out)
 }parse(message,tls13).unwrap_or_default()
}
