use crate::{App,security,ui::{self,Rect,Act,BtnStyle},gfx::{FONT_REG,FONT_BOLD}};
use anyos_std::{format,String};
use core::sync::atomic::{AtomicUsize,Ordering};
static PAGE:AtomicUsize=AtomicUsize::new(0);
pub fn step(delta:i8){let old=PAGE.load(Ordering::Relaxed);PAGE.store(if delta<0{old.saturating_sub(1)}else{old.saturating_add(1)},Ordering::Relaxed);}
pub fn report()->String{security::report(true)}
pub fn draw(app:&mut App,area:Rect){
 let b=crate::page_sonar::header(app,area,"Security overview","Current network · checked findings and traceable decisions");
 let(rows,accepted,history,score)=security::snapshot();
 ui::button(&mut app.ui,Rect::new(b.x,b.y,180,32),if security::watch(){"Watch: on"}else{"Watch: off"},Act::SecurityWatch,BtnStyle::Secondary,true);
 ui::button(&mut app.ui,Rect::new(b.x+190,b.y,210,32),if security::owned(){"Own network: confirmed"}else{"Confirm own network"},Act::SecurityOwn,BtnStyle::Secondary,true);
 let fb=&mut app.ui.fb;
 fb.text_fit(b.x,b.y+46,21,FONT_BOLD,ui::CYAN,&score.map(|s|tr!("{} / 100 · currently checked areas only",s)).unwrap_or_else(||"No current check results yet".into()),b.w);
 fb.text_fit(b.x,b.y+75,11,FONT_REG,ui::TEXT_DIM,"The port scanner provides findings. ARP and Wi-Fi caches are watched passively. No guarantee of security.",b.w);
 fb.text_fit(b.x,b.y+93,11,FONT_REG,ui::TEXT_FAINT,"Not checked: Bluetooth, USB, WPS/PMF, DHCP offers, raw packets. TLS/DNS separately under Tools.",b.w);
 let active: anyos_std::Vec<_>=rows.iter().filter(|e|e.active).enumerate().collect();
 let per=((b.h-246)/90).max(1)as usize;let pages=active.len().max(1).div_ceil(per);let page=PAGE.load(Ordering::Relaxed).min(pages-1);PAGE.store(page,Ordering::Relaxed);
 let mut order=active;order.sort_by_key(|(_,e)|core::cmp::Reverse((e.current,e.weight)));
 let mut y=b.y+122;
 for (index,e) in order.iter().skip(page*per).take(per){
  let a=accepted.iter().find(|a|a.subject==e.subject&&a.code==e.code);
  let color=if a.is_some()||!e.current{ui::TEXT_DIM}else{ui::YELLOW};
  let fb=&mut app.ui.fb;
  fb.text_fit(b.x,y,14,FONT_BOLD,color,&tr!("{} · {} · {}",e.title,e.subject,if e.current{"current"}else{"past"}),b.w-135);
  fb.text_fit(b.x,y+23,12,FONT_REG,ui::TEXT,&e.remedy,b.w);
  fb.text_fit(b.x,y+44,11,FONT_REG,ui::TEXT_FAINT,&tr!("{} · {}",e.at,a.map(|a|a.reason.as_str()).unwrap_or("Not accepted")),b.w);
  ui::button(&mut app.ui,Rect::new(b.right()-130,y,128,30),if a.is_some(){"Withdraw"}else{"Accept risk"},Act::SecurityAccept(*index),BtnStyle::Secondary,true);y+=90;
 }
 if rows.iter().all(|e|!e.active){app.ui.fb.text_fit(b.x,y,14,FONT_REG,ui::TEXT,"No active notices from the checks that ran.",b.w);}
 let fy=b.bottom()-108;
 app.want_field(crate::TF_SECURITY_REASON,Rect::new(b.x,fy,b.w.min(520),32),"Reason for the accepted finding (required)");
 ui::button(&mut app.ui,Rect::new(b.x,b.bottom()-66,90,30),"Back",Act::SecurityPage(-1),BtnStyle::Secondary,page>0);
 ui::button(&mut app.ui,Rect::new(b.x+100,b.bottom()-66,90,30),"Continue",Act::SecurityPage(1),BtnStyle::Secondary,page+1<pages);
 ui::button(&mut app.ui,Rect::new(b.x+200,b.bottom()-66,180,30),"Copy report",Act::SecurityCopy,BtnStyle::Secondary,true);
 ui::button(&mut app.ui,Rect::new(b.x+390,b.bottom()-66,130,30),"Save",Act::SecuritySave,BtnStyle::Secondary,true);
 let trend=history.iter().rev().take(5).map(|h|tr!("{} {}",h.at,h.score)).collect::<anyos_std::Vec<_>>().join(" · ");
 app.ui.fb.text_fit(b.x,b.bottom()-22,10,FONT_REG,ui::TEXT_FAINT,&tr!("{} · history {}",security::status(),trend),b.w);
}
