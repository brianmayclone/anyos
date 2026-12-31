//! Run only inside a disposable anyOS guest. Uses the public native API.
#![no_std]
#![no_main]

use anyos_std::{fs, net, process};

anyos_std::entry!(main);

const LOOPBACK: [u8; 4] = [127, 0, 0, 1];
const LOOPBACK6: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
const PORT: u16 = 29741;
const ERROR: u32 = u32::MAX;

struct Stack {
    id: u32,
    fd: u32,
    listener: u32,
    marker: &'static [u8; 1],
}

impl Stack {
    fn open(id: u32, marker: &'static [u8; 1]) -> Self {
        assert_ne!(id, ERROR);
        assert_eq!(net::namespace_id(), id);
        let fd = net::namespace_open();
        assert_ne!(fd, ERROR);
        if id != 0 {
            let mut cfg = [0; 24];
            assert_eq!(net::get_config(&mut cfg), 0);
            assert_eq!(cfg[..8], [127, 0, 0, 1, 255, 0, 0, 0]);
            assert_eq!(net::set_config(&[0; 16]), ERROR);
            // The same port already has a listener in the previous stack.
            assert_eq!(net::tcp_connect(&LOOPBACK, PORT, 250), ERROR);
            // A datagram to an absent endpoint must not reach an older stack.
            net::udp_sendto(&LOOPBACK, PORT, PORT + 1, b"!", 0);
        }
        let listener = net::tcp_listen(PORT, 4);
        assert_ne!(listener, ERROR);
        let owner = net::tcp_list().into_iter().find(|c| c.local_port == PORT && c.state == 8).unwrap();
        assert_eq!(owner.owner_tid, process::getpid());
        assert!(net::program_listens("netnstest", PORT));
        assert_eq!(net::tcp_listen(PORT, 4), ERROR);
        assert_eq!(net::udp_bind(PORT), 0);
        assert_eq!(net::udp_bind(PORT), ERROR);
        Self {
            id,
            fd,
            listener,
            marker,
        }
    }

    fn enter(&self) {
        assert_eq!(net::namespace_enter(self.fd), self.id);
        assert_eq!(net::namespace_id(), self.id);
    }

    fn check_routes(&self, nic: &[u8; 4]) {
        self.enter();
        let mut addr = [0; 4];
        let mut addr6 = [0; 16];
        assert_eq!(net::dns("localhost", &mut addr), 0);
        assert_eq!(addr, LOOPBACK);
        assert_eq!(net::dns6("localhost", &mut addr6), 0);
        assert_eq!(addr6, LOOPBACK6);
        assert_ne!(net::ping(&addr, 1, 500), ERROR);
        assert_ne!(net::ping6(&addr6, 2, 500), ERROR);
        // The default stack owns this NIC address and has both ports open.
        // A private stack must never take its own-IP delivery shortcut.
        assert_eq!(net::tcp_connect(nic, PORT, 250), ERROR);
        assert_eq!(net::udp_sendto(nic, PORT, PORT + 1, b"!", 0), ERROR);
    }

    fn enqueue(&self) -> u32 {
        self.enter();
        let client = net::tcp_connect(&LOOPBACK, PORT, 1000);
        assert_ne!(client, ERROR);
        assert_eq!(net::tcp_send(client, self.marker), 1);
        assert_eq!(
            net::udp_sendto(&LOOPBACK, PORT, PORT + 1, self.marker, 0),
            1
        );
        client
    }

    fn receive(&self, client: u32) {
        self.enter();
        let (peer, ip, _) = net::tcp_accept_nowait(self.listener);
        assert_ne!(peer, ERROR);
        assert_eq!(ip, LOOPBACK);
        let mut byte = [0; 1];
        assert_eq!(net::tcp_recv(peer, &mut byte), 1);
        assert_eq!(&byte, self.marker);
        assert_eq!(net::tcp_send(peer, self.marker), 1);
        byte[0] = 0;
        assert_eq!(net::tcp_recv(client, &mut byte), 1);
        assert_eq!(&byte, self.marker);
        assert_eq!(net::tcp_accept_nowait(self.listener).0, ERROR);

        let mut packet = [0; 32];
        assert_eq!(net::udp_recvfrom(PORT, &mut packet), 9);
        assert_eq!(packet[..4], LOOPBACK);
        assert_eq!(packet[4..6], (PORT + 1).to_le_bytes());
        assert_eq!(packet[6..8], 1u16.to_le_bytes());
        assert_eq!(packet[8], self.marker[0]);
        assert_eq!(net::udp_recvfrom(PORT, &mut packet), 0);
        net::tcp_close(peer);
        net::tcp_close(client);
    }

