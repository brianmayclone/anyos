extern crate alloc;
#[path="../apps/anysonar/src/report_rules.rs"]mod report;
#[test]fn html_escape(){assert_eq!(report::html("<script>&\"'"),"&lt;script&gt;&amp;&quot;&#39;");assert_eq!(report::html("Grüße"),"Grüße");}

#[test]fn private_text_not_time(){assert_eq!(report::date("192.168.1.1 secret"),"Zeit unbekannt");assert_eq!(report::date("2026-12-20 10:32"),"2026-12-20 10:32");}
