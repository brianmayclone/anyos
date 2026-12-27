// Keys, certificates and rights. Passwords are in Security/keychain.m.
#import <Foundation/Foundation.h>
#include <stdlib.h>
#define KEY(k, v) const CFStringRef k = CFSTR(v);
const void *const kSecRandomDefault = NULL;
int SecRandomCopyBytes(const void *r, size_t n, void *to) { arc4random_buf(to, n); return 0; }
CFStringRef SecCopyErrorMessageString(OSStatus s, void *x) { return CFStringCreateWithFormat(NULL, NULL, CFSTR("Security error %d"), (int)s); }
// Rights beyond those of the user are never given, and signatures of running programs are not known here.
OSStatus AuthorizationCreate(const void *r, const void *e, UInt32 f, void **out) { if (out) *out = NULL; return -60005; }
OSStatus AuthorizationCopyRights(void *a, const void *r, const void *e, UInt32 f, void **out) { return -60005; }
OSStatus AuthorizationFree(void *a, UInt32 f) { return 0; }
OSStatus SecStaticCodeCreateWithPath(CFURLRef u, UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return -67062; }

// Certificates stay the bytes they are: programs with their own TLS read them themselves.
KEY(kSecAttrAccessControl, "accc") KEY(kSecAttrIssuer, "issr") KEY(kSecAttrSubject, "subj") KEY(kSecAttrSubjectKeyID, "skid") KEY(kSecAttrPublicKeyHash, "pkhh") KEY(kSecAttrProtocolFTPProxy, "ftpx") KEY(kSecAttrProtocolHTTPProxy, "htpx") KEY(kSecAttrProtocolHTTPSProxy, "htsx") KEY(kSecMatchPolicy, "m_Policy") KEY(kSecMatchSearchList, "m_SearchList") KEY(kSecMatchTrustedOnly, "m_TrustedOnly") KEY(kSecUseAuthenticationUI, "r_AuthUI") KEY(kSecUseAuthenticationUIAllow, "u_AuthUIA") KEY(kSecUseOperationPrompt, "r_OpPrompt")
CFTypeID SecCertificateGetTypeID(void) { return CFDataGetTypeID(); } CFDataRef SecCertificateCopyData(CFTypeRef c) { return c ? CFDataCreateCopy(NULL, c) : NULL; } CFTypeRef SecCertificateCreateWithData(CFAllocatorRef a, CFDataRef d) { return d && CFDataGetLength(d) > 4 && CFDataGetBytePtr(d)[0] == 0x30 ? CFDataCreateCopy(a, d) : NULL; }
CFTypeRef SecPolicyCreateBasicX509(void) { return CFSTR("X509"); } OSStatus SecKeychainOpen(const char *p, CFTypeRef *out) { if (out) *out = NULL; return -25294; } // no such keychain
CFTypeRef SecTaskCreateFromSelf(CFAllocatorRef a) { return CFSTR("self"); } CFTypeRef SecTaskCopyValueForEntitlement(CFTypeRef t, CFStringRef k, CFErrorRef *e) { return NULL; }
CFTypeRef SecAccessControlCreateWithFlags(CFAllocatorRef a, CFTypeRef p, CFOptionFlags f, CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, -50, NULL); return NULL; } // nothing could check them

