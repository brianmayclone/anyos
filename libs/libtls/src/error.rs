//! TLS error types.

/// TLS error codes. Numeric values are used as negative return codes in the public API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum TlsError {
    /// No error.
    None = 0,
    /// No free connection slots.
    NoSlotsAvailable = 1,
    /// TCP send failed.
    SendFailed = 2,
    /// TCP receive failed or timed out.
    RecvFailed = 3,
    /// TLS handshake failed (generic).
    HandshakeFailed = 4,
    /// Server sent an unexpected message.
    UnexpectedMessage = 5,
    /// Record layer decode error.
    RecordOverflow = 6,
    /// Server sent a fatal alert.
    AlertReceived = 7,
    /// No common cipher suite with server.
    NoCipherSuite = 8,
    /// Certificate parsing error.
    CertificateError = 9,
    /// Server signature verification failed.
    SignatureVerifyFailed = 10,
    /// Connection already closed.
    ConnectionClosed = 11,
    /// Internal error (bug).
    InternalError = 12,
    /// Decryption failed (bad MAC or padding).
    DecryptionFailed = 13,
    /// Unsupported TLS version from server.
    UnsupportedVersion = 14,
    /// Key exchange failed.
    KeyExchangeFailed = 15,
    /// The certificate is no longer valid.
    CertificateExpired = 16,
    /// The certificate is not valid yet, or the clock is wrong.
    CertificateNotYetValid = 17,
    /// The certificate belongs to another server.
    WrongName = 18,
    /// No known authority stands behind the certificate, or a part of the
    /// chain is missing.
    UnknownIssuer = 19,
    /// The server issued the certificate itself.
    SelfSigned = 20,
    /// The authority has withdrawn the certificate.
    Revoked = 21,
}
