//! libtls -- Pure Rust TLS 1.3/1.2 implementation for anyOS.
//!
//! Replaces BearSSL with a fully Rust-based TLS stack supporting:
//! - TLS 1.3 (RFC 8446) -- preferred
//! - TLS 1.2 (RFC 5246) -- fallback
//!
//! Cipher suites:
//! - TLS_AES_128_GCM_SHA256 (0x1301)
//! - TLS_AES_256_GCM_SHA384 (0x1302)
//! - TLS_CHACHA20_POLY1305_SHA256 (0x1303)
//! - TLS 1.2: ECDHE with RSA or ECDSA and AES-128-GCM, AES-256-GCM or
//!   ChaCha20-Poly1305
//!
//! Key exchange: X25519 (primary), ECDHE-P256 (fallback)

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

pub mod cipher_suite;
pub mod connection;
pub mod crypto;
pub mod error;
pub mod handshake;
mod links;
pub mod record;
pub mod roots;
mod system;
pub mod trust;
#[cfg(test)]
mod trust_tests;
pub mod windows_root;
pub mod x509;
mod peer_certificate;

use alloc::string::String;
use alloc::vec::Vec;
use connection::TlsConnection;
pub use roots::roots;
#[cfg(not(target_os = "none"))]
pub use system::set_fetch_for_tests;
pub use trust::{authority, check_server, ask, ask_from_app, may_be_trusted, reason};
#[cfg(test)]
use error::TlsError;

// ---------------------------------------------------------------------------
// Transport callbacks (set by consumer)
// ---------------------------------------------------------------------------

/// Send data over TCP. Returns bytes sent, negative on error.
pub type SendFn = fn(fd: u32, data: &[u8]) -> i32;
/// Receive data from TCP. Returns bytes read, 0=EOF, negative=error.
pub type RecvFn = fn(fd: u32, buf: &mut [u8]) -> i32;
/// Sleep for the given number of milliseconds.
pub type SleepFn = fn(ms: u32);
/// Fill buffer with random bytes. Returns bytes written.
pub type RandomFn = fn(buf: &mut [u8]) -> u32;

struct TransportCallbacks {
    send: SendFn,
    recv: RecvFn,
    sleep: SleepFn,
    random: RandomFn,
}

// Default stubs that return errors (must be replaced before use)
fn default_send(_fd: u32, _data: &[u8]) -> i32 {
    -1
}
fn default_recv(_fd: u32, _buf: &mut [u8]) -> i32 {
    -1
}
fn default_sleep(_ms: u32) {}
fn default_random(buf: &mut [u8]) -> u32 {
    for b in buf.iter_mut() {
        *b = 0;
    }
    buf.len() as u32
}

/// Register transport callbacks before performing TLS operations.
pub fn set_transport(send: SendFn, recv: RecvFn, sleep: SleepFn, random: RandomFn) {
    with_table(|table| {
        table.transport = TransportCallbacks {
            send,
            recv,
            sleep,
            random,
        };
    });
}

// Copy the function pointers under the lock and run callbacks outside it.
// Network I/O can block and must never serialize unrelated TLS connections.
pub(crate) fn transport_send(fd: u32, data: &[u8]) -> i32 {
    let send = with_table(|table| table.transport.send);
    send(fd, data)
}

pub(crate) fn transport_recv(fd: u32, buf: &mut [u8]) -> i32 {
    let recv = with_table(|table| table.transport.recv);
    recv(fd, buf)
}

pub(crate) fn transport_sleep(ms: u32) {
    let sleep = with_table(|table| table.transport.sleep);
    sleep(ms);
}

pub(crate) fn transport_random(buf: &mut [u8]) -> u32 {
    let random = with_table(|table| table.transport.random);
    random(buf)
}

// ---------------------------------------------------------------------------
// Connection table

pub type TlsHandle = u32;

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

struct ConnEntry {
    handle: TlsHandle,
    // None while a call has exclusive ownership of the connection.
    conn: Option<TlsConnection>,
}

struct Table {
    entries: Vec<ConnEntry>,
    next: TlsHandle,
    transport: TransportCallbacks,
    /// Refused certificates that the user may be asked about.
    questions: Vec<(String, String)>,
    /// Servers that a shared library asked about.
    asked: Vec<String>,
    /// Chains whose lists of revoked certificates were read, and until when
    /// that counts.
    current: Vec<([u8; 32], u64)>,
}

