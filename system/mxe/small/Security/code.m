// Signatures of programs. anyOS does not check those of Apple: no program counts
// as signed.
#include <CoreFoundation/CoreFoundation.h>
enum { UNSIGNED = -67062 };
const CFStringRef kSecCodeInfoCertificates = CFSTR("certificates");
const CFStringRef kSecCodeInfoFlags = CFSTR("flags");
const CFStringRef kSecCodeInfoStatus = CFSTR("status");
const CFStringRef kSecCodeInfoUnique = CFSTR("unique");
const CFStringRef kSecGuestAttributeAudit = CFSTR("audit");

OSStatus SecCodeCopyGuestWithAttributes(CFTypeRef host, CFDictionaryRef d, UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return UNSIGNED; }
OSStatus SecCodeCopySigningInformation(CFTypeRef c, UInt32 f, CFDictionaryRef *out) { if (out) *out = NULL; return UNSIGNED; }
OSStatus SecCodeCheckValidity(CFTypeRef c, UInt32 f, CFTypeRef r) { return UNSIGNED; }
OSStatus SecStaticCodeCheckValidity(CFTypeRef c, UInt32 f, CFTypeRef r) { return UNSIGNED; }
