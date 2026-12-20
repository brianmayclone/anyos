//! Shared IPv4/IPv6 traceroute in-flight budget; independent of packet parsing.
use alloc::vec::Vec;
struct Lease {id:u32,uid:u16,started:u32}
pub struct Budget {leases:Vec<Lease>,next:u32}
impl Budget {
    pub const fn new()->Self{Self{leases:Vec::new(),next:1}}
    pub fn take(&mut self,uid:u16,now:u32,hz:u32)->Option<u32>{
        self.leases.retain(|lease|now.wrapping_sub(lease.started)as u64<=(hz.max(1)as u64)*12);
        let limit=if uid==0{16}else{4};
        if self.leases.len()>=32||self.leases.iter().filter(|lease|lease.uid==uid).count()>=limit{return None;}
        let id=self.next;self.next=self.next.wrapping_add(1);self.leases.push(Lease{id,uid,started:now});Some(id)
    }
    pub fn release(&mut self,id:u32){self.leases.retain(|lease|lease.id!=id);}
}
