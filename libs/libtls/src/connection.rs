//! TLS connection state machine.

use crate::cipher_suite::CipherSuite;
use crate::crypto::{chacha20poly1305, gcm};
use crate::error::TlsError;
use crate::handshake::{extensions, retry, tls12, tls13, NegotiatedVersion};
use crate::record::{
    ContentType, ProtocolVersion, RecordHeader, MAX_RECORD_PAYLOAD, RECORD_HEADER_SIZE,
};
use crate::{transport_random, transport_recv, transport_send, transport_sleep};
use alloc::vec::Vec;

/// Connection state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnState {
    Handshaking,
    Application,
    Closed,
    Error,
}

/// A TLS connection over a TCP socket.
pub struct TlsConnection {
    fd: u32,
    peer_certificate: Vec<u8>,
    peer_chain: Vec<u8>,
    state: ConnState,
    version: NegotiatedVersion,
    cipher_suite: CipherSuite,
    error: TlsError,
    // Application traffic keys
    client_key: Vec<u8>,
    client_iv: Vec<u8>,
    server_key: Vec<u8>,
    server_iv: Vec<u8>,
    // Sequence numbers
    send_seq: u64,
    recv_seq: u64,
    // Buffered decrypted data from partial record reads
    plaintext_buf: Vec<u8>,
    plaintext_pos: usize,
}

impl TlsConnection {
    /// Perform a TLS handshake over the given TCP socket.
    /// `verify` is off only for tools that examine a server.
    pub fn connect(fd: u32, host: &str, verify: bool) -> Result<Self, TlsError> {
        let shares = tls13::ClientShares::new(transport_random)?;
        let mut client_random = [0u8; 32];
        if transport_random(&mut client_random) != 32 {
            return Err(TlsError::KeyExchangeFailed);
        }
        // Everything the client sent and received before the ServerHello
        let mut client_hello = shares.client_hello(&client_random, host);
        send_plaintext_record(fd, ContentType::Handshake as u8, &client_hello)?;
        let mut server_hello = recv_server_hello(fd, false)?;
        let mut version = detect_version(&server_hello);
        let mut sent = retry::FIRST.to_vec();

        if version == NegotiatedVersion::Tls13 && retry::is_retry(&server_hello) {
            // Nothing else may follow in the same message.
            if tls12::message_length(&server_hello) != Some(server_hello.len()) {
                return Err(TlsError::UnexpectedMessage);
            }
            let suite = parse_cipher_suite(&server_hello)?;
            if !CipherSuite::TLS13_SUITES.contains(&suite) {
                return Err(TlsError::NoCipherSuite);
            }
            let (second, groups) =
                retry::client_hello(&shares, &client_random, host, &server_hello)?;
            sent = groups;
            send_plaintext_record(fd, ContentType::Handshake as u8, &second)?;
            client_hello = retry::transcript(suite, &client_hello, &server_hello, &second);
            server_hello = recv_server_hello(fd, true)?;
            version = detect_version(&server_hello);
            // The server has to keep to its choice, and may ask only once.
            if version != NegotiatedVersion::Tls13
                || retry::is_retry(&server_hello)
                || parse_cipher_suite(&server_hello)? != suite
            {
                return Err(TlsError::UnexpectedMessage);
            }
        }

        match version {
            NegotiatedVersion::Tls13 => {
                // Continue TLS 1.3 handshake from the ServerHello we already received.
                let hs = do_tls13_continuation(fd, &shares, &sent, &client_hello, &server_hello, verify)?;
                if verify {
                    crate::trust::verify(&hs.peer_chain, host)?;
                }

                Ok(Self {
                    fd,
                    peer_certificate: hs.peer_certificate,
                    peer_chain: hs.peer_chain,
                    state: ConnState::Application,
                    version: NegotiatedVersion::Tls13,
                    cipher_suite: hs.cipher_suite,
                    error: TlsError::None,
                    client_key: hs.client_app_key,
                    client_iv: hs.client_app_iv,
                    server_key: hs.server_app_key,
                    server_iv: hs.server_app_iv,
                    send_seq: 0,
                    recv_seq: 0,
                    plaintext_buf: Vec::new(),
                    plaintext_pos: 0,
                })
            }
            NegotiatedVersion::Tls12 => {
                // Parse cipher suite from ServerHello
                let cipher_suite = parse_cipher_suite(&server_hello)?;

                let hs = tls12::continue_handshake(fd, &shares, &client_hello, server_hello, cipher_suite, verify)?;
                if verify {
                    crate::trust::verify(&hs.peer_chain, host)?;
                }

                Ok(Self {
                    fd,
                    peer_certificate: hs.peer_certificate,
                    peer_chain: hs.peer_chain,
                    state: ConnState::Application,
                    version: NegotiatedVersion::Tls12,
                    cipher_suite,
                    error: TlsError::None,
                    client_key: hs.client_key,
                    client_iv: hs.client_iv,
                    server_key: hs.server_key,
                    server_iv: hs.server_iv,
                    send_seq: hs.next_seq,
                    recv_seq: hs.next_seq,
                    plaintext_buf: Vec::new(),
                    plaintext_pos: 0,
                })
            }
        }
    }

