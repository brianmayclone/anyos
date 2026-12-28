// Whether the certificates of a server can be trusted. The answer comes from the
// check that all programs of anyOS share (docs/certificates.md). What it cannot
// judge is not trusted.
#import <Foundation/Foundation.h>
#include <time.h>

int mxe_check_server(const unsigned char *chain, size_t n, const char *host);
extern const CFStringRef kSecPolicyOid, kSecPolicyAppleSSL;
#define KEY(k, v) const CFStringRef k = CFSTR(v);
KEY(kSecPolicyName, "SecPolicyName") KEY(kSecPolicyAppleX509Basic, "1.2.840.113635.100.1.2")

enum { DATE_EXPIRED = -67818, DATE_EARLY = -67819, REVOKED = -67820, OTHER_NAME = -67602, NOT_TRUSTED = -67843, PARAMETER = -50 };
enum { RESULT_INVALID = 0, RESULT_GOOD = 4, RESULT_REFUSED = 5 };
enum { MOST = 32, DAY = 86400 };

// A policy: what the certificates are for.
static CFTypeRef policy(CFStringRef kind, CFStringRef host) {
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFDictionarySetValue(d, kSecPolicyOid, kind); if (host) CFDictionarySetValue(d, kSecPolicyName, host);
  return d;
}
CFTypeRef SecPolicyCreateSSL(Boolean server, CFStringRef host) { return policy(kSecPolicyAppleSSL, host); }
CFTypeRef SecPolicyCreateBasicX509(void) { return policy(kSecPolicyAppleX509Basic, NULL); }
CFTypeRef SecPolicyCreateRevocation(CFOptionFlags f) { return policy(CFSTR("1.2.840.113635.100.1.21"), NULL); }
CFDictionaryRef SecPolicyCopyProperties(CFTypeRef p) { return p ? CFDictionaryCreateCopy(NULL, p) : NULL; }
CFTypeID SecPolicyGetTypeID(void) { return CFDictionaryGetTypeID(); }

// What is to be judged. "chain" and "code" are there after the check.
#define CERTIFICATES CFSTR("certificates")
#define POLICIES CFSTR("policies")
#define DATE CFSTR("date")
#define CHAIN CFSTR("chain")
#define CODE CFSTR("code")
static CFArrayRef list(CFTypeRef v) {
  if (!v) return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks);
  return CFGetTypeID(v) == CFArrayGetTypeID() ? CFArrayCreateCopy(NULL, v) : CFArrayCreate(NULL, &v, 1, &kCFTypeArrayCallBacks);
}
static void keep(CFTypeRef t, CFStringRef key, CFTypeRef v) { CFDictionarySetValue((CFMutableDictionaryRef)t, key, v); CFRelease(v); }
static void forget(CFTypeRef t) { CFDictionaryRemoveValue((CFMutableDictionaryRef)t, CODE); CFDictionaryRemoveValue((CFMutableDictionaryRef)t, CHAIN); }

OSStatus SecTrustCreateWithCertificates(CFTypeRef c, CFTypeRef p, CFTypeRef *out) {
  if (!c || !out) return PARAMETER;
  CFArrayRef all = list(c); if (!CFArrayGetCount(all)) { CFRelease(all); return PARAMETER; }
  *out = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  keep(*out, CERTIFICATES, all); keep(*out, POLICIES, list(p)); return 0;
}
CFTypeID SecTrustGetTypeID(void) { return CFDictionaryGetTypeID(); }
OSStatus SecTrustSetPolicies(CFTypeRef t, CFTypeRef p) { if (!t || !p) return PARAMETER; @synchronized((id)t) { keep(t, POLICIES, list(p)); forget(t); } return 0; }
OSStatus SecTrustCopyPolicies(CFTypeRef t, CFArrayRef *out) { if (!t || !out) return PARAMETER; *out = CFRetain(CFDictionaryGetValue(t, POLICIES)); return 0; }
OSStatus SecTrustSetVerifyDate(CFTypeRef t, CFDateRef d) { if (!t || !d) return PARAMETER; @synchronized((id)t) { CFDictionarySetValue((CFMutableDictionaryRef)t, DATE, d); forget(t); } return 0; }

