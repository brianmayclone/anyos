// The name in a certificate: a walk through its DER to the last common name of
// the subject.
#include <CoreFoundation/CoreFoundation.h>
typedef struct { const UInt8 *at, *end; } Bytes;
enum { SEQUENCE = 0x30, SET = 0x31, OBJECT = 6, VERSION = 0xa0, UTF8 = 12, PRINTABLE = 19, T61 = 20, IA5 = 22, UNIVERSAL = 28, BMP = 30 };
// Takes the next element off. Returns its kind, or -1 at the end.
static int take(Bytes *b, Bytes *in) {
  if (b->end - b->at < 2) return -1;
  int kind = *b->at++; size_t n = *b->at++;
  if (n & 0x80) { size_t k = n & 0x7f; if (!k || k > 4 || (size_t)(b->end - b->at) < k) return -1; for (n = 0; k--;) n = n << 8 | *b->at++; }
  if ((size_t)(b->end - b->at) < n) return -1;
  in->at = b->at; in->end = b->at += n; return kind;
}
static CFStringRef text(int kind, Bytes b) {
  CFStringEncoding e = kind == UTF8 || kind == PRINTABLE || kind == IA5 ? kCFStringEncodingUTF8 : kind == T61 ? kCFStringEncodingISOLatin1 : kind == BMP ? kCFStringEncodingUTF16BE : kind == UNIVERSAL ? kCFStringEncodingUTF32BE : 0;
  return e ? CFStringCreateWithBytes(NULL, b.at, b.end - b.at, e, false) : NULL;
}
static CFStringRef subject(CFTypeRef c, bool any) {
  if (!c || CFGetTypeID(c) != CFDataGetTypeID()) return NULL;
  Bytes all = {CFDataGetBytePtr(c), CFDataGetBytePtr(c) + CFDataGetLength(c)}, body, b, x;
  if (take(&all, &body) != SEQUENCE || take(&body, &b) != SEQUENCE) return NULL;
  Bytes peek = b; if (take(&peek, &x) == VERSION) b = peek;
  for (int i = 0; i < 4; i++) if (take(&b, &x) < 0) return NULL; // number, algorithm, issuer, times
  Bytes names, set, pair, id, value; if (take(&b, &names) != SEQUENCE) return NULL;
  CFStringRef found = NULL, last = NULL;
  while (take(&names, &set) == SET) while (take(&set, &pair) == SEQUENCE) {
    if (take(&pair, &id) != OBJECT) break; int kind = take(&pair, &value); CFStringRef t = kind < 0 ? NULL : text(kind, value); if (!t) continue;
    CFStringRef *to = id.end - id.at == 3 && !memcmp(id.at, "\x55\x04\x03", 3) ? &found : &last; if (*to) CFRelease(*to); *to = t;
  }
  if (found || !any) { if (last) CFRelease(last); return found; }
  return last;
}
OSStatus SecCertificateCopyCommonName(CFTypeRef c, CFStringRef *out) { if (!out) return -50; *out = subject(c, false); return *out ? 0 : -25257; }
CFStringRef SecCertificateCopyLongDescription(CFAllocatorRef a, CFTypeRef c, CFErrorRef *e) { if (e) *e = NULL; return subject(c, true); }
CFStringRef SecCertificateCopySubjectSummary(CFTypeRef c) { return subject(c, true); }
// The certificates that anyOS trusts are not handed out here. Programs use those they bring.
OSStatus SecTrustCopyAnchorCertificates(CFArrayRef *out) { if (out) *out = NULL; return -25291; }
OSStatus SecTrustSetNetworkFetchAllowed(CFTypeRef t, Boolean y) { return 0; }