    pub fn negotiated(&self)->alloc::string::String{alloc::format!("{:?} · {:?}",self.version,self.cipher_suite)}
    pub fn peer_chain(&self)->&[u8]{&self.peer_chain}
    pub fn peer_certificate(&self) -> &[u8] { &self.peer_certificate }

    /// Send application data over the TLS connection.
    pub fn send(&mut self, data: &[u8]) -> i32 {
        if self.state != ConnState::Application {
            return -1;
        }

        // Encrypt and send as TLS record(s)
        let mut offset = 0;
        while offset < data.len() {
            let chunk_len = (data.len() - offset).min(16384); // Max record payload
            let chunk = &data[offset..offset + chunk_len];

            let record = match self.version {
                NegotiatedVersion::Tls13 => tls13::encrypt_record(
                    self.cipher_suite,
                    &self.client_key,
                    &self.client_iv,
                    self.send_seq,
                    chunk,
                    ContentType::ApplicationData as u8,
                ),
                NegotiatedVersion::Tls12 => tls12::protect(
                    self.cipher_suite,
                    &self.client_key,
                    &self.client_iv,
                    self.send_seq,
                    ContentType::ApplicationData as u8,
                    chunk,
                ),
            };

            if send_all(self.fd, &record).is_err() {
                self.state = ConnState::Error;
                self.error = TlsError::SendFailed;
                return -1;
            }
            self.send_seq += 1;
            offset += chunk_len;
        }

        data.len() as i32
    }

    /// Receive application data from the TLS connection.
    pub fn recv(&mut self, buf: &mut [u8]) -> i32 {
        loop {
            let n = self.recv_record(buf);
            if n != crate::NO_DATA {
                return n;
            }
        }
    }

