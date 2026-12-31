//! One more authority, for Windows programs only: "Microsoft Root Certificate
//! Authority 2011". Servers that deliver Windows software use certificates of
//! it. Windows brings it, Mozilla's list does not. Nothing else in anyOS
//! trusts it.
//!
//! The certificate is the file that Microsoft publishes at
//! <https://www.microsoft.com/pki/certs/MicRooCerAut2011_2011_03_22.crt>. Its
//! SHA-256 is 847DF6A78497943F27FC72EB93F9A637320A02B561D0A91B09E87A7807ED7C61.
//! The same number is in the audit report for WebTrust that Deloitte signed on
//! 16 July 2025 (appendix A, root 4), and in the list of authorities that
//! Windows loads (authroot.stl).

use core::sync::atomic::{AtomicBool, Ordering};
use pki_types::TrustAnchor;

pub const CERTIFICATE: &[u8] = include_bytes!("microsoft_root_2011.crt");

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// From now on this process checks servers for a Windows program. Only the
/// native helper that WXE starts for such a program calls this. The program
/// has no say in it, and there is no way back.
pub fn serve_windows_program() {
    ACTIVE.store(true, Ordering::Release);
}

/// The authority, if this process works for a Windows program.
pub(crate) fn anchor() -> Option<TrustAnchor<'static>> {
    ACTIVE.load(Ordering::Acquire).then(|| crate::trust::anchor(certificate()))?
}

#[cfg(target_os = "none")]
fn certificate() -> &'static [u8] {
    CERTIFICATE
}

#[cfg(not(target_os = "none"))]
mod test_root {
    extern crate std;
    static OTHER: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();

    /// Nobody but Microsoft can issue certificates of the real authority, so
    /// tests on the development computer put their own in its place. This does
    /// not exist in anyOS.
    pub fn replace_windows_root_for_tests(der: &[u8]) {
        let der: &'static [u8] = alloc::boxed::Box::leak(der.into());
        assert!(OTHER.set(der).is_ok());
    }

    pub(super) fn certificate() -> &'static [u8] {
        OTHER.get().copied().unwrap_or(super::CERTIFICATE)
    }
}
#[cfg(not(target_os = "none"))]
use test_root::certificate;
#[cfg(not(target_os = "none"))]
pub use test_root::replace_windows_root_for_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_published_certificate() {
        let root = crate::authority(CERTIFICATE).unwrap();
        assert_eq!(root.sha256, "847df6a78497943f27fc72eb93f9a637320a02b561d0a91b09e87a7807ed7c61");
        assert_eq!(root.name, "Microsoft Root Certificate Authority 2011");
        // The list of all programs does not have it.
        assert!(!crate::roots().names().contains(&root.name));
        let own = crate::trust::anchor(CERTIFICATE).unwrap();
        assert!(crate::roots().anchors.iter().all(|a| a.subject_public_key_info != own.subject_public_key_info));
    }
}
