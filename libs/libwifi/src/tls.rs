// SPDX-License-Identifier: MIT
//! EAP-TLS 1.2 with BearSSL. One client per association. Only the station
//! process needs this module, and the transport is supplied by EAP.
use crate::eap::{TlsClient, TlsError};
use alloc::vec::Vec;
use core::{
    ffi::{c_int, c_void},
    marker::PhantomData,
    mem::MaybeUninit,
};
use zeroize::{Zeroize, Zeroizing};

/// DER inputs are binary, without PEM headers. Secret input buffers remain
/// the caller's responsibility and should be erased after use.
pub struct ClientConfig<'a> {
    /// Expected authentication server DNS name (ASCII or IDNA A-labels).
    pub server_name: &'a str,
    /// Explicit CA trust anchor for this network.
    pub ca_der: &'a [u8],
    /// Client certificate first, followed by any intermediate certificates.
    pub chain_der: &'a [&'a [u8]],
    /// Unencrypted RSA or EC private key (PKCS#8, PKCS#1 or SEC1).
    pub key_der: &'a [u8],
    /// Current trusted time for certificate validation.
    pub unix_seconds: u64,
    /// Fresh, unpredictable CSPRNG output for this handshake.
    pub entropy: &'a [u8; 32],
}

#[repr(C)]
struct Bytes {
    data: *const u8,
    len: usize,
}

impl From<&[u8]> for Bytes {
    fn from(buf: &[u8]) -> Self {
        Self {
            data: buf.as_ptr(),
            len: buf.len(),
        }
    }
}

extern "C" {
    fn wifi_tls_size() -> usize;
    fn wifi_tls_init(
        session: *mut c_void,
        name: *const u8,
        ca: Bytes,
        chain: *const Bytes,
        count: usize,
        key: Bytes,
        random: *const u8,
        now: u64,
    ) -> c_int;
    fn wifi_tls_exchange(
        session: *mut c_void,
        input: *const u8,
        len: usize,
        output: *mut u8,
        cap: usize,
        written: *mut usize,
        msk: *mut u8,
    ) -> c_int;
}

enum Phase {
    Start,
    Waiting,
    Complete,
    Failed,
}

/// A single, non-cloneable association, including its validated TLS exporter.
pub struct BearSslClient<'a> {
    // BearSSL keeps internal pointers into this allocation. Its capacity
    // must never change after initialization.
    // C may write unspecified padding bytes when copying structs.
    context: Vec<MaybeUninit<u64>>,
    phase: Phase,
    msk: Zeroizing<[u8; 64]>,
    _certs: PhantomData<&'a [u8]>,
}

fn valid_name(name: &str) -> bool {
    name.len() <= 253
        && name.bytes().any(|b| b.is_ascii_alphabetic())
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

const MAX_FLIGHT: usize = 65536;
impl<'a> BearSslClient<'a> {
    pub fn new(config: ClientConfig<'a>) -> Result<Self, TlsError> {
        if !valid_name(config.server_name)
            || !(1..=253_402_300_799).contains(&config.unix_seconds)
            || config.entropy.iter().all(|&b| b == 0)
            || !(1..=MAX_FLIGHT).contains(&config.ca_der.len())
            || !(1..=MAX_FLIGHT).contains(&config.key_der.len())
            || !(1..=8).contains(&config.chain_der.len())
            || config
                .chain_der
                .iter()
                .any(|cert| cert.is_empty() || cert.len() > MAX_FLIGHT)
            || config
                .chain_der
                .iter()
                .map(|cert| cert.len())
                .sum::<usize>()
                > MAX_FLIGHT
        {
            return Err(TlsError);
        }
        let mut name = [0u8; 254];
        name[..config.server_name.len()].copy_from_slice(config.server_name.as_bytes());
        let chain: Vec<Bytes> = config.chain_der.iter().copied().map(Bytes::from).collect();
        // SAFETY: returns sizeof(struct session). C statically checks alignment.
        let words = unsafe { wifi_tls_size() }.div_ceil(8);
        let mut context = Vec::new();
        context.try_reserve_exact(words).map_err(|_| TlsError)?;
        context.resize(words, MaybeUninit::zeroed());
        let mut client = Self {
            context,
            phase: Phase::Start,
            msk: Zeroizing::new([0; 64]),
            _certs: PhantomData,
        };
        // SAFETY: the C initializer copies the NUL-terminated name, key,
        // trust anchor and descriptors. Only the certificate data remains
        // borrowed, and is kept alive by the lifetime of Self.
        let ok = unsafe {
            wifi_tls_init(
                client.context.as_mut_ptr().cast(),
                name.as_ptr(),
                config.ca_der.into(),
                chain.as_ptr(),
                chain.len(),
                config.key_der.into(),
                config.entropy.as_ptr(),
                config.unix_seconds,
            )
        };
        if ok != 1 {
            return Err(TlsError);
        }
        Ok(client)
    }

    fn fail(&mut self) -> TlsError {
        self.phase = Phase::Failed;
        self.context.as_mut_slice().zeroize();
        self.msk.zeroize();
        TlsError
    }
}

impl TlsClient for BearSslClient<'_> {
    fn exchange(&mut self, input: &[u8]) -> Result<Vec<u8>, TlsError> {
        match self.phase {
            Phase::Start if input.is_empty() => (),
            Phase::Waiting if (1..=MAX_FLIGHT).contains(&input.len()) => (),
            _ => return Err(self.fail()),
        }
        let mut output = Vec::new();
        output
            .try_reserve_exact(MAX_FLIGHT)
            .map_err(|_| self.fail())?;
        let mut written = 0;
        // SAFETY: the live context is exclusively borrowed. The C engine
        // bounds each copy by cap and writes exactly 64 bytes on export.
        let status = unsafe {
            wifi_tls_exchange(
                self.context.as_mut_ptr().cast(),
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                MAX_FLIGHT,
                &mut written,
                self.msk.as_mut_ptr(),
            )
        };
        if written > MAX_FLIGHT {
            return Err(self.fail());
        }
        self.phase = match status {
            1 => Phase::Waiting,
            2 => {
                self.context.as_mut_slice().zeroize();
                Phase::Complete
            }
            _ => return Err(self.fail()),
        };
        // SAFETY: wifi_tls_exchange initialized the reported prefix.
        unsafe { output.set_len(written) };
        Ok(output)
    }

    fn export_msk(&self, out: &mut [u8; 64]) -> Result<(), TlsError> {
        if !matches!(self.phase, Phase::Complete) {
            out.zeroize();
            return Err(TlsError);
        }
        out.copy_from_slice(&*self.msk);
        Ok(())
    }
}

impl Drop for BearSslClient<'_> {
    fn drop(&mut self) {
        self.context.as_mut_slice().zeroize();
    }
}