    fn stop(&self) {
        self.enter();
        net::tcp_close(self.listener);
        assert_eq!(net::udp_unbind(PORT), 0);
    }
}

fn main() {
    let mut args = [0; 64];
    if let Some(id) = process::args(&mut args).strip_prefix("child ") {
        assert_eq!(net::namespace_id(), id.parse::<u32>().unwrap());
        assert_eq!(net::tcp_listen(PORT, 4), ERROR);
        assert_eq!(net::udp_bind(PORT), ERROR);
        assert_eq!(net::udp_sendto(&LOOPBACK, PORT, PORT + 1, b"C", 0), 1);
        return;
    }
    assert_eq!(process::getuid(), 0);
    let mut config = [0; 24];
    assert_eq!(net::get_config(&mut config), 0);
    let nic: [u8; 4] = config[..4].try_into().unwrap();
    assert!(nic[0] != 0 && nic[0] != 127);
    let initial = Stack::open(0, b"D");
    let a = Stack::open(net::namespace_unshare(), b"A");
    assert_ne!(a.id, 0);
    let b = Stack::open(net::namespace_unshare(), b"B");
    assert_ne!(b.id, 0);
    assert_ne!(a.id, b.id);
    a.check_routes(&nic);
    b.check_routes(&nic);
    let args = alloc::format!("netnstest child {}", b.id);
    let child = process::spawn("/System/bin/netnstest", &args);
    assert!(child != ERROR && child != 0);
    initial.enter();
    assert_eq!(process::waitpid(child), 0);
    b.enter();
    let binding = net::udp_list().into_iter().find(|b| b.port == PORT).unwrap();
    assert_eq!(binding.owner_tid, process::getpid());
    assert_eq!(binding.recv_queue_len, 1);
    let mut packet = [0; 32];
    assert_eq!(net::udp_recvfrom(PORT, &mut packet), 9);
    assert_eq!(packet[8], b'C');

    // Keep three connections and three datagrams pending at once. Drain in
    // reverse order so a single global FIFO cannot masquerade as isolation.
    let d_client = initial.enqueue();
    let a_client = a.enqueue();
    let b_client = b.enqueue();
    b.receive(b_client);
    a.receive(a_client);
    initial.receive(d_client);
    a.stop();
    b.stop();
    initial.enter();
    assert_eq!(fs::close(a.fd), 0);
    assert_eq!(net::namespace_enter(a.fd), ERROR);
    assert_eq!(net::namespace_id(), 0);
    // Exceed the limit of 128 concurrent stacks by retiring each stack
    // before creating the next. A leaked fd pin would exhaust the pool.
    for _ in 0..132 {
        let id = net::namespace_unshare();
        assert!(id != 0 && id != ERROR);
        let fd = net::namespace_open();
        assert_ne!(fd, ERROR);
        initial.enter();
        assert_eq!(fs::close(fd), 0);
    }
    initial.receive(initial.enqueue());
    initial.stop();
    let mut restored = [0; 24];
    assert_eq!(net::get_config(&mut restored), 0);
    assert_eq!(restored, config);

    // A valid namespace handle alone must not grant switching privileges.
    assert_eq!(process::set_identity(1000), 0);
    assert_eq!(process::getuid(), 1000);
    assert_eq!(net::namespace_enter(b.fd), ERROR);
    assert_eq!(net::namespace_unshare(), ERROR);
    assert_eq!(net::namespace_id(), 0);
    assert_eq!(fs::close(b.fd), 0);
    assert_eq!(fs::close(initial.fd), 0);
    anyos_std::println!("NETNS_NATIVE_OK");
}