    /// Like `recv`, but reads at most one record from the socket. Returns
    /// `NO_DATA` when that record was a handshake message and not data.
    pub fn recv_record(&mut self, buf: &mut [u8]) -> i32 {
        if self.state == ConnState::Closed || buf.is_empty() {
            return 0;
        }
        if self.state != ConnState::Application {
            return -1;
        }

        // Return buffered plaintext first
        if self.plaintext_pos < self.plaintext_buf.len() {
            let available = self.plaintext_buf.len() - self.plaintext_pos;
            let copy_len = available.min(buf.len());
            buf[..copy_len].copy_from_slice(
                &self.plaintext_buf[self.plaintext_pos..self.plaintext_pos + copy_len],
            );
            self.plaintext_pos += copy_len;
            if self.plaintext_pos >= self.plaintext_buf.len() {
                self.plaintext_buf.clear();
                self.plaintext_pos = 0;
            }
            return copy_len as i32;
        }

        let plaintext = {
            let mut header_buf = [0u8; RECORD_HEADER_SIZE];
            if recv_exact_raw(self.fd, &mut header_buf).is_err() {
                self.error = TlsError::RecvFailed;
                return -1;
            }
            let header = RecordHeader::parse(&header_buf);
            if header.length as usize > MAX_RECORD_PAYLOAD + 256 {
                self.error = TlsError::RecordOverflow;
                return -1;
            }

            // TLS 1.3 middlebox compat: skip ChangeCipherSpec records
            if header.content_type == ContentType::ChangeCipherSpec as u8 {
                let mut discard = alloc::vec![0u8; header.length as usize];
                let _ = recv_exact_raw(self.fd, &mut discard);
                return crate::NO_DATA;
            }

            let mut record_body = alloc::vec![0u8; header.length as usize];
            if recv_exact_raw(self.fd, &mut record_body).is_err() {
                self.error = TlsError::RecvFailed;
                return -1;
            }

            let record = match self.version {
                NegotiatedVersion::Tls13 => decrypt_tls13_app_record(
                    self.cipher_suite,
                    &self.server_key,
                    &self.server_iv,
                    self.recv_seq,
                    &record_body,
                ),
                NegotiatedVersion::Tls12 => decrypt_tls12_record(
                    self.cipher_suite,
                    &self.server_key,
                    &self.server_iv,
                    self.recv_seq,
                    header.content_type,
                    &record_body,
                ),
            };
            let pt = match record {
                Ok(data) => data,
                Err(TlsError::ConnectionClosed) => {
                    // An authenticated close_notify ends the byte stream.
                    // Waiting for another record turns a clean EOF into an
                    // apparent timeout on close-delimited HTTP responses.
                    self.state = ConnState::Closed;
                    return 0;
                }
                Err(error) => {
                    self.state = ConnState::Error;
                    self.error = error;
                    return -1;
                }
            };
            self.recv_seq += 1;

            // Post-handshake messages (NewSessionTicket, KeyUpdate) and
            // padding decrypt to nothing.
            if pt.is_empty() {
                return crate::NO_DATA;
            }
            pt
        };

        // Copy what we can to buf, buffer the rest
        let copy_len = plaintext.len().min(buf.len());
        buf[..copy_len].copy_from_slice(&plaintext[..copy_len]);

        if plaintext.len() > copy_len {
            self.plaintext_buf = plaintext[copy_len..].to_vec();
            self.plaintext_pos = 0;
        }

        copy_len as i32
    }

    /// Close the TLS connection.
    pub fn close(&mut self) {
        if self.state == ConnState::Application {
            // Send close_notify alert
            let alert = [1, 0]; // warning(1), close_notify(0)
            match self.version {
                NegotiatedVersion::Tls13 => {
                    let record = tls13::encrypt_record(
                        self.cipher_suite,
                        &self.client_key,
                        &self.client_iv,
                        self.send_seq,
                        &alert,
                        ContentType::Alert as u8,
                    );
                    let _ = transport_send(self.fd, &record);
                }
                NegotiatedVersion::Tls12 => {
                    let record = tls12::protect(
                        self.cipher_suite,
                        &self.client_key,
                        &self.client_iv,
                        self.send_seq,
                        ContentType::Alert as u8,
                        &alert,
                    );
                    let _ = transport_send(self.fd, &record);
                }
            }
        }
        self.state = ConnState::Closed;
    }

    pub fn last_error(&self) -> TlsError {
        self.error
    }
}

// -- Internal helpers --

fn detect_version(server_hello: &[u8]) -> NegotiatedVersion {
    // Check if ServerHello has supported_versions extension indicating TLS 1.3
    if server_hello.len() < 4 {
        return NegotiatedVersion::Tls12;
    }
    let body = &server_hello[4..];
    if body.len() < 38 {
        return NegotiatedVersion::Tls12;
    }

    // Skip to extensions
    let mut pos = 34; // version(2) + random(32)
    if pos >= body.len() {
        return NegotiatedVersion::Tls12;
    }
    let sid_len = body[pos] as usize;
    pos += 1 + sid_len + 2 + 1; // session_id + cipher_suite + compression

    if pos + 2 > body.len() {
        return NegotiatedVersion::Tls12;
    }
    let ext_len = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2;

    let ext_data = if pos + ext_len <= body.len() {
        &body[pos..pos + ext_len]
    } else {
        return NegotiatedVersion::Tls12;
    };

    let parsed = extensions::parse_server_hello_extensions(ext_data);
    if parsed.negotiated_version == Some(0x0304) {
        NegotiatedVersion::Tls13
    } else {
        NegotiatedVersion::Tls12
    }
}

