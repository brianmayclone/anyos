#[path = "../apps/anysonar/src/subnet.rs"] mod subnet;
#[test] fn ipv4_hosts() { let s=subnet::calculate("192.168.1.91/24").unwrap(); assert_eq!(s.network.to_string(),"192.168.1.0"); assert_eq!(s.last.to_string(),"192.168.1.255"); assert_eq!(s.first_host.to_string(),"192.168.1.1"); assert_eq!(s.last_host.to_string(),"192.168.1.254"); }
#[test] fn point_to_point() {let s=subnet::calculate("10.0.0.3/31").unwrap();assert_eq!(s.first_host.to_string(),"10.0.0.2");assert_eq!(s.last_host.to_string(),"10.0.0.3");}
#[test] fn host_route() {for input in ["255.255.255.255/32","ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128"] {let s=subnet::calculate(input).unwrap();assert_eq!(s.address,s.network);assert_eq!(s.address,s.last_host);}}
#[test] fn full_spaces() {for input in ["0.0.0.0/0","::/0"] {let s=subnet::calculate(input).unwrap();assert_eq!(s.prefix,0);}}
#[test] fn ipv6() {let s=subnet::calculate("2001:db8:abcd:1234::a/64").unwrap();assert_eq!(s.network.to_string(),"2001:db8:abcd:1234::");assert_eq!(s.last.to_string(),"2001:db8:abcd:1234:ffff:ffff:ffff:ffff");assert_eq!(s.host_bits,64);}
#[test] fn rejects_invalid() {for s in ["::/129","1.2.3.4/33","1.2.3.4/-1","foo/24","1.2.3.4","1.2.3.4/24/1"] {assert!(subnet::calculate(s).is_err());}}

#[test] fn dotted_mask() { assert_eq!(subnet::calculate("10.2.3.4 255.255.255.0").unwrap().prefix,24); assert!(subnet::calculate("10.0.0.1/255.0.255.0").is_err()); assert_eq!(subnet::calculate("10.0.0.1/0.0.0.0").unwrap().prefix,0); }

#[test]fn range_bins_no_enumeration(){let s=subnet::calculate("::/0").unwrap();assert_eq!(subnet::bin(&s,"ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff".parse().unwrap()),Some(255));let s=subnet::calculate("192.168.1.3/32").unwrap();assert_eq!(subnet::bin(&s,"192.168.1.3".parse().unwrap()),Some(0));assert_eq!(subnet::bin(&s,"192.168.1.4".parse().unwrap()),None);}
