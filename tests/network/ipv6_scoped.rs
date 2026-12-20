//! Run only in a disposable anyOS VM. No external destinations or scans.
#![no_std]
#![no_main]
use anyos_std::{net, println, process};
anyos_std::entry!(main);
const LOOP: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
const PORT: u16 = 29763;
fn main() {
    println!("IPV6_SCOPED_BEGIN");
    assert_ne!(net::ping6_scoped(&LOOP, 2, 60001, 1000), u32::MAX);
    assert_eq!(net::ping6_scoped(&LOOP, 1, 60002, 100), u32::MAX);
    assert_eq!(net::ping6_scoped(&LOOP, 999, 60003, 100), u32::MAX);
    println!("IPV6_SCOPED_PING_OK");
    assert_eq!(net::udp_bind(PORT), 0);
    net::udp_set_opt(PORT, 2, 250);
    assert_eq!(
        net::udp_sendto_v6_scoped(&LOOP, 2, PORT, PORT, b"ipv6-scope"),
        10
    );
    let mut buffer = [0u8; 128];
    let n = net::udp_recvfrom_v6_scoped(PORT, 2, &mut buffer);
    assert_eq!(n, 34);
    assert_eq!(&buffer[..16], &LOOP);
    assert_eq!(u32::from_le_bytes(buffer[20..24].try_into().unwrap()), 2);
    assert_eq!(&buffer[24..34], b"ipv6-scope");
    assert_ne!(
        net::udp_sendto_v6_scoped(&LOOP, 2, PORT, PORT + 1, b"unbound"),
        7
    );
    net::udp_unbind(PORT);
    println!("IPV6_SCOPED_UDP_OK");
    let listener = net::tcp_listen(PORT, 4);
    assert_ne!(listener, u32::MAX);
    let client = net::tcp_connect_v6_scoped(&LOOP, 2, PORT, 1000);
    assert_ne!(client, u32::MAX);
    let (server, peer, _) = net::tcp_accept_v6(listener);
    assert_ne!(server, u32::MAX);
    assert_eq!(peer, LOOP);
    assert_eq!(net::tcp_send(client, b"hello6"), 6);
    let mut received = [0; 6];
    let end = anyos_std::sys::uptime_ms().wrapping_add(2000);
    loop {
        if net::tcp_recv_available(server) > 0 {
            break;
        }
        assert!((end.wrapping_sub(anyos_std::sys::uptime_ms()) as i32) > 0);
        process::sleep(10);
    }
    assert_eq!(net::tcp_recv(server, &mut received), 6);
    assert_eq!(&received, b"hello6");
    let mut large=[0u8;4096];for (i,b)in large.iter_mut().enumerate(){*b=(i%251)as u8;}
    assert_eq!(net::tcp_send(client,&large),large.len()as u32);
    let end=anyos_std::sys::uptime_ms().wrapping_add(2000);
    while net::tcp_recv_available(server)<large.len()as u32{
        assert!((end.wrapping_sub(anyos_std::sys::uptime_ms())as i32)>0);process::sleep(10);
    }
    let mut large_received=[0u8;4096];assert_eq!(net::tcp_recv(server,&mut large_received),4096);assert_eq!(large_received,large);
    net::tcp_close(client);
    net::tcp_close(server);
    net::tcp_close(listener);
    println!("IPV6_SCOPED_TCP_OK");
    let hop = net::trace_probe_v6(&LOOP, 2, 1, 60004, 1000).expect("loopback traceroute");
    assert_eq!(hop.kind, 0);
    assert_eq!(hop.from, LOOP);
    assert!(net::trace_probe_v6(&LOOP, 999, 1, 60005, 100).is_none());
    println!("IPV6_SCOPED_TRACE_OK");
    let listener4=net::tcp_listen(PORT+2,4);assert_ne!(listener4,u32::MAX);
    let client4=net::tcp_connect(&[127,0,0,1],PORT+2,1000);assert_ne!(client4,u32::MAX);
    let(server4,peer4,_)=net::tcp_accept(listener4);assert_ne!(server4,u32::MAX);assert_eq!(peer4,[127,0,0,1]);
    assert_eq!(net::tcp_send(client4,b"hello4"),6);
    let mut data4=[0;6];assert_eq!(net::tcp_recv(server4,&mut data4),6);assert_eq!(&data4,b"hello4");
    net::tcp_close(client4);net::tcp_close(server4);net::tcp_close(listener4);
    println!("IPV4_REGRESSION_OK");
    let mut args=[0u8;128];
    let raw=process::args(&mut args);
    if let Some(port)=raw.split_ascii_whitespace().last().and_then(|s|s.parse::<u16>().ok()){
        // QEMU user networking's virtual IPv6 host; the harness binds ::1 only.
        let host=[0xfe,0xc0,0,0,0,0,0,0,0,0,0,0,0,0,0,2];
        let client=net::tcp_connect_v6_scoped(&host,1,port,3000);assert_ne!(client,u32::MAX);
        let mut payload=[0u8;4096];for(i,b)in payload.iter_mut().enumerate(){*b=(i%251)as u8;}
        assert_eq!(net::tcp_send(client,&payload),4096);
        let end=anyos_std::sys::uptime_ms().wrapping_add(5000);let mut received=[0u8;4096];let mut offset=0;
        while offset<received.len(){
            assert!((end.wrapping_sub(anyos_std::sys::uptime_ms())as i32)>0);
            if net::tcp_recv_available(client)==0{process::sleep(10);continue;}
            let n=net::tcp_recv(client,&mut received[offset..]);assert!(n>0&&n!=u32::MAX);offset+=n as usize;
        }
        assert_eq!(received,payload);net::tcp_close(client);println!("IPV6_WIRE_OK");
    }
    // Private network namespaces cannot route through the host's physical scope.
    let mut external = [0; 16];
    external[0] = 0xfe;
    external[1] = 0x80;
    external[15] = 2;
    assert_ne!(net::namespace_unshare(), u32::MAX);
    assert_eq!(net::ping6_scoped(&external, 1, 60006, 100), u32::MAX);
    println!("IPV6_SCOPED_OK");
}