struct SharedTable(UnsafeCell<Table>);
// SAFETY: with_table is the only accessor and holds TABLE_LOCK for the
// lifetime of the mutable reference. No references escape the closure.
unsafe impl Sync for SharedTable {}

static TABLE_LOCK: AtomicBool = AtomicBool::new(false);
static TABLE: SharedTable = SharedTable(UnsafeCell::new(Table {
    entries: Vec::new(),
    next: 1,
    transport: TransportCallbacks {
        send: default_send,
        recv: default_recv,
        sleep: default_sleep,
        random: default_random,
    },
    questions: Vec::new(),
    asked: Vec::new(),
    current: Vec::new(),
}));

/// The latest refusal of each server, for a few servers.
pub(crate) fn remember_question(host: &str, question: String) {
    with_table(|table| {
        table.questions.retain(|(of, _)| of != host);
        if table.questions.len() >= 16 {
            table.questions.remove(0);
        }
        table.questions.push((host.into(), question));
    });
}

pub(crate) fn not_revoked_lately(chain: &[u8; 32], now: u64) -> bool {
    with_table(|table| table.current.iter().any(|(of, until)| of == chain && now < *until))
}

pub(crate) fn remember_not_revoked(chain: [u8; 32], until: u64) {
    with_table(|table| {
        table.current.retain(|(of, _)| *of != chain);
        if table.current.len() >= 64 {
            table.current.remove(0);
        }
        table.current.push((chain, until));
    });
}

/// Seconds since 1970, 0 if the clock is not set.
pub fn now() -> u64 {
    system::now()
}

/// Whether this is the first time for a server.
pub(crate) fn first_question(host: &str) -> bool {
    with_table(|table| {
        let first = !table.asked.iter().any(|of| of == host);
        if first {
            table.asked.push(host.into());
        }
        first
    })
}

/// It stays, so that somebody who said no can think again.
pub(crate) fn question(host: &str) -> Option<String> {
    with_table(|table| table.questions.iter().find(|(of, _)| of == host).map(|(_, question)| question.clone()))
}

fn with_table<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            TABLE_LOCK.store(false, Ordering::Release);
        }
    }
    while TABLE_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    let _guard = Guard;
    f(unsafe { &mut *TABLE.0.get() })
}

fn insert_conn(conn: TlsConnection) -> TlsHandle {
    with_table(|table| {
        let handle = table.next;
        table.next += 1;
        table.entries.push(ConnEntry {
            handle,
            conn: Some(conn),
        });
        handle
    })
}

/// Take ownership during the operation. Holding a raw pointer into the
/// table across an unlock would let Vec reallocation invalidate it.
fn with_conn<R>(handle: TlsHandle, f: impl FnOnce(&mut TlsConnection) -> R) -> Option<R> {
    let mut conn = with_table(|table| {
        let entry = table
            .entries
            .iter_mut()
            .find(|entry| entry.handle == handle)?;
        entry.conn.take()
    })?;
    let result = f(&mut conn);
    with_table(|table| {
        // A concurrent close removes the entry. Never resurrect it or
        // access the underlying socket once an in-flight call finishes.
        if let Some(entry) = table
            .entries
            .iter_mut()
            .find(|entry| entry.handle == handle)
        {
            entry.conn = Some(conn);
        }
    });
    Some(result)
}

