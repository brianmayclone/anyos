//! Aggregate DNS comparison evidence without clearing prior findings on failures.
use alloc::{string::String,vec::Vec};
#[derive(Default)]
pub struct Comparison { compared:bool, incomplete:bool, different:bool }
impl Comparison {
 pub fn observe(&mut self,system:Option<(u8,Vec<String>)>,reference:Option<(u8,Vec<String>)>){
  let (Some((a,mut av)),Some((b,mut bv)))=(system,reference) else{self.incomplete=true;return;};
  if !matches!(a,0|3)||!matches!(b,0|3){self.incomplete=true;return;}
  av.sort();av.dedup();bv.sort();bv.dedup();self.compared=true;self.different|=a!=b||av!=bv;
 }
 /// None preserves previous evidence. False clears only after complete agreement.
 pub fn evidence(&self,consent:bool)->Option<bool>{
  if !consent||!self.compared{return None;}if self.different{Some(true)}else if self.incomplete{None}else{Some(false)}
 }
}
