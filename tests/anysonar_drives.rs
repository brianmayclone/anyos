#[path="../apps/anysonar/src/drive_rules.rs"] mod rules;
#[path="../apps/anysonar/src/drive_endpoint.rs"] mod drive_endpoint;
#[test] fn validates_share(){assert!(rules::source("//nas.local/docs").is_ok());for v in ["//user:pass@nas/docs","//nas/../x","//nas","//nas/docs/sub","//nas/.."] {assert!(rules::source(v).is_err(),"{v}");}}
#[test] fn contains_mountpoints(){assert!(rules::mountpoint("/mnt/nas").is_ok());for v in ["/mnt/../etc","/","/mnt/","/mnt/a/b"] {assert!(rules::mountpoint(v).is_err());}}
#[test] fn bounded_capacity(){assert_eq!(rules::used_percent(0,9),0);assert_eq!(rules::used_percent(10,9),90);assert_eq!(rules::used_percent(1,u64::MAX),100);}

#[test] fn account_scoped_secrets(){let a=rules::keyring_name("nas","docs","DOMAIN\\alice");let b=rules::keyring_name("nas","docs","DOMAIN\\bob");assert_ne!(a,b);assert!(!a.contains('\\'));assert_ne!(rules::keyring_name("nas","docs","a/b"),rules::keyring_name("nas","docs","a\\b"));}
#[test]fn unicode_share_names(){assert!(rules::source("//nas/Büro (Team)").is_ok());assert!(rules::source("//nas/docs.").is_err());assert!(rules::source("//nas/docs\\other").is_err());}
