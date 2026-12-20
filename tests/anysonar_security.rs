extern crate alloc;
#[path="../apps/anysonar/src/security_rules.rs"] mod rules;
#[test] fn no_protocol_assumptions() { assert!(rules::findings(445,false,"SMB").is_empty()); assert!(rules::findings(23,true,"").is_empty()); assert_eq!(rules::findings(445,false,"SMBv1").len(),1); }
#[test] fn bounded_score() { assert_eq!(rules::score([15,3].into_iter()),82); assert_eq!(rules::score([255,255].into_iter()),0); }