fn parse_cipher_suite(server_hello: &[u8]) -> Result<CipherSuite, TlsError> {
    if server_hello.len() < 4 {
        return Err(TlsError::UnexpectedMessage);
    }
    let body = &server_hello[4..];
    if body.len() < 38 {
        return Err(TlsError::UnexpectedMessage);
    }
    let mut pos = 34;
    let sid_len = body[pos] as usize;
    pos += 1 + sid_len;
    if pos + 2 > body.len() {
        return Err(TlsError::UnexpectedMessage);
    }
    let suite_id = u16::from_be_bytes([body[pos], body[pos + 1]]);
    CipherSuite::from_u16(suite_id).ok_or(TlsError::NoCipherSuite)
}

/// Send ALL bytes, retrying on partial sends. TCP may accept fewer bytes
/// than requested when the send buffer is under pressure (many concurrent
/// connections). Without this, the server would receive a truncated TLS
/// record and either hang or send a fatal alert.
pub(crate) fn send_all(fd: u32, data: &[u8]) -> Result<(), TlsError> {
    let mut offset = 0;
    while offset < data.len() {
        let n = transport_send(fd, &data[offset..]);
        if n < 0 {
            return Err(TlsError::SendFailed);
        }
        if n == 0 {
            // TCP buffer full, brief sleep and retry
            transport_sleep(1);
            continue;
        }
        offset += n as usize;
    }
    Ok(())
}

fn send_plaintext_record(fd: u32, content_type: u8, data: &[u8]) -> Result<(), TlsError> {
    let header = RecordHeader {
        content_type,
        version: ProtocolVersion::TLS13_COMPAT,
        length: data.len() as u16,
    };
    let hdr = header.to_bytes();
    send_all(fd, &hdr)?;
    send_all(fd, data)?;
    Ok(())
}

/// The next record as it came: content type and body.
pub(crate) fn recv_record(fd: u32) -> Result<(u8, Vec<u8>), TlsError> {
    let mut hdr = [0u8; RECORD_HEADER_SIZE];
    recv_exact_raw(fd, &mut hdr)?;
    let header = RecordHeader::parse(&hdr);
    if header.length as usize > MAX_RECORD_PAYLOAD + 2048 {
        return Err(TlsError::RecordOverflow);
    }
    let mut body = alloc::vec![0u8; header.length as usize];
    recv_exact_raw(fd, &mut body)?;
    Ok((header.content_type, body))
}

fn recv_exact_raw(fd: u32, buf: &mut [u8]) -> Result<(), TlsError> {
    const MAX_EMPTY_READS: u32 = 10;
    let mut filled = 0;
    let mut retries = 0;
    while filled < buf.len() {
        let n = transport_recv(fd, &mut buf[filled..]);
        if n < 0 {
            return Err(TlsError::RecvFailed);
        }
        if n == 0 {
            retries += 1;
            if retries > MAX_EMPTY_READS {
                return Err(TlsError::RecvFailed);
            }
            transport_sleep(100);
            continue;
        }
        retries = 0;
        filled += n as usize;
    }
    Ok(())
}

/// The ServerHello, and in TLS 1.2 perhaps messages behind it. After a second
/// ClientHello the server may first send a ChangeCipherSpec, which means nothing.
fn recv_server_hello(fd: u32, second: bool) -> Result<Vec<u8>, TlsError> {
    let (mut content_type, mut hello) = recv_record(fd)?;
    if second && content_type == ContentType::ChangeCipherSpec as u8 {
        (content_type, hello) = recv_record(fd)?;
    }
    if content_type == ContentType::Alert as u8 {
        return Err(TlsError::AlertReceived);
    }
    // A long ServerHello may continue in the next record.
    while tls12::message_length(&hello).is_none_or(|length| hello.len() < length) {
        let (content_type, more) = recv_record(fd)?;
        if content_type != ContentType::Handshake as u8 || more.is_empty() {
            return Err(TlsError::UnexpectedMessage);
        }
        hello.extend_from_slice(&more);
    }
    if hello.first() != Some(&0x02) {
        return Err(TlsError::UnexpectedMessage);
    }
    Ok(hello)
}

const CERTIFICATE: u8 = 11;
const CERTIFICATE_VERIFY: u8 = 15;
const FINISHED: u8 = 20;