// The old interface for encrypted connections. No context can be made, which programs
// report as a failed connection. Connections of NSURLSession work.
CFTypeRef SSLCreateContext(CFAllocatorRef a, int side, int kind) { return NULL; }
OSStatus SSLClose(void) { return -909; } OSStatus SSLCopyALPNProtocols(void) { return -909; } OSStatus SSLCopyPeerTrust(void) { return -909; } OSStatus SSLGetNegotiatedCipher(void) { return -909; } OSStatus SSLGetNegotiatedProtocolVersion(void) { return -909; } OSStatus SSLGetSessionState(void) { return -909; } OSStatus SSLHandshake(void) { return -909; } OSStatus SSLRead(void) { return -909; } OSStatus SSLSetALPNProtocols(void) { return -909; } OSStatus SSLSetCertificate(void) { return -909; } OSStatus SSLSetClientSideAuthenticate(void) { return -909; } OSStatus SSLSetConnection(void) { return -909; } OSStatus SSLSetDiffieHellmanParams(void) { return -909; } OSStatus SSLSetEnabledCiphers(void) { return -909; } OSStatus SSLSetIOFuncs(void) { return -909; } OSStatus SSLSetPeerDomainName(void) { return -909; } OSStatus SSLSetProtocolVersionMax(void) { return -909; } OSStatus SSLSetProtocolVersionMin(void) { return -909; } OSStatus SSLSetSessionOption(void) { return -909; } OSStatus SSLWrite(void) { return -909; }
OSStatus SSLGetNumberSupportedCiphers(CFTypeRef c, size_t *n) { if (n) *n = 0; return -909; } OSStatus SSLGetSupportedCiphers(CFTypeRef c, void *l, size_t *n) { if (n) *n = 0; return -909; }
// Nothing here can judge a chain of certificates, so none is trusted.
OSStatus SecTrustEvaluate(CFTypeRef t, UInt32 *r) { if (r) *r = 5; return 0; } CFIndex SecTrustGetCertificateCount(CFTypeRef t) { return 0; } CFTypeRef SecTrustGetCertificateAtIndex(CFTypeRef t, CFIndex i) { return NULL; } OSStatus SecTrustSetAnchorCertificates(CFTypeRef t, CFArrayRef a) { return -50; } OSStatus SecTrustSetAnchorCertificatesOnly(CFTypeRef t, Boolean y) { return -50; }
OSStatus SecTrustSettingsCopyCertificates(UInt32 d, CFArrayRef *out) { if (out) *out = NULL; return -25263; } OSStatus SecTrustSettingsCopyTrustSettings(CFTypeRef c, UInt32 d, CFArrayRef *out) { if (out) *out = NULL; return -25263; } CFDictionaryRef SecPolicyCopyProperties(CFTypeRef p) { return NULL; }
OSStatus SecKeychainCreate(const char *p, UInt32 n, const void *w, Boolean ask, CFTypeRef a, CFTypeRef *out) { if (out) *out = NULL; return -25294; } OSStatus SecKeychainDelete(CFTypeRef k) { return -25294; } OSStatus SecKeychainSetSettings(CFTypeRef k, const void *s) { return -25294; } OSStatus SecPKCS12Import(CFDataRef d, CFDictionaryRef o, CFArrayRef *out) { if (out) *out = NULL; return -26275; }
OSStatus SecRequirementCreateWithString(CFStringRef s, UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return -67062; } OSStatus SecStaticCodeCheckValidityWithErrors(CFTypeRef c, UInt32 f, CFTypeRef r, CFErrorRef *e) { if (e) *e = NULL; return -67062; }
KEY(kSecImportExportKeychain, "keychain") KEY(kSecImportExportPassphrase, "passphrase") KEY(kSecImportItemCertChain, "chain") KEY(kSecImportItemIdentity, "identity") KEY(kSecPolicyAppleSSL, "1.2.840.113635.100.1.3") KEY(kSecPolicyClient, "SecPolicyClient") KEY(kSecPolicyOid, "SecPolicyOid")
const CFStringRef kSecImportToMemoryOnly = CFSTR("memory");
// Certificates are not checked here yet, so none is trusted.
CFTypeRef SecPolicyCreateSSL(Boolean server, CFStringRef host) { return CFSTR("SSL"); } CFTypeRef SecPolicyCreateRevocation(CFOptionFlags f) { return CFSTR("revocation"); } OSStatus SecTrustCreateWithCertificates(CFTypeRef c, CFTypeRef p, CFTypeRef *out) { if (!c || !out) return -50; *out = CFArrayCreate(NULL, &c, 1, &kCFTypeArrayCallBacks); return 0; }
bool SecTrustEvaluateWithError(CFTypeRef t, CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, -67843, NULL); return false; } OSStatus SecTrustSetOCSPResponse(CFTypeRef t, CFTypeRef d) { return 0; }
// What the last check said: the user may decide (5), as above.
OSStatus SecTrustGetTrustResult(CFTypeRef t, UInt32 *r) { if (r) *r = 5; return 0; }
OSStatus SecTrustGetResult(CFTypeRef t, UInt32 *r, CFArrayRef *chain, void **info) { if (r) *r = 5; if (chain) *chain = NULL; if (info) *info = NULL; return 0; }
CFDictionaryRef SecTrustCopyResult(CFTypeRef t) { return NULL; }
OSStatus SecTrustSetOptions(CFTypeRef t, UInt32 o) { return 0; }
OSStatus SecIdentityCopyCertificate(CFTypeRef i, CFTypeRef *out) { if (out) *out = NULL; return i ? -25300 : -50; }
OSStatus SSLGetBufferedReadSize(CFTypeRef c, size_t *n) { if (n) *n = 0; return -909; } OSStatus SSLSetPeerID(CFTypeRef c, const void *id, size_t n) { return -909; }
CFTypeRef SecIdentityCreate(CFAllocatorRef a, CFTypeRef c, CFTypeRef key) { return NULL; }
// Older programs look for a policy. There is the common one for certificates.
OSStatus SecPolicySearchCreate(int kind, const void *oid, const void *value, CFTypeRef *out) {
  if (!out) return -50;
  CFTypeRef one = SecPolicyCreateBasicX509(); CFMutableArrayRef all = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  CFArrayAppendValue(all, one); CFRelease(one); *out = all; return 0;
}
OSStatus SecPolicySearchCopyNext(CFTypeRef search, CFTypeRef *out) {
  if (!search || !out) return -50;
  CFMutableArrayRef all = (CFMutableArrayRef)search; *out = NULL; if (!CFArrayGetCount(all)) return -25241; // no more policies
  *out = CFRetain(CFArrayGetValueAtIndex(all, 0)); CFArrayRemoveValueAtIndex(all, 0); return 0;
}
// Flags of the signature as `csops` gives them.
uint32_t SecTaskGetCodeSignStatus(CFTypeRef task) { return 0; }
// A set of keys never changes behind the program's back here.
OSStatus SecKeychainAddCallback(void *f, UInt32 events, void *x) { return f ? 0 : -50; } OSStatus SecKeychainRemoveCallback(void *f) { return 0; }
CFStringRef SecTaskCopySigningIdentifier(CFTypeRef t, CFErrorRef *e) { if (e) *e = NULL; return NULL; }
