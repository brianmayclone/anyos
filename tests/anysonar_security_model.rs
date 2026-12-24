extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path="../apps/anysonar/src/security_model.rs"] mod model;
use model::*;
fn evidence(net:&str,subject:&str,weight:u8)->Evidence{Evidence{network:net.into(),subject:subject.into(),code:"telnet".into(),title:"Telnet".into(),remedy:"SSH".into(),weight,at:"2026-12-20".into(),current:true,active:true}}
#[test]fn unknown_is_not_safe(){assert_eq!(Model::default().score("a"),None);}
#[test]fn network_isolation_and_acceptance(){let mut m=Model::default();m.observe(evidence("a","x",15));m.observe(evidence("b","x",25));assert_eq!(m.score("a"),Some(85));assert!(!m.accept("a","x","telnet","  "));assert!(m.accept("a","x","telnet","Isoliertes Labor"));assert_eq!(m.score("a"),Some(100));assert_eq!(m.score("b"),Some(75));m.revoke("a","x","telnet");assert_eq!(m.score("a"),Some(85));}
#[test]fn stale_does_not_score(){let mut m=Model::default();let mut e=evidence("a","x",15);e.current=false;m.observe(e);assert_eq!(m.score("a"),None);}
#[test]fn evidence_replaced_and_closed(){let mut m=Model::default();m.observe(evidence("a","x",15));let mut e=evidence("a","x",15);e.active=false;m.observe(e);assert_eq!(m.evidence.len(),1);assert_eq!(m.score("a"),Some(100));}
#[test]fn checkpoint_bounded(){let mut m=Model::default();m.observe(evidence("a","x",255));for i in 0..150 {m.checkpoint("a",&alloc::format!("{}",i));}assert_eq!(m.history.len(),MAX_HISTORY);assert_eq!(m.score("a"),Some(0));}
#[test]fn cap_keeps_high_severity(){let mut m=Model::default();for i in 0..MAX_FINDINGS{m.observe(evidence("a",&alloc::format!("{}",i),25));}m.observe(evidence("a","weak",3));assert_eq!(m.evidence.len(),MAX_FINDINGS);assert!(!m.evidence.iter().any(|e|e.subject=="weak"));}
#[test]fn cap_replaces_stale_before_current(){let mut m=Model::default();for i in 0..MAX_FINDINGS{m.observe(evidence("a",&alloc::format!("{}",i),25));}m.evidence[42].current=false;m.observe(evidence("a","new",3));assert!(m.evidence.iter().any(|e|e.subject=="new"));assert!(!m.evidence.iter().any(|e|e.subject=="42"));}
#[test]fn cap_escalates_weakest(){let mut m=Model::default();for i in 0..MAX_FINDINGS{m.observe(evidence("a",&alloc::format!("{}",i),3));}m.observe(evidence("a","critical",25));assert!(m.evidence.iter().any(|e|e.subject=="critical"));}
#[test]fn redacted_free_text_cannot_escape(){let mut e=evidence("private.example","192.168.9.9",15);e.title="secret.example".into();e.remedy="password-secret".into();e.at="private-timestamp".into();let out=redacted_line(&e,true);for private in [&e.network,&e.subject,&e.title,&e.remedy,&e.at]{assert!(!out.contains(private.as_str()));}assert!(out.contains("accepted"));}

#[test]fn accepted_router_does_not_accept_a_new_mac(){let mut m=Model::default();m.observe(evidence("a","Gateway 00:11:22:33:44:55",25));assert!(m.accept("a","Gateway 00:11:22:33:44:55","telnet","Router ersetzt"));m.observe(evidence("a","Gateway 00:11:22:33:44:66",25));assert_eq!(m.score("a"),Some(75));}
