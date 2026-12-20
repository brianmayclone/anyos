#[path="../apps/anysonar/src/remote_paths.rs"]mod paths;
#[test]fn ftp(){assert_eq!(paths::child("ftp://nas:21/docs/","a b.txt").unwrap(),"ftp://nas:21/docs/a%20b.txt");assert!(paths::child("ftp://nas/","../x").is_none());}
#[test]fn dav(){assert_eq!(paths::child("webdavs://nas:443/docs/","/team/").unwrap(),"webdavs://nas:443/team/");assert!(paths::child("webdavs://nas:443/","https://evil/").is_none());assert!(paths::child("webdav://nas/","//evil/").is_none());}