/// Continue TLS 1.3 handshake after we've already exchanged ClientHello/ServerHello.
pub(crate) fn do_tls13_continuation(
    fd: u32,
    shares: &tls13::ClientShares,
    sent: &[u16],
    client_hello: &[u8],
    server_hello: &[u8],
    verify: bool,
) -> Result<tls13::Tls13Handshake, TlsError> {
    // Parse ServerHello for cipher suite and key share
    let (cipher_suite, (group, server_key_data)) = parse_server_hello_full(server_hello)?;

    // Only a group whose public key the server got (RFC 8446 section 4.2.8)
    if !sent.contains(&group) {
        return Err(TlsError::KeyExchangeFailed);
    }
    let shared_secret = shares.agree(group, &server_key_data)?;

    // Build transcript from the messages we already have
    let mut transcript = Vec::with_capacity(4096);
    transcript.extend_from_slice(client_hello);
    transcript.extend_from_slice(server_hello);

    let hash_len = cipher_suite.hash_len();
    let transcript_hash = compute_hash(&transcript, cipher_suite);

    // Key schedule
    let zero_key = alloc::vec![0u8; hash_len];
    let empty_hash = compute_hash(&[], cipher_suite);

    let early_secret = hkdf_extract(cipher_suite, &zero_key, &zero_key);
    let derived1 = derive_secret(cipher_suite, &early_secret, b"derived", &empty_hash);
    let handshake_secret = hkdf_extract(cipher_suite, &derived1, &shared_secret);

    let s_hs_secret = derive_secret(
        cipher_suite,
        &handshake_secret,
        b"s hs traffic",
        &transcript_hash,
    );
    let c_hs_secret = derive_secret(
        cipher_suite,
        &handshake_secret,
        b"c hs traffic",
        &transcript_hash,
    );

    let s_hs_key = hkdf_expand_label(
        cipher_suite,
        &s_hs_secret,
        b"key",
        &[],
        cipher_suite.key_len(),
    );
    let s_hs_iv = hkdf_expand_label(
        cipher_suite,
        &s_hs_secret,
        b"iv",
        &[],
        cipher_suite.iv_len(),
    );

    // Receive encrypted server handshake messages
    let mut server_seq: u64 = 0;
    let mut server_finished_received = false;
    let mut peer_certificate = Vec::new();
    let mut peer_chain = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut proven = !verify;

    while !server_finished_received {
        let mut hdr = [0u8; RECORD_HEADER_SIZE];
        recv_exact_raw(fd, &mut hdr)?;
        let header = RecordHeader::parse(&hdr);
        if header.length as usize > MAX_RECORD_PAYLOAD + 256 {
            return Err(TlsError::RecordOverflow);
        }

        let mut record_body = alloc::vec![0u8; header.length as usize];
        recv_exact_raw(fd, &mut record_body)?;

        // Check for unencrypted ChangeCipherSpec (middlebox compatibility)
        if header.content_type == ContentType::ChangeCipherSpec as u8 {
            continue; // Ignore CCS in TLS 1.3
        }

        let plaintext =
            decrypt_tls13_record_raw(cipher_suite, &s_hs_key, &s_hs_iv, server_seq, &record_body)?;
        server_seq += 1;

        if plaintext.is_empty() {
            continue;
        }

        let real_ct = plaintext[plaintext.len() - 1];
        let msg_data = &plaintext[..plaintext.len() - 1];

        if real_ct == ContentType::Handshake as u8 {
            // A message may span records, and a record may carry several.
            pending.extend_from_slice(msg_data);
            while let Some(length) = tls12::message_length(&pending) {
                if length > tls12::MAX_MESSAGE {
                    return Err(TlsError::RecordOverflow);
                }
                if pending.len() < length {
                    break;
                }
                let rest = pending.split_off(length);
                let message = core::mem::replace(&mut pending, rest);
                match message[0] {
                    CERTIFICATE if peer_chain.is_empty() => {
                        peer_certificate = crate::peer_certificate::leaf(&message, true);
                        peer_chain = crate::peer_certificate::chain(&message, true);
                    }
                    CERTIFICATE_VERIFY if verify && !peer_chain.is_empty() => {
                        let signed = crate::trust::tls13_signed(&compute_hash(&transcript, cipher_suite));
                        let (scheme, signature) = tls12::signature(&message[4..])?;
                        crate::trust::verify_handshake(&peer_chain, scheme, &signed, signature, true)?;
                        proven = true;
                    }
                    CERTIFICATE | CERTIFICATE_VERIFY if verify => return Err(TlsError::UnexpectedMessage),
                    FINISHED => {
                        if !proven || !pending.is_empty() {
                            return Err(TlsError::UnexpectedMessage);
                        }
                        let key = hkdf_expand_label(cipher_suite, &s_hs_secret, b"finished", &[], hash_len);
                        let hash = compute_hash(&transcript, cipher_suite);
                        if !tls12::same_bytes(&message[4..], &compute_hmac(cipher_suite, &key, &hash)) {
                            return Err(TlsError::HandshakeFailed);
                        }
                        server_finished_received = true;
                    }
                    _ => {}
                }
                transcript.extend_from_slice(&message);
            }
        } else if real_ct == ContentType::Alert as u8 {
            return Err(TlsError::AlertReceived);
        }
    }

    // Send client Finished
    let transcript_hash_finished = compute_hash(&transcript, cipher_suite);
    let c_hs_key = hkdf_expand_label(
        cipher_suite,
        &c_hs_secret,
        b"key",
        &[],
        cipher_suite.key_len(),
    );
    let c_hs_iv = hkdf_expand_label(
        cipher_suite,
        &c_hs_secret,
        b"iv",
        &[],
        cipher_suite.iv_len(),
    );

    let finished_key = hkdf_expand_label(cipher_suite, &c_hs_secret, b"finished", &[], hash_len);
    let verify_data = compute_hmac(cipher_suite, &finished_key, &transcript_hash_finished);

    let mut finished_msg = Vec::with_capacity(4 + verify_data.len());
    finished_msg.push(20);
    let vlen = verify_data.len();
    finished_msg.push((vlen >> 16) as u8);
    finished_msg.push((vlen >> 8) as u8);
    finished_msg.push(vlen as u8);
    finished_msg.extend_from_slice(&verify_data);

    let encrypted = tls13::encrypt_record(
        cipher_suite,
        &c_hs_key,
        &c_hs_iv,
        0,
        &finished_msg,
        ContentType::Handshake as u8,
    );
    send_all(fd, &encrypted)?;

    // Derive application traffic secrets BEFORE adding client Finished to transcript.
    // Per RFC 8446 Section 7.1: app traffic secrets use Transcript-Hash(CH..SF),
    // which is ClientHello through Server Finished — NOT including Client Finished.
    let transcript_hash_for_app = compute_hash(&transcript, cipher_suite);

    transcript.extend_from_slice(&finished_msg);

    let derived2 = derive_secret(cipher_suite, &handshake_secret, b"derived", &empty_hash);
    let master_secret = hkdf_extract(cipher_suite, &derived2, &zero_key);

    let c_app = derive_secret(
        cipher_suite,
        &master_secret,
        b"c ap traffic",
        &transcript_hash_for_app,
    );
    let s_app = derive_secret(
        cipher_suite,
        &master_secret,
        b"s ap traffic",
        &transcript_hash_for_app,
    );

    Ok(tls13::Tls13Handshake {
        peer_certificate,
        peer_chain,
        cipher_suite,
        client_app_key: hkdf_expand_label(
            cipher_suite,
            &c_app,
            b"key",
            &[],
            cipher_suite.key_len(),
        ),
        client_app_iv: hkdf_expand_label(cipher_suite, &c_app, b"iv", &[], cipher_suite.iv_len()),
        server_app_key: hkdf_expand_label(
            cipher_suite,
            &s_app,
            b"key",
            &[],
            cipher_suite.key_len(),
        ),
        server_app_iv: hkdf_expand_label(cipher_suite, &s_app, b"iv", &[], cipher_suite.iv_len()),
    })
}

