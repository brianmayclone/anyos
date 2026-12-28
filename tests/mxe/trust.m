// Whether servers are trusted: trust [HOST CERTIFICATE...] with files in DER.
#import <Foundation/Foundation.h>
#include <stdio.h>
extern CFTypeRef SecCertificateCreateWithData(CFAllocatorRef, CFDataRef), SecPolicyCreateSSL(Boolean, CFStringRef), SecPolicyCreateBasicX509(void), SecTrustGetCertificateAtIndex(CFTypeRef, CFIndex);
extern OSStatus SecTrustCreateWithCertificates(CFTypeRef, CFTypeRef, CFTypeRef *), SecTrustSetVerifyDate(CFTypeRef, CFDateRef), SecTrustEvaluate(CFTypeRef, UInt32 *), SecTrustGetTrustResult(CFTypeRef, UInt32 *), SecTrustSetPolicies(CFTypeRef, CFTypeRef), SecTrustSetAnchorCertificatesOnly(CFTypeRef, Boolean);
extern long SecTrustEvaluateWithError(CFTypeRef, CFErrorRef *); extern CFArrayRef SecTrustCopyCertificateChain(CFTypeRef); extern CFIndex SecTrustGetCertificateCount(CFTypeRef);
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
// Go looks at 32 bits of the answer.
static long judge(CFTypeRef t) { CFErrorRef e = NULL; long y = SecTrustEvaluateWithError(t, &e); CHECK(y == !e); return e ? [CFBridgingRelease(e) code] : 0; }
static CFTypeRef trust(NSArray *c, NSString *host) {
  CFTypeRef p = host ? SecPolicyCreateSSL(true, (__bridge CFStringRef)host) : SecPolicyCreateBasicX509(), t = NULL;
  CHECK(!SecTrustCreateWithCertificates((__bridge CFTypeRef)c, p, &t) && t); CFRelease(p); return t;
}
int main(int argc, char **argv) {
  @autoreleasepool {
    CFTypeRef t = NULL; UInt32 r = 9;
    CHECK(SecTrustCreateWithCertificates(NULL, NULL, &t) && !t);
    // Bytes that only look like a certificate.
    id damaged = CFBridgingRelease(SecCertificateCreateWithData(NULL, (__bridge CFDataRef)[NSData dataWithBytes:"\x30\x03\x02\x01\x01" length:5]));
    t = trust(@[damaged], @"example.org"); CHECK(!SecTrustGetTrustResult(t, &r) && !r); CHECK(judge(t) == -67843); CHECK(!SecTrustEvaluate(t, &r) && r == 5);
    CHECK(SecTrustGetCertificateCount(t) == 1); CHECK(SecTrustSetAnchorCertificatesOnly(t, true)); CFRelease(t);
    if (argc > 2) {
      NSString *host = @(argv[1]); NSMutableArray *all = [NSMutableArray array];
      for (int i = 2; i < argc; i++) [all addObject:CFBridgingRelease(SecCertificateCreateWithData(NULL, (__bridge CFDataRef)[NSData dataWithContentsOfFile:@(argv[i])]))];
      t = trust(all, host); CHECK(judge(t) == 0); CHECK(!SecTrustEvaluate(t, &r) && r == 4); CHECK(!SecTrustGetTrustResult(t, &r) && r == 4);
      NSArray *chain = CFBridgingRelease(SecTrustCopyCertificateChain(t)); CHECK(chain.count >= 2 && [chain[0] isEqual:all[0]]);
      SecTrustSetVerifyDate(t, (__bridge CFDateRef)NSDate.date); CHECK(judge(t) == 0);
      SecTrustSetVerifyDate(t, (__bridge CFDateRef)[NSDate dateWithTimeIntervalSinceNow:-900 * 86400.]); CHECK(judge(t)); CFRelease(t);
      // The others may come in any order, but the one of the server is first.
      NSMutableArray *turned = [NSMutableArray arrayWithObject:all[0]]; for (NSUInteger i = all.count; i-- > 1;) [turned addObject:all[i]];
      t = trust(turned, host); CHECK(judge(t) == 0); CHECK([CFBridgingRelease(SecTrustCopyCertificateChain(t)) isEqual:chain]); CFRelease(t);
      t = trust(all, @"other.example.org"); CHECK(judge(t) == -67602); CFTypeRef p = SecPolicyCreateBasicX509(); SecTrustSetPolicies(t, p); CFRelease(p); CHECK(judge(t) == 0); CFRelease(t);
      NSMutableData *changed = [all[0] mutableCopy]; ((char *)changed.mutableBytes)[changed.length - 9] ^= 1;
      t = trust(@[changed, all[1]], host); CHECK(judge(t) == -67843); CFRelease(t);
      t = trust(@[all[0]], host); CHECK(judge(t)); CFRelease(t); // without the ones between
    }
  }
  printf("trust: %d checks, %d failures\n", checks, failures); return failures != 0;
}
