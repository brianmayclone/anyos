extern crate alloc;
use alloc::{string::String,vec::Vec};
#[path="../apps/anysonar/src/domain_compare.rs"]mod domain;
fn answer(rcode:u8,data:&[&str])->Option<(u8,Vec<String>)>{Some((rcode,data.iter().map(|s|String::from(*s)).collect()))}
#[test]fn order_and_duplicate_records_do_not_report_difference(){let mut c=domain::Comparison::default();c.observe(answer(0,&["a","b","a"]),answer(0,&["b","a"]));assert_eq!(c.evidence(true),Some(false));assert_eq!(c.evidence(false),None);}
#[test]fn failure_never_clears_prior_evidence(){let mut c=domain::Comparison::default();c.observe(answer(0,&["a"]),answer(0,&["a"]));c.observe(answer(0,&[]),None);assert_eq!(c.evidence(true),None);let mut servfail=domain::Comparison::default();servfail.observe(answer(2,&[]),answer(2,&[]));assert_eq!(servfail.evidence(true),None);}
#[test]fn confirmed_difference_survives_other_query_failure(){let mut c=domain::Comparison::default();c.observe(answer(0,&["a"]),answer(3,&[]));c.observe(None,None);assert_eq!(c.evidence(true),Some(true));}
#[test]fn no_queries_is_not_a_success(){assert_eq!(domain::Comparison::default().evidence(true),None);}