fn parse_server_hello_full(server_hello: &[u8]) -> Result<(CipherSuite, (u16, Vec<u8>)), TlsError> {
    if server_hello.len() < 4 {
        return Err(TlsError::UnexpectedMessage);
    }
    let body = &server_hello[4..];
    if body.len() < 38 {
        return Err(TlsError::UnexpectedMessage);
    }

    let mut pos = 34;
    let sid_len = body[pos] as usize;
    pos += 1 + sid_len;

    if pos + 2 > body.len() {
        return Err(TlsError::UnexpectedMessage);
    }
    let suite_id = u16::from_be_bytes([body[pos], body[pos + 1]]);
    let cipher_suite = CipherSuite::from_u16(suite_id).ok_or(TlsError::NoCipherSuite)?;
    pos += 2 + 1; // cipher + compression

    let mut key_share = None;
    if pos + 2 <= body.len() {
        let ext_len = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
        pos += 2;
        if pos + ext_len <= body.len() {
            let parsed = extensions::parse_server_hello_extensions(&body[pos..pos + ext_len]);
            key_share = parsed.key_share;
        }
    }

    let key_share = key_share.ok_or(TlsError::KeyExchangeFailed)?;
    Ok((cipher_suite, key_share))
}

// -- Crypto helpers (reused from tls13 module pattern) --

