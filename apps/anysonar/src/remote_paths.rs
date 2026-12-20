//! Remote listings retain their protocol and authority when selected.
extern crate alloc;
use alloc::{string::String,format};
pub fn child(source:&str,item:&str)->Option<String>{
 let (scheme,rest)=source.split_once("://")?;
 let (authority,path)=rest.split_once('/').unwrap_or((rest,""));
 if item.is_empty()||item.chars().any(|c|c.is_control()){return None;}
 if scheme.starts_with("webdav"){
  let prefix=if scheme=="webdavs"{"https://"}else{"http://"};
  let href=if let Some(remote)=item.strip_prefix(prefix){let(a,p)=remote.split_once('/').unwrap_or((remote,""));if !a.eq_ignore_ascii_case(authority){return None;}format!("/{}",p)}else if item.contains("://")||item.starts_with("//"){return None;}else if item.starts_with('/') {String::from(item)}else{format!("/{}{}{}",path,if path.is_empty()||path.ends_with('/') {""}else{"/"},item)};
  if href.contains('#')||href.contains('?')||href.contains(' '){return None;}
  Some(format!("{}://{}{}",scheme,authority,href))
 }else if matches!(scheme,"ftp"|"ftps"|"ftps+implicit"){
  if item=="."||item==".."||item.contains('/')||item.contains('\\'){return None;}
  let mut name=String::new();for b in item.bytes(){if b.is_ascii_alphanumeric()||b"-._~".contains(&b){name.push(b as char);}else{name.push_str(&format!("%{:02X}",b));}}
  Some(format!("{}://{}/{}{}{}",scheme,authority,path,if path.is_empty()||path.ends_with('/') {""}else{"/"},name))
 }else{None}
}
