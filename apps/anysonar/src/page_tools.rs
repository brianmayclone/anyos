//! Pure rendering for the network calculator and certificate metadata.
//! The coordinator owns embedded input fields and starts I/O on worker threads.
use crate::{gfx::FONT_REG, subnet, ui::{self, Rect, Ui}};
use anyos_std::{format, String, Vec};

/// Render below the header/input row. Recalculates locally without network I/O.
pub fn draw(ui: &mut Ui, area: Rect, input: &str, certificate: &str) {
    let mut lines: Vec<(String,String)> = Vec::new();
    match subnet::calculate(input) {
        Ok(s) => {
            if let core::net::IpAddr::V4(network)=s.network {
                let cfg=crate::util::net_cfg();let mask=if s.prefix==0{0}else{u32::MAX<<(32-s.prefix)};
                let known=anyos_std::net::arp_table_aged().iter().filter(|entry|u32::from(core::net::Ipv4Addr::from(entry.ip))&mask==u32::from(network)).count();
                lines.push((String::from("Beobachtet"),format!("{} ARP-Adressen · Gateway {} · DHCP-Bereich unbekannt",known,core::net::Ipv4Addr::from(cfg.gw))));
            }
            if s.address.is_ipv4() {
                let mask=if s.prefix==0 {0}else{u32::MAX<<(32-s.prefix)};
                lines.push((String::from("Maske"),format!("{} /{}",core::net::Ipv4Addr::from(mask),s.prefix)));
            }
            lines.push((String::from("Netzadresse"), format!("{}/{}",s.network,s.prefix)));
            lines.push((String::from(if s.address.is_ipv4(){"Broadcast / letzte Adresse"}else{"Letzte Adresse"}),format!("{}",s.last)));
            if s.address.is_ipv4() {
                lines.push((String::from("Nutzbarer Bereich"),format!("{} – {}",s.first_host,s.last_host)));
                let count=(1u64<<s.host_bits)-if s.prefix<31 {2}else{0};
                lines.push((String::from("Hostadressen"),format!("{}",count)));
            } else {
                lines.push((String::from("Adressanzahl"),format!("2^{}",s.host_bits)));
                lines.push((String::from("IPv6"),String::from("Kein Broadcast. Bereich wird nicht gescannt.")));
            }
        }
        Err(error) => lines.push((String::from("Eingabe"),String::from(error))),
    }
    let c=ui::card(ui,Rect::new(area.x,area.y,area.w,332),"IP- UND SUBNETZ-RECHNER");
    for (i,(label,value)) in lines.iter().enumerate() {
        let y=c.y+8+i as i32*34;
        ui.fb.text_fit(c.x+8,y,11,FONT_REG,ui::TEXT_DIM,label,c.w-16);
        ui.fb.text_fit(c.x+8,y+14,13,FONT_REG,ui::TEXT,value,c.w-16);
    }
    if let Ok(s)=subnet::calculate(input){
        let bar=Rect::new(area.x+20,area.y+274,area.w-40,16);
        ui.fb.rrect(bar.x,bar.y,bar.w,bar.h,4,ui::PANEL_HI,255);
        let mut positions=Vec::new();
        if s.address.is_ipv4(){for e in anyos_std::net::arp_table_aged(){positions.push((core::net::IpAddr::from(e.ip),ui::CYAN));}positions.push((core::net::IpAddr::from(crate::util::net_cfg().gw),ui::GREEN));}
        else{for e in anyos_std::net::ndp_table(){positions.push((core::net::IpAddr::from(e.ip),ui::CYAN));}positions.push((core::net::IpAddr::from(crate::util::net_cfg6().gateway),ui::GREEN));}
        positions.push((s.address,ui::VIOLET));
        for(ip,color)in positions{if let Some(bin)=subnet::bin(&s,ip){let x=bar.x+bin as i32*(bar.w-3)/255;ui.fb.rrect(x,bar.y,3,bar.h,1,color,255);}}
        ui.fb.text_fit(bar.x,bar.y+23,10,FONT_REG,ui::TEXT_DIM,"Türkis: Cache-Beobachtung · Grün: Gateway · Violett: Eingabe · DHCP-Bereich unbekannt",bar.w);
    }
    let c=ui::card(ui,Rect::new(area.x,area.y+346,area.w,(area.h-346).max(150)),"DOMAIN- UND ZERTIFIKATPRÜFUNG");
    let result=if certificate.is_empty(){"Noch keine Prüfung gestartet."}else{certificate};
    for (i,line) in result.split(" · ").take(((c.h-65)/18).max(1) as usize).enumerate(){
        ui.fb.text_fit(c.x+8,c.y+8+i as i32*18,12,FONT_REG,ui::TEXT,line,c.w-16);
    }
    ui.fb.text_fit(c.x+8,c.bottom()-40,11,FONT_REG,ui::TEXT_DIM,"Namen aus dem Zertifikat sind keine Bestätigung seiner Vertrauenswürdigkeit.",c.w-16);
    ui.fb.text_fit(c.x+8,c.bottom()-22,11,FONT_REG,ui::TEXT_DIM,"Vertrauen gilt nur relativ zur gewählten CA. Lokale selbstsignierte CAs sind üblich.",c.w-16);
}