pub(crate) fn compute_hash(data: &[u8], suite: CipherSuite) -> Vec<u8> {
    match suite {
        CipherSuite::Aes256GcmSha384 => crate::crypto::sha384::sha384(data).to_vec(),
        _ => crate::crypto::sha256::sha256(data).to_vec(),
    }
}

fn compute_hmac(suite: CipherSuite, key: &[u8], data: &[u8]) -> Vec<u8> {
    match suite {
        CipherSuite::Aes256GcmSha384 => crate::crypto::hmac::hmac_sha384(key, data).to_vec(),
        _ => crate::crypto::hmac::hmac_sha256(key, data).to_vec(),
    }
}

fn hkdf_extract(suite: CipherSuite, salt: &[u8], ikm: &[u8]) -> Vec<u8> {
    match suite {
        CipherSuite::Aes256GcmSha384 => {
            crate::crypto::hkdf::hkdf_extract_sha384(salt, ikm).to_vec()
        }
        _ => crate::crypto::hkdf::hkdf_extract_sha256(salt, ikm).to_vec(),
    }
}

fn derive_secret(suite: CipherSuite, secret: &[u8], label: &[u8], hash: &[u8]) -> Vec<u8> {
    let mut out = alloc::vec![0u8; suite.hash_len()];
    match suite {
        CipherSuite::Aes256GcmSha384 => {
            crate::crypto::hkdf::tls13_hkdf_expand_label_sha384(secret, label, hash, &mut out)
        }
        _ => crate::crypto::hkdf::tls13_hkdf_expand_label_sha256(secret, label, hash, &mut out),
    }
    out
}

fn hkdf_expand_label(
    suite: CipherSuite,
    secret: &[u8],
    label: &[u8],
    context: &[u8],
    length: usize,
) -> Vec<u8> {
    let mut out = alloc::vec![0u8; length];
    match suite {
        CipherSuite::Aes256GcmSha384 => {
            crate::crypto::hkdf::tls13_hkdf_expand_label_sha384(secret, label, context, &mut out)
        }
        _ => crate::crypto::hkdf::tls13_hkdf_expand_label_sha256(secret, label, context, &mut out),
    }
    out
}

fn build_nonce(iv: &[u8], seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    let len = iv.len().min(12);
    nonce[..len].copy_from_slice(&iv[..len]);
    let seq_bytes = seq.to_be_bytes();
    for i in 0..8 {
        nonce[4 + i] ^= seq_bytes[i];
    }
    nonce
}

/// Decrypt a TLS 1.3 record and return the plaintext WITH the content type
/// byte still at the end. Used by both handshake and application data paths.
fn decrypt_tls13_record_raw(
    suite: CipherSuite,
    key: &[u8],
    iv: &[u8],
    seq: u64,
    ciphertext: &[u8],
) -> Result<Vec<u8>, TlsError> {
    if ciphertext.len() < 17 {
        // Need at least 1 byte plaintext + 16 byte tag
        return Err(TlsError::DecryptionFailed);
    }
    let nonce = build_nonce(iv, seq);
    let tag_start = ciphertext.len() - 16;
    let mut data = ciphertext[..tag_start].to_vec();
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&ciphertext[tag_start..]);

    let record_len = ciphertext.len();
    let aad = [23, 0x03, 0x03, (record_len >> 8) as u8, record_len as u8];

    let ok = aead_decrypt(suite, key, &nonce, &aad, &mut data, &tag)?;
    if !ok {
        return Err(TlsError::DecryptionFailed);
    }

    // Strip trailing zeros (TLS 1.3 padding) but keep the content type byte
    while data.len() > 1 && data[data.len() - 1] == 0 && data[data.len() - 2] == 0 {
        data.pop();
    }
    Ok(data)
}

