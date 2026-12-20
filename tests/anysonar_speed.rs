#[path = "../apps/anysonar/src/speed_rules.rs"]
mod rules;
#[test]
fn throughput_uses_elapsed_time_and_actual_bytes() {
    assert_eq!(rules::rate(1_000_000, 500), 2_000_000);
    assert_eq!(rules::rate(250_000, 500), 500_000);
    assert_eq!(rules::rate(0, 1000), 0);
    assert_eq!(rules::rate(10, 0), 0);
}
#[test]
fn throughput_does_not_overflow_before_division() {
    assert_eq!(rules::rate(u64::MAX, 1000), u64::MAX);
    assert_eq!(rules::rate(u64::MAX, 1), u64::MAX);
}
#[test] fn classifications(){assert_eq!(rules::classification(125_000_000),"Gigabit-Niveau");assert_eq!(rules::classification(0),"Unter 10 Mbit/s");}
#[test] fn peer_protocol_version(){assert!(rules::greeting_valid(b"ASONAR01"));assert!(!rules::greeting_valid(b"HTTP/1.0"));assert!(!rules::greeting_valid(b"ASONAR0"));}
#[test]
fn peer_fixture_fragmented_greeting_and_bidirectional_payload() {
 use std::{io::{Read,Write},net::{TcpListener,TcpStream},thread};
 let listener=TcpListener::bind("127.0.0.1:0").unwrap();let endpoint=listener.local_addr().unwrap();
 let server=thread::spawn(move||{let(mut socket,_)=listener.accept().unwrap();socket.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();let mut greeting=[0;8];socket.read_exact(&mut greeting).unwrap();assert!(rules::greeting_valid(&greeting));for byte in rules::GREETING{socket.write_all(&[*byte]).unwrap();}let mut payload=[0;4096];socket.read_exact(&mut payload).unwrap();assert!(payload.iter().all(|b|*b==0xA7));socket.write_all(&payload).unwrap();});
 let mut client=TcpStream::connect(endpoint).unwrap();client.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();for byte in rules::GREETING{client.write_all(&[*byte]).unwrap();}let mut greeting=[0;8];client.read_exact(&mut greeting).unwrap();assert!(rules::greeting_valid(&greeting));client.write_all(&[0xA7;4096]).unwrap();let mut payload=[0;4096];client.read_exact(&mut payload).unwrap();assert_eq!(payload,[0xA7;4096]);server.join().unwrap();
}
#[test] fn bounded_http_responses(){assert_eq!(rules::download_length(b"HTTP/1.1 200 OK\r\nContent-Length: 1048576"),Some(1048576));for invalid in [b"HTTP/1.1 404 Missing\r\nContent-Length: 9".as_slice(),b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 4",b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked",b"HTTP/1.1 200 OK\r\nContent-Length: -2"]{assert_eq!(rules::download_length(invalid),None);}}
