//! Escaping for shareable HTML diagnostic reports.
use alloc::string::String;
pub fn html(text:&str)->String{let mut out=String::new();for c in text.chars(){match c{'&'=>out.push_str("&amp;"),'<'=>out.push_str("&lt;"),'>'=>out.push_str("&gt;"),'"'=>out.push_str("&quot;"),'\''=>out.push_str("&#39;"),_=>out.push(c)}}out}

/// Validate stored time labels before including them in a redacted report.
pub fn date(text:&str)->&str {
 let b=text.as_bytes();if !matches!(b.len(),16|19){return "Zeit unbekannt";}
 for (i,c) in b.iter().enumerate(){let valid=match i{4|7=>*c==b'-',10=>*c==b' ',13|16=>*c==b':',_=>c.is_ascii_digit()};if !valid{return "Zeit unbekannt";}}text
}