/// Decrypt a TLS 1.3 application-data record.
/// Returns only ApplicationData content. Post-handshake messages
/// (NewSessionTicket etc.) return empty Vec to signal "read next record".
fn decrypt_tls13_app_record(
    suite: CipherSuite,
    key: &[u8],
    iv: &[u8],
    seq: u64,
    ciphertext: &[u8],
) -> Result<Vec<u8>, TlsError> {
    let mut data = decrypt_tls13_record_raw(suite, key, iv, seq, ciphertext)?;
    if data.is_empty() {
        return Ok(Vec::new());
    }

    let content_type = data[data.len() - 1];
    data.pop(); // Remove content type byte

    if content_type == ContentType::ApplicationData as u8 {
        Ok(data)
    } else if content_type == ContentType::Alert as u8 {
        if data.len() >= 2 && data[0] == 1 && data[1] == 0 {
            return Err(TlsError::ConnectionClosed); // close_notify
        }
        Err(TlsError::AlertReceived)
    } else {
        // Post-handshake messages (NewSessionTicket, KeyUpdate, etc.)
        Ok(Vec::new())
    }
}

fn decrypt_tls12_record(
    suite: CipherSuite,
    key: &[u8],
    iv: &[u8],
    seq: u64,
    content_type: u8,
    record_body: &[u8],
) -> Result<Vec<u8>, TlsError> {
    let data = tls12::unprotect(suite, key, iv, seq, content_type, record_body)?;
    if content_type == ContentType::ApplicationData as u8 {
        Ok(data)
    } else if content_type == ContentType::Alert as u8 {
        Err(if data.last() == Some(&0) { TlsError::ConnectionClosed } else { TlsError::AlertReceived })
    } else {
        // Requests to renegotiate are ignored (RFC 5246 section 7.4.1.1).
        Ok(Vec::new())
    }
}

pub(crate) fn aead_decrypt(
    suite: CipherSuite,
    key: &[u8],
    nonce: &[u8; 12],
    aad: &[u8],
    data: &mut [u8],
    tag: &[u8; 16],
) -> Result<bool, TlsError> {
    Ok(match suite {
        CipherSuite::Chacha20Poly1305Sha256
        | CipherSuite::EcdheRsaChacha20Poly1305Sha256
        | CipherSuite::EcdheEcdsaChacha20Poly1305Sha256 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(key);
            chacha20poly1305::decrypt(&k, nonce, aad, data, tag)
        }
        CipherSuite::Aes128GcmSha256
        | CipherSuite::EcdheRsaAes128GcmSha256
        | CipherSuite::EcdheEcdsaAes128GcmSha256 => {
            let mut k = [0u8; 16];
            k.copy_from_slice(key);
            gcm::AesGcm::new_128(&k).decrypt(nonce, aad, data, tag)
        }
        CipherSuite::Aes256GcmSha384
        | CipherSuite::EcdheRsaAes256GcmSha384
        | CipherSuite::EcdheEcdsaAes256GcmSha384 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(key);
            gcm::AesGcm::new_256(&k).decrypt(nonce, aad, data, tag)
        }
    })
}

pub(crate) fn aead_encrypt(
    suite: CipherSuite,
    key: &[u8],
    nonce: &[u8; 12],
    aad: &[u8],
    data: &mut [u8],
    tag: &mut [u8; 16],
) {
    match suite {
        CipherSuite::Chacha20Poly1305Sha256
        | CipherSuite::EcdheRsaChacha20Poly1305Sha256
        | CipherSuite::EcdheEcdsaChacha20Poly1305Sha256 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(key);
            chacha20poly1305::encrypt(&k, nonce, aad, data, tag);
        }
        CipherSuite::Aes128GcmSha256
        | CipherSuite::EcdheRsaAes128GcmSha256
        | CipherSuite::EcdheEcdsaAes128GcmSha256 => {
            let mut k = [0u8; 16];
            k.copy_from_slice(key);
            gcm::AesGcm::new_128(&k).encrypt(nonce, aad, data, tag);
        }
        CipherSuite::Aes256GcmSha384
        | CipherSuite::EcdheRsaAes256GcmSha384
        | CipherSuite::EcdheEcdsaAes256GcmSha384 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(key);
            gcm::AesGcm::new_256(&k).encrypt(nonce, aad, data, tag);
        }
    }
}
