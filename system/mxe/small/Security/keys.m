// Keys and identities of the system. anyOS keeps none for programs, so there is
// nothing to sign with; certificates are only their bytes.
#include <CoreFoundation/CoreFoundation.h>
enum { NO_ITEM = -25300 };
const CFStringRef kSecKeyAlgorithmECDSASignatureDigestX962SHA1 = CFSTR("algid:sign:ECDSA:digest-X962:SHA1");
const CFStringRef kSecKeyAlgorithmECDSASignatureDigestX962SHA256 = CFSTR("algid:sign:ECDSA:digest-X962:SHA256");
const CFStringRef kSecKeyAlgorithmECDSASignatureDigestX962SHA384 = CFSTR("algid:sign:ECDSA:digest-X962:SHA384");
const CFStringRef kSecKeyAlgorithmECDSASignatureDigestX962SHA512 = CFSTR("algid:sign:ECDSA:digest-X962:SHA512");
const CFStringRef kSecKeyAlgorithmRSASignatureRaw = CFSTR("algid:sign:RSA:raw");
const CFStringRef kSecKeyAlgorithmRSASignatureDigestPKCS1v15Raw = CFSTR("algid:sign:RSA:digest-PKCS1v15");
const CFStringRef kSecKeyAlgorithmRSASignatureDigestPKCS1v15SHA1 = CFSTR("algid:sign:RSA:digest-PKCS1v15:SHA1");
const CFStringRef kSecKeyAlgorithmRSASignatureDigestPKCS1v15SHA256 = CFSTR("algid:sign:RSA:digest-PKCS1v15:SHA256");
const CFStringRef kSecKeyAlgorithmRSASignatureDigestPKCS1v15SHA384 = CFSTR("algid:sign:RSA:digest-PKCS1v15:SHA384");
const CFStringRef kSecKeyAlgorithmRSASignatureDigestPKCS1v15SHA512 = CFSTR("algid:sign:RSA:digest-PKCS1v15:SHA512");
const CFStringRef kSecAttrKeyType = CFSTR("type");
const CFStringRef kSecAttrKeySizeInBits = CFSTR("bsiz");
const CFStringRef kSecAttrKeyTypeRSA = CFSTR("42");
const CFStringRef kSecAttrKeyTypeECSECPrimeRandom = CFSTR("73");
const CFStringRef kSecDigestTypeAttribute = CFSTR("kSecDigestTypeAttribute");
const CFStringRef kSecDigestLengthAttribute = CFSTR("kSecDigestLengthAttribute");
const CFStringRef kSecDigestSHA2 = CFSTR("SHA2");

OSStatus SecIdentityCreateWithCertificate(CFTypeRef chains, CFTypeRef c, CFTypeRef *out) { if (out) *out = NULL; return c && out ? NO_ITEM : -50; }
CFTypeRef SecTrustCopyPublicKey(CFTypeRef t) { return NULL; }
// Keys and certificates of files cannot be taken into the keychain yet.
OSStatus SecItemImport(CFDataRef d, CFStringRef name, uint32_t *format, uint32_t *type, uint32_t flags, const void *how, CFTypeRef chain, CFArrayRef *out) { if (out) *out = NULL; return d ? -4 : -50; }
OSStatus SecIdentityCopyPrivateKey(CFTypeRef i, CFTypeRef *out) { if (out) *out = NULL; return NO_ITEM; }
CFTypeRef SecIdentityCopyPreferred(CFStringRef n, CFArrayRef use, CFArrayRef issuers) { return NULL; }
CFDictionaryRef SecKeyCopyAttributes(CFTypeRef k) { return NULL; }
CFTypeRef SecCertificateCopyPublicKey(CFTypeRef c) { return NULL; }
static CFTypeRef refuse(CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, NO_ITEM, NULL); return NULL; }
CFDataRef SecKeyCopyExternalRepresentation(CFTypeRef k, CFErrorRef *e) { return refuse(e); }
CFDataRef SecKeyCreateSignature(CFTypeRef k, CFStringRef how, CFDataRef d, CFErrorRef *e) { return refuse(e); }
// There are no keys yet, so no signature is ever taken for right.
const CFStringRef kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA256 = CFSTR("algid:sign:RSA:message-PKCS1v15:SHA256");
const CFStringRef kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA512 = CFSTR("algid:sign:RSA:message-PKCS1v15:SHA512");
Boolean SecKeyVerifySignature(CFTypeRef k, CFStringRef how, CFDataRef data, CFDataRef signature, CFErrorRef *e) { refuse(e); return false; }
// Keys that the system makes and keeps, such as in the chip of a Mac.
CFTypeRef SecKeyCreateRandomKey(CFDictionaryRef d, CFErrorRef *e) { return refuse(e); }
CFTypeRef SecKeyCopyPublicKey(CFTypeRef k) { return NULL; }
CFDataRef SecKeyCreateEncryptedData(CFTypeRef k, CFStringRef how, CFDataRef d, CFErrorRef *e) { return refuse(e); }
CFDataRef SecKeyCreateDecryptedData(CFTypeRef k, CFStringRef how, CFDataRef d, CFErrorRef *e) { return refuse(e); }
Boolean SecKeyIsAlgorithmSupported(CFTypeRef k, long use, CFStringRef how) { return false; }
CFTypeID SecKeyGetTypeID(void) { return CFDataGetTypeID(); }
OSStatus SecItemExport(CFTypeRef i, uint32_t format, uint32_t flags, const void *how, CFDataRef *out) { if (out) *out = NULL; return -4; }
