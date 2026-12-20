//! Serialized, fail-closed iSCSI normal-session block transport.
use alloc::{vec,vec::Vec};
use crate::net::{tcp,types::Ipv4Addr};
pub struct Session{fd:u32,pub sectors:u64,pub block_size:u32,lun:u64,itt:u32,cmd:u32,stat:u32,failed:bool,started:u32,max_segment:usize}
impl Session{
 pub fn connect(ip:[u8;4],port:u16,target:&str,lun:u64)->Result<Self,&'static str>{
  if lun>255{return Err("iSCSI LUN range unsupported");}
  if target.is_empty()||target.len()>223||target.bytes().any(|b|b==0||b.is_ascii_control()){return Err("invalid iSCSI target");}
  let fd=tcp::connect(Ipv4Addr(ip),port,500);if fd==u32::MAX{return Err("iSCSI connect failed");}
  let mut s=Self{fd,sectors:0,block_size:512,lun,itt:1,cmd:0,stat:0,failed:false,started:crate::arch::hal::timer_current_ticks(),max_segment:8192};
  let text=alloc::format!("InitiatorName=iqn.2026-01.org.anyos:kernel\0SessionType=Normal\0TargetName={}\0AuthMethod=None\0",target);
  let mut h=s.header(0x43,0x81,text.len());h[8]=0x80;h[13]=1;s.send(h,text.as_bytes())?;
  let(h,b)=s.recv()?;if h[0]&63!=0x23||h[36]!=0||b.windows(15).any(|w|w==b"AuthMethod=CHAP"){return Err("iSCSI authentication unsupported");}
  let keys=b"HeaderDigest=None\0DataDigest=None\0InitialR2T=Yes\0ImmediateData=No\0MaxRecvDataSegmentLength=65536\0MaxBurstLength=65536\0FirstBurstLength=65536\0MaxOutstandingR2T=1\0DataPDUInOrder=Yes\0DataSequenceInOrder=Yes\0ErrorRecoveryLevel=0\0";
  let mut op=s.header(0x43,0x87,keys.len());op[8..16].copy_from_slice(&h[8..16]);s.send(op,keys)?;let(h,b)=s.recv()?;
  if h[0]&63!=0x23||h[36]!=0||h[1]&0x83!=0x83{return Err("iSCSI login rejected");}
  for key in [b"HeaderDigest=CRC32C".as_slice(),b"DataDigest=CRC32C"]{if b.windows(key.len()).any(|w|w==key){return Err("iSCSI digest unsupported");}}
  for pair in b.split(|b|*b==0){
   if let Some(value)=pair.strip_prefix(b"MaxRecvDataSegmentLength="){let value=core::str::from_utf8(value).map_err(|_|"invalid segment length")?.parse::<usize>().map_err(|_|"invalid segment length")?;if value<512||value>16777215{return Err("invalid target segment length");}s.max_segment=value.min(65536);}
   for (key,allowed) in [(b"HeaderDigest=".as_slice(),b"None".as_slice()),(b"DataDigest=",b"None"),(b"InitialR2T=",b"Yes"),(b"ImmediateData=",b"No"),(b"DataPDUInOrder=",b"Yes"),(b"DataSequenceInOrder=",b"Yes"),(b"ErrorRecoveryLevel=",b"0")]{if let Some(value)=pair.strip_prefix(key){if value!=allowed{return Err("unsupported iSCSI negotiation");}}}
  }
  s.cmd=u32::from_be_bytes(h[28..32].try_into().unwrap());
  let mut c=[0;16];c[0]=0x9e;c[1]=0x10;c[13]=32;let mut capacity=[0;32];s.command(c,false,&mut capacity)?;
  let blocks=u64::from_be_bytes(capacity[..8].try_into().unwrap()).checked_add(1).ok_or("capacity overflow")?;
  s.block_size=u32::from_be_bytes(capacity[8..12].try_into().unwrap());if s.block_size!=512{return Err("iSCSI requires 512-byte logical blocks");}s.sectors=blocks;tcp::util::own_by_descriptor(s.fd);Ok(s)
 }
 fn header(&self,op:u8,flags:u8,len:usize)->[u8;48]{let mut h=[0;48];h[0]=op;h[1]=flags;h[5..8].copy_from_slice(&(len as u32).to_be_bytes()[1..]);h[16..20].copy_from_slice(&self.itt.to_be_bytes());h[24..28].copy_from_slice(&self.cmd.to_be_bytes());h[28..32].copy_from_slice(&self.stat.to_be_bytes());h}
 fn budget(&mut self)->Result<u32,&'static str>{let elapsed=crate::arch::hal::timer_current_ticks().wrapping_sub(self.started);if elapsed>=1000{self.failed=true;Err("iSCSI command timeout")}else{Ok((1000-elapsed).min(500))}}
 fn send(&mut self,h:[u8;48],data:&[u8])->Result<(),&'static str>{let mut b=h.to_vec();b.extend_from_slice(data);while b.len()%4!=0{b.push(0);}let mut p=0;while p<b.len(){let n=tcp::send(self.fd,&b[p..],self.budget()?);if n==0||n==u32::MAX{self.failed=true;return Err("iSCSI send failed");}p+=n as usize;}Ok(())}
 fn exact(&mut self,b:&mut[u8])->Result<(),&'static str>{let mut p=0;while p<b.len(){let n=tcp::recv(self.fd,&mut b[p..],self.budget()?);if n==0||n==u32::MAX{self.failed=true;return Err("iSCSI receive failed");}p+=n as usize;}Ok(())}
 fn recv(&mut self)->Result<([u8;48],Vec<u8>),&'static str>{let mut h=[0;48];self.exact(&mut h)?;let n=u32::from_be_bytes([0,h[5],h[6],h[7]])as usize;if h[4]!=0||n>65536{return Err("iSCSI oversized response");}let mut b=vec![0;(n+3)&!3];self.exact(&mut b)?;b.truncate(n);let op=h[0]&63;if matches!(op,0x21|0x23|0x24|0x26)||(op==0x25&&h[1]&1!=0){self.stat=u32::from_be_bytes(h[24..28].try_into().unwrap()).wrapping_add(1);}Ok((h,b))}
 fn command(&mut self,cdb:[u8;16],write:bool,data:&mut[u8])->Result<(),&'static str>{if self.failed{return Err("iSCSI session failed");}self.started=crate::arch::hal::timer_current_ticks();self.itt=self.itt.wrapping_add(1);let mut h=self.header(1,0x80|if write{0x20}else if data.is_empty(){0}else{0x40},0);h[8..16].copy_from_slice(&[0,self.lun as u8,0,0,0,0,0,0]);h[20..24].copy_from_slice(&(data.len()as u32).to_be_bytes());h[32..48].copy_from_slice(&cdb);self.send(h,&[])?;self.cmd=self.cmd.wrapping_add(1);let mut offset=0;let mut datasn=0u32;let mut r2tsn=0u32;
  for _ in 0..256{let(h,b)=self.recv()?;if h[16..20]!=self.itt.to_be_bytes(){return Err("iSCSI task mismatch");}match h[0]&63{
   0x21=>{if h[2]!=0||h[3]!=0||h[1]&6!=0||offset!=data.len(){return Err("SCSI command failed");}return Ok(());},
   0x25=>{let off=u32::from_be_bytes(h[40..44].try_into().unwrap())as usize;if write||off!=offset||u32::from_be_bytes(h[36..40].try_into().unwrap())!=datasn||off+b.len()>data.len(){return Err("iSCSI data bounds");}data[off..off+b.len()].copy_from_slice(&b);offset+=b.len();datasn+=1;if h[1]&1!=0{if h[3]==0&&h[1]&6==0&&offset==data.len(){return Ok(());}return Err("SCSI read failed");}},
   0x31=>{let off=u32::from_be_bytes(h[40..44].try_into().unwrap())as usize;let len=u32::from_be_bytes(h[44..48].try_into().unwrap())as usize;if u32::from_be_bytes(h[36..40].try_into().unwrap())!=r2tsn{return Err("iSCSI R2TSN mismatch");}r2tsn=r2tsn.wrapping_add(1);if !write||off!=offset||len==0||off.checked_add(len).map_or(true,|e|e>data.len()){return Err("iSCSI R2T bounds");}let mut sent=0;let mut sn=0u32;while sent<len{let n=(len-sent).min(self.max_segment);let mut out=self.header(5,if sent+n==len{0x80}else{0},n);out[8..16].copy_from_slice(&[0,self.lun as u8,0,0,0,0,0,0]);out[20..24].copy_from_slice(&h[20..24]);out[36..40].copy_from_slice(&sn.to_be_bytes());out[40..44].copy_from_slice(&((off+sent)as u32).to_be_bytes());self.send(out,&data[off+sent..off+sent+n])?;sent+=n;sn+=1;}offset+=len;},_=>return Err("unexpected iSCSI response")}}
  Err("iSCSI response limit")
 }
 pub fn read(&mut self,lba:u64,count:u32,buf:&mut[u8])->bool{self.io(lba,count,buf,false)}
 pub fn write(&mut self,lba:u64,count:u32,buf:&[u8])->bool{let mut data=buf.to_vec();self.io(lba,count,&mut data,true)}
 fn io(&mut self,lba:u64,count:u32,buf:&mut[u8],write:bool)->bool{let bytes=count as usize*512;if count==0{return true;}if count>128||buf.len()<bytes||lba.checked_add(count as u64).map_or(true,|e|e>self.sectors){return false;}let mut c=[0;16];c[0]=if write{0x8a}else{0x88};c[2..10].copy_from_slice(&lba.to_be_bytes());c[10..14].copy_from_slice(&count.to_be_bytes());let ok=self.command(c,write,&mut buf[..bytes]).is_ok();if !ok{self.failed=true;}ok}
 pub fn flush(&mut self)->bool{let mut c=[0;16];c[0]=0x91;let ok=self.command(c,false,&mut[]).is_ok();if !ok{self.failed=true;}ok}
}
impl Drop for Session{fn drop(&mut self){if !self.failed{let h=self.header(0x46,0x80,0);let _=self.send(h,&[]);}tcp::close(self.fd);}}