// Issuer and subject as they are written, from the structure of a certificate.
typedef struct { const UInt8 *at; size_t n; } Part;
static bool next(Part *in, int *tag, Part *whole, Part *inside) {
  if (in->n < 2) return false;
  size_t head = 2, n = in->at[1]; *tag = in->at[0];
  if (n & 0x80) {
    size_t more = n & 0x7f; if (!more || more > 4 || in->n < 2 + more) return false;
    for (n = 0; head < 2 + more; head++) n = n << 8 | in->at[head];
  }
  if (n > in->n - head) return false;
  *whole = (Part){in->at, head + n}; *inside = (Part){in->at + head, n}; in->at += head + n; in->n -= head + n; return true;
}
static bool names(CFTypeRef c, Part *issuer, Part *subject) {
  Part in = {CFDataGetBytePtr(c), CFDataGetLength(c)}, whole, body; int tag;
  if (!next(&in, &tag, &whole, &body) || !next(&body, &tag, &whole, &in) || !next(&in, &tag, &whole, &body)) return false;
  if (tag == 0xa0 && !next(&in, &tag, &whole, &body)) return false; // version, then the number
  return next(&in, &tag, &whole, &body) && next(&in, &tag, issuer, &body) && next(&in, &tag, &whole, &body) && next(&in, &tag, subject, &body);
}
static bool same(Part a, Part b) { return a.n == b.n && !memcmp(a.at, b.at, a.n); }
// The way from the certificate of the server up, as far as it was given.
static CFArrayRef way(CFArrayRef all) {
  CFMutableArrayRef out = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks); CFTypeRef c = CFArrayGetValueAtIndex(all, 0); Part issuer, subject, i, s;
  while (c && CFArrayGetCount(out) < MOST) {
    CFArrayAppendValue(out, c); if (!names(c, &issuer, &subject) || same(issuer, subject)) break;
    c = NULL; CFRange used = {0, CFArrayGetCount(out)};
    for (CFIndex k = 0; k < CFArrayGetCount(all) && !c; k++) {
      CFTypeRef o = CFArrayGetValueAtIndex(all, k); if (names(o, &i, &s) && same(s, issuer) && !CFArrayContainsValue(out, used, o)) c = o;
    }
  }
  return out;
}