fn remove_conn(handle: TlsHandle) -> Option<TlsConnection> {
    with_table(|table| {
        let idx = table
            .entries
            .iter()
            .position(|entry| entry.handle == handle)?;
        table.entries.swap_remove(idx).conn
    })
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Establish a TLS connection over an existing TCP socket.
/// The socket must already be connected. `host` is the name or address that
/// the user asked for, and the certificate of the server has to match it.
/// Returns a positive TLS handle on success, negative error code on failure.
/// If `may_be_trusted` accepts that code, the user can decide with `ask`.
///
/// Thread-safe: multiple threads can call connect() concurrently.
/// Each connection gets its own handle and independent state.
pub fn connect(fd: u32, host: &str) -> i32 {
    open(fd, host, true)
}

/// Like `connect`, but with any certificate. Only for tools that examine a
/// server and send it nothing private, and where the user switches the check
/// off for one call, like `curl -k`.
pub fn connect_to_inspect(fd: u32, host: &str) -> i32 {
    open(fd, host, false)
}

fn open(fd: u32, host: &str, verify: bool) -> i32 {
    match TlsConnection::connect(fd, host, verify) {
        Ok(conn) => insert_conn(conn) as i32,
        Err(e) => -(e as i32),
    }
}

/// Send data over the TLS connection identified by `handle`.
/// Returns bytes sent on success, negative on error.
///
/// Thread-safe: different handles can be used concurrently.
/// Concurrent calls on the same handle fail immediately with -1.
pub fn send(handle: TlsHandle, data: &[u8]) -> i32 {
    with_conn(handle, |conn| conn.send(data)).unwrap_or(-1)
}

/// Receive data from the TLS connection identified by `handle`.
/// Returns bytes read, 0 on EOF, negative on error.
pub fn recv(handle: TlsHandle, buf: &mut [u8]) -> i32 {
    with_conn(handle, |conn| conn.recv(buf)).unwrap_or(-1)
}

/// `recv_record` consumed a record that carried no application data.
pub const NO_DATA: i32 = -1000;

/// Like `recv`, but reads at most one record. A caller that saw bytes on the
/// socket is not held up when they turn out to be a handshake message; it
/// gets `NO_DATA` instead. Pass at least 16 KB to receive whole records.
pub fn recv_record(handle: TlsHandle, buf: &mut [u8]) -> i32 {
    with_conn(handle, |conn| conn.recv_record(buf)).unwrap_or(-1)
}

/// Retire the TLS handle. An idle connection sends close_notify. An in-flight
/// operation retains exclusive ownership until it returns, then drops the
/// connection. The caller must keep the TCP socket alive until that point.
pub fn close(handle: TlsHandle) {
    if let Some(mut conn) = remove_conn(handle) {
        conn.close();
    }
}

/// Get the last error code for a connection.
pub fn last_error(handle: TlsHandle) -> i32 {
    with_conn(handle, |conn| conn.last_error() as i32).unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use core::sync::atomic::{AtomicU32, Ordering};
    use rcgen::generate_simple_self_signed;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ServerConfig, ServerConnection, StreamOwned};
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::Duration;

    static TEST_LOCK: Mutex<()> = Mutex::new(());
    static NEXT_FD: AtomicU32 = AtomicU32::new(1000);
    static SOCKETS: OnceLock<Mutex<BTreeMap<u32, TcpStream>>> = OnceLock::new();

    fn socket_map() -> &'static Mutex<BTreeMap<u32, TcpStream>> {
        SOCKETS.get_or_init(|| Mutex::new(BTreeMap::new()))
    }

    fn register_stream(stream: TcpStream) -> u32 {
        let fd = NEXT_FD.fetch_add(1, Ordering::SeqCst);
        socket_map().lock().unwrap().insert(fd, stream);
        fd
    }

    fn unregister_stream(fd: u32) {
        socket_map().lock().unwrap().remove(&fd);
    }

    fn test_send(fd: u32, data: &[u8]) -> i32 {
        let mut guard = socket_map().lock().unwrap();
        let Some(stream) = guard.get_mut(&fd) else {
            return -1;
        };
        match stream.write(data) {
            Ok(n) => n as i32,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => 0,
            Err(_) => -1,
        }
    }

    fn test_recv(fd: u32, buf: &mut [u8]) -> i32 {
        let mut guard = socket_map().lock().unwrap();
        let Some(stream) = guard.get_mut(&fd) else {
            return -1;
        };
        match stream.read(buf) {
            Ok(n) => n as i32,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => 0,
            Err(_) => -1,
        }
    }

    fn test_sleep(ms: u32) {
        thread::sleep(Duration::from_millis(ms as u64));
    }

    fn test_random(buf: &mut [u8]) -> u32 {
        // Deterministic but non-zero bytes keep tests reproducible.
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        buf.len() as u32
    }

    fn install_test_transport() {
        set_transport(test_send, test_recv, test_sleep, test_random);
    }

    fn make_server_config() -> (ServerConfig, CertificateDer<'static>) {
        let cert = generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let cert_der: CertificateDer<'static> = cert.cert.der().clone();
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));
        let cfg = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![cert_der.clone()], key_der)
            .unwrap();
        (cfg, cert_der)
    }

    #[test]
    fn tls_connect_send_recv_close_works_against_local_server() {
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();

        let (server_cfg, _) = make_server_config();
        assert_tls_roundtrip(server_cfg);
    }

    #[test]
    fn tls13_roundtrip_with_one_group_only() {
        use rustls::crypto::aws_lc_rs::{cipher_suite as suites, kx_group};
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();
        // The server asks for a second ClientHello with secp384r1. Both hashes
        // are used then.
        for (group, suite) in [
            (kx_group::SECP256R1, suites::TLS13_AES_128_GCM_SHA256),
            (kx_group::SECP384R1, suites::TLS13_AES_128_GCM_SHA256),
            (kx_group::SECP384R1, suites::TLS13_AES_256_GCM_SHA384),
        ] {
            tls13_roundtrip(group, suite);
        }
    }

    fn tls13_roundtrip(
        group: &'static dyn rustls::crypto::SupportedKxGroup,
        suite: rustls::SupportedCipherSuite,
    ) {
        let mut provider = rustls::crypto::aws_lc_rs::default_provider();
        provider.kx_groups = vec![group];
        provider.cipher_suites = vec![suite];
        let cert = generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));
        let config = ServerConfig::builder_with_provider(std::sync::Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.cert.der().clone()], key)
            .unwrap();
        assert_tls_roundtrip(config);
    }

    #[test]
    fn tls12_roundtrip_with_every_suite_and_group() {
        use rustls::crypto::aws_lc_rs::{cipher_suite as suites, kx_group};
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();
        for group in [kx_group::X25519, kx_group::SECP256R1, kx_group::SECP384R1] {
            for (suite, rsa) in [
                (suites::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256, false),
                (suites::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384, false),
                (suites::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256, false),
                (suites::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, true),
                (suites::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384, true),
                (suites::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256, true),
            ] {
                let mut provider = rustls::crypto::aws_lc_rs::default_provider();
                provider.kx_groups = vec![group];
                provider.cipher_suites = vec![suite];
                let algorithm = if rsa { &rcgen::PKCS_RSA_SHA256 } else { &rcgen::PKCS_ECDSA_P256_SHA256 };
                let key = rcgen::KeyPair::generate_for(algorithm).unwrap();
                let cert = rcgen::CertificateParams::new(vec!["localhost".into()]).unwrap().self_signed(&key).unwrap();
                let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
                let config = ServerConfig::builder_with_provider(std::sync::Arc::new(provider))
                    .with_protocol_versions(&[&rustls::version::TLS12])
                    .unwrap()
                    .with_no_client_auth()
                    .with_single_cert(vec![cert.der().clone()], key)
                    .unwrap();
                assert_tls_roundtrip(config);
            }
        }
    }

    fn assert_tls_roundtrip(server_cfg: ServerConfig) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server_thread = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let conn = ServerConnection::new(std::sync::Arc::new(server_cfg)).unwrap();
            let mut tls = StreamOwned::new(conn, tcp);

            let mut req = [0u8; 5];
            tls.read_exact(&mut req).unwrap();
            assert_eq!(&req, b"ping!");
            tls.write_all(b"pong-first").unwrap();
            tls.conn.send_close_notify();
            tls.flush().unwrap();
        });

        let tcp = TcpStream::connect(addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        let fd = register_stream(tcp);

        let handle = connect_to_inspect(fd, "localhost");
        assert!(handle > 0, "connect failed with {}", handle);

        assert_eq!(send(handle as u32, b"ping!"), 5);

        let mut buf = [0u8; 32];
        let n = recv(handle as u32, &mut buf);
        assert!(n > 0, "recv failed with {}", n);
        assert_eq!(&buf[..n as usize], b"pong-first");
        assert_eq!(recv(handle as u32, &mut buf), 0, "peer close_notify");
        assert_eq!(recv(handle as u32, &mut buf), 0, "EOF persists");

        assert_eq!(last_error(handle as u32), 0);
        close(handle as u32);
        unregister_stream(fd);
        server_thread.join().unwrap();
    }

    #[test]
    fn tls_recv_buffers_partial_plaintext_across_calls() {
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();

        let (server_cfg, cert_der) = make_server_config();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server_thread = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let conn = ServerConnection::new(std::sync::Arc::new(server_cfg)).unwrap();
            let mut tls = StreamOwned::new(conn, tcp);

            let mut req = [0u8; 4];
            tls.read_exact(&mut req).unwrap();
            assert_eq!(&req, b"more");
            tls.write_all(b"abcdef").unwrap();
            tls.flush().unwrap();
        });

        let tcp = TcpStream::connect(addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        let fd = register_stream(tcp);

        let handle = connect_to_inspect(fd, "localhost");
        assert!(handle > 0, "connect failed with {}", handle);
        assert_eq!(send(handle as u32, b"more"), 4);

        let mut small = [0u8; 3];
        let n1 = recv(handle as u32, &mut small);
        assert_eq!(n1, 3);
        assert_eq!(&small, b"abc");

        let mut rest = [0u8; 8];
        let n2 = recv(handle as u32, &mut rest);
        assert_eq!(n2, 3);
        assert_eq!(&rest[..3], b"def");

        close(handle as u32);
        unregister_stream(fd);
        server_thread.join().unwrap();
    }

    #[test]
    fn close_and_table_growth_during_io_do_not_alias_or_revive_handle() {
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();
        let (config, _) = make_server_config();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            let mut conn = ServerConnection::new(std::sync::Arc::new(config)).unwrap();
            conn.complete_io(&mut tcp).unwrap();
        });
        let fd = register_stream(TcpStream::connect(addr).unwrap());
        let handle = connect_to_inspect(fd, "localhost");
        assert!(handle > 0);
        let handle = handle as u32;
        with_conn(handle, |conn| {
            thread::spawn(move || {
                with_table(|table| table.entries.reserve(128));
                assert_eq!(send(handle, b"busy"), -1);
                close(handle);
                assert_eq!(last_error(handle), -1);
            })
            .join()
            .unwrap();
            assert_eq!(conn.last_error(), TlsError::None);
        })
        .unwrap();
        assert_eq!(last_error(handle), -1);
        unregister_stream(fd);
        server.join().unwrap();
    }

    #[test]
    fn invalid_handle_reports_error() {
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();

        assert_eq!(send(0xDEAD_BEEF, b"x"), -1);
        let mut buf = [0u8; 1];
        assert_eq!(recv(0xDEAD_BEEF, &mut buf), -1);
        assert_eq!(last_error(0xDEAD_BEEF), -1);
    }

    #[test]
    #[ignore]
    fn public_servers_answer() {
        let _guard = TEST_LOCK.lock().unwrap();
        install_test_transport();
        // LIBTLS_HOSTS names other servers, separated by commas.
        let hosts = std::env::var("LIBTLS_HOSTS").unwrap_or("www.google.de".into());
        for host in hosts.split(',') {
            let tcp = TcpStream::connect((host, 443)).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            tcp.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
            let fd = register_stream(tcp);
            let handle = connect_to_inspect(fd, host);
            assert!(handle > 0, "{host}: connect failed with {handle}");
            let request = alloc::format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
            assert_eq!(send(handle as u32, request.as_bytes()), request.len() as i32);
            let mut buf = [0u8; 512];
            let n = recv(handle as u32, &mut buf);
            assert!(n > 12, "{host}: recv returned {n}");
            assert!(buf.starts_with(b"HTTP/1.1 "), "{host}");
            let suite = with_conn(handle as u32, |conn| conn.negotiated()).unwrap();
            std::println!("{host}: {suite} {}", core::str::from_utf8(&buf[9..12]).unwrap());
            close(handle as u32);
            unregister_stream(fd);
        }
    }
}

/// Leaf DER bytes received from the peer. This does not assert trust or hostname validity.
pub fn peer_certificate(handle: TlsHandle) -> alloc::vec::Vec<u8> {
    with_conn(handle, |c| c.peer_certificate().to_vec()).unwrap_or_default()
}

/// Peer chain metadata, without a trust decision.
pub fn peer_chain(handle:TlsHandle)->alloc::vec::Vec<u8>{with_conn(handle,|c|c.peer_chain().to_vec()).unwrap_or_default()}

/// Negotiated protocol and cipher identifiers, without a strength assessment.
pub fn negotiated(handle:TlsHandle)->alloc::string::String{with_conn(handle,|c|c.negotiated()).unwrap_or_default()}