static int judge(CFTypeRef t) {
  CFDateRef day = CFDictionaryGetValue(t, DATE);
  // The check knows only today.
  if (day && fabs(CFDateGetAbsoluteTime(day) - CFAbsoluteTimeGetCurrent()) > DAY) return NOT_TRUSTED;
  CFArrayRef all = CFDictionaryGetValue(t, CERTIFICATES), policies = CFDictionaryGetValue(t, POLICIES); char host[256] = "";
  for (CFIndex i = 0; i < CFArrayGetCount(policies); i++) {
    CFStringRef name = CFDictionaryGetValue(CFArrayGetValueAtIndex(policies, i), kSecPolicyName);
    if (name && !CFStringGetCString(name, host, sizeof host, kCFStringEncodingUTF8)) return OTHER_NAME;
  }
  CFMutableDataRef bytes = CFDataCreateMutable(NULL, 0); CFIndex n = CFArrayGetCount(all);
  for (CFIndex i = 0; i < n && i < MOST; i++) {
    CFDataRef c = CFArrayGetValueAtIndex(all, i); UInt32 size = (UInt32)CFDataGetLength(c);
    CFDataAppendBytes(bytes, (UInt8 *)&size, sizeof size); CFDataAppendBytes(bytes, CFDataGetBytePtr(c), size);
  }
  // Without a name only the chain counts. The name is checked last.
  int code = mxe_check_server(CFDataGetBytePtr(bytes), CFDataGetLength(bytes), host[0] ? host : "name.invalid"); CFRelease(bytes);
  switch (code) {
    case 0: return 0;
    case -16: return DATE_EXPIRED;
    case -17: return DATE_EARLY;
    case -18: return host[0] ? OTHER_NAME : 0;
    case -21: return REVOKED;
    default: return NOT_TRUSTED;
  }
}
static int code(CFTypeRef t) {
  int c;
  @synchronized((id)t) {
    CFNumberRef known = CFDictionaryGetValue(t, CODE);
    if (known) { CFNumberGetValue(known, kCFNumberIntType, &c); return c; }
    c = judge(t); keep(t, CODE, CFNumberCreate(NULL, kCFNumberIntType, &c)); keep(t, CHAIN, way(CFDictionaryGetValue(t, CERTIFICATES)));
  }
  return c;
}
static CFStringRef reason(int c) {
  switch (c) {
    case DATE_EXPIRED: return CFSTR("The certificate has expired.");
    case DATE_EARLY: return CFSTR("The certificate is not valid yet.");
    case OTHER_NAME: return CFSTR("The certificate belongs to another server.");
    case REVOKED: return CFSTR("The certificate was revoked.");
    default: return CFSTR("The certificate is not trusted.");
  }
}
// Go looks at more of the answer than a bool has, so all of it is set.
long SecTrustEvaluateWithError(CFTypeRef t, CFErrorRef *e) {
  int c = t ? code(t) : PARAMETER; if (e) *e = NULL;
  if (c && e) {
    CFTypeRef key = kCFErrorLocalizedDescriptionKey, text = reason(c); CFDictionaryRef about = CFDictionaryCreate(NULL, &key, &text, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, c, about); CFRelease(about);
  }
  return !c;
}
static UInt32 result(CFTypeRef t) { return code(t) ? RESULT_REFUSED : RESULT_GOOD; }
OSStatus SecTrustEvaluate(CFTypeRef t, UInt32 *r) { if (!t || !r) return PARAMETER; *r = result(t); return 0; }
OSStatus SecTrustEvaluateAsync(CFTypeRef t, dispatch_queue_t q, void (^f)(CFTypeRef, UInt32)) {
  if (!t || !f) return PARAMETER; CFRetain(t);
  dispatch_async(q ?: dispatch_get_main_queue(), ^{ f(t, result(t)); CFRelease(t); }); return 0;
}
OSStatus SecTrustEvaluateAsyncWithError(CFTypeRef t, dispatch_queue_t q, void (^f)(CFTypeRef, bool, CFErrorRef)) {
  if (!t || !f) return PARAMETER; CFRetain(t);
  dispatch_async(q ?: dispatch_get_main_queue(), ^{ CFErrorRef e; bool y = SecTrustEvaluateWithError(t, &e); f(t, y, e); if (e) CFRelease(e); CFRelease(t); }); return 0;
}
// What the last check said, without a new one.
OSStatus SecTrustGetTrustResult(CFTypeRef t, UInt32 *r) {
  if (!t || !r) return PARAMETER;
  @synchronized((id)t) { *r = CFDictionaryGetValue(t, CODE) ? result(t) : RESULT_INVALID; } return 0;
}
OSStatus SecTrustGetResult(CFTypeRef t, UInt32 *r, CFArrayRef *chain, void **info) { if (chain) *chain = NULL; if (info) *info = NULL; return SecTrustGetTrustResult(t, r); }
CFArrayRef SecTrustCopyCertificateChain(CFTypeRef t) { if (!t) return NULL; code(t); return CFRetain(CFDictionaryGetValue(t, CHAIN)); }
CFIndex SecTrustGetCertificateCount(CFTypeRef t) { if (!t) return 0; code(t); return CFArrayGetCount(CFDictionaryGetValue(t, CHAIN)); }
CFTypeRef SecTrustGetCertificateAtIndex(CFTypeRef t, CFIndex i) { return i >= 0 && i < SecTrustGetCertificateCount(t) ? CFArrayGetValueAtIndex(CFDictionaryGetValue(t, CHAIN), i) : NULL; }
CFDictionaryRef SecTrustCopyResult(CFTypeRef t) { return NULL; }
// Other authorities than those of anyOS cannot be used here. A program that insists on them must not go on.
OSStatus SecTrustSetAnchorCertificates(CFTypeRef t, CFArrayRef a) { return PARAMETER; }
OSStatus SecTrustSetAnchorCertificatesOnly(CFTypeRef t, Boolean only) { return only ? PARAMETER : 0; }
