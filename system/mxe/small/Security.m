// Passwords of a program. They are kept in memory until the program ends:
// anyOS has no store yet that would protect them on the disk, and a file
// that everybody can read would be worse than asking again.
#import <Foundation/Foundation.h>
#include <stdlib.h>
#define KEY(k, v) const CFStringRef k = CFSTR(v);
KEY(kSecClass, "class") KEY(kSecClassGenericPassword, "genp") KEY(kSecClassInternetPassword, "inet") KEY(kSecClassKey, "keys") KEY(kSecClassCertificate, "cert") KEY(kSecClassIdentity, "idnt") KEY(kSecAttrAccount, "acct") KEY(kSecAttrService, "svce") KEY(kSecAttrServer, "srvr") KEY(kSecAttrLabel, "labl") KEY(kSecAttrComment, "icmt") KEY(kSecAttrDescription, "desc") KEY(kSecAttrGeneric, "gena") KEY(kSecAttrAccessGroup, "agrp") KEY(kSecAttrAccessible, "pdmn") KEY(kSecAttrSynchronizable, "sync") KEY(kSecAttrCreationDate, "cdat") KEY(kSecAttrModificationDate, "mdat") KEY(kSecAttrPort, "port") KEY(kSecAttrProtocol, "ptcl") KEY(kSecAttrPath, "path")
KEY(kSecAttrAccessibleWhenUnlocked, "ak") KEY(kSecAttrAccessibleAfterFirstUnlock, "ck") KEY(kSecAttrAccessibleWhenUnlockedThisDeviceOnly, "aku") KEY(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, "cku") KEY(kSecValueData, "v_Data") KEY(kSecValueRef, "v_Ref") KEY(kSecReturnData, "r_Data") KEY(kSecReturnAttributes, "r_Attributes") KEY(kSecReturnRef, "r_Ref") KEY(kSecReturnPersistentRef, "r_PersistentRef") KEY(kSecMatchLimit, "m_Limit") KEY(kSecMatchLimitOne, "m_LimitOne") KEY(kSecMatchLimitAll, "m_LimitAll") KEY(kSecMatchCaseInsensitive, "m_CaseInsensitive") KEY(kSecUseDataProtectionKeychain, "nleg")
enum { MISSING = -25300, THERE = -25299, WRONG = -50 };
static NSMutableArray *items(void) { static NSMutableArray *a; static dispatch_once_t once; dispatch_once(&once, ^{ a = [[NSMutableArray alloc] init]; }); return a; }
static BOOL wish(NSString *k) { return [k hasPrefix:@"r_"] || [k hasPrefix:@"m_"] || [k isEqual:@"nleg"] || [k isEqual:@"v_Data"]; }
static NSArray *found(NSDictionary *q) { NSMutableArray *a = [NSMutableArray array]; for (NSDictionary *d in items()) { BOOL same = YES; for (NSString *k in q) if (!wish(k) && ![[d objectForKey:k] isEqual:[q objectForKey:k]]) { same = NO; break; } if (same) [a addObject:d]; } return a; }
static NSDictionary *place(NSDictionary *d) { NSMutableDictionary *p = [NSMutableDictionary dictionary]; for (NSString *k in [NSArray arrayWithObjects:@"class", @"acct", @"svce", @"srvr", @"port", @"path", nil]) if ([d objectForKey:k]) [p setObject:[d objectForKey:k] forKey:k]; return p; }
static id answer(NSDictionary *d, NSDictionary *q) { BOOL data = [[q objectForKey:@"r_Data"] boolValue], all = [[q objectForKey:@"r_Attributes"] boolValue]; if (all) { NSMutableDictionary *m = [NSMutableDictionary dictionaryWithDictionary:d]; if (!data) [m removeObjectForKey:@"v_Data"]; return m; } return data ? [d objectForKey:@"v_Data"] : nil; }
OSStatus SecItemAdd(CFDictionaryRef q, CFTypeRef *out) { NSDictionary *d = (id)q; if (![d objectForKey:@"class"]) return WRONG; @synchronized(items()) { if ([found(place(d)) count]) return THERE; NSMutableDictionary *m = [NSMutableDictionary dictionary]; for (NSString *k in d) if (!wish(k) || [k isEqual:@"v_Data"]) [m setObject:[d objectForKey:k] forKey:k]; [items() addObject:m]; if (out) *out = [answer(m, d) retain]; } return 0; }
OSStatus SecItemCopyMatching(CFDictionaryRef q, CFTypeRef *out) { NSDictionary *d = (id)q; if (out) *out = NULL; @synchronized(items()) { NSArray *a = found(d); if (![a count]) return MISSING; if (!out) return 0; id limit = [d objectForKey:@"m_Limit"]; if ([limit isEqual:@"m_LimitAll"] || ([limit isKindOfClass:[NSNumber class]] && [limit integerValue] > 1)) { NSMutableArray *all = [NSMutableArray array]; for (NSDictionary *i in a) { id v = answer(i, d); if (v) [all addObject:v]; } *out = [all retain]; } else *out = [answer([a objectAtIndex:0], d) retain]; } return 0; }
OSStatus SecItemUpdate(CFDictionaryRef q, CFDictionaryRef n) { @synchronized(items()) { NSArray *a = found((id)q); for (NSMutableDictionary *d in a) [d addEntriesFromDictionary:(id)n]; return [a count] ? 0 : MISSING; } }
OSStatus SecItemDelete(CFDictionaryRef q) { @synchronized(items()) { NSArray *a = found((id)q); for (id d in a) [items() removeObjectIdenticalTo:d]; return [a count] ? 0 : MISSING; } }
const void *const kSecRandomDefault = NULL;
int SecRandomCopyBytes(const void *r, size_t n, void *to) { arc4random_buf(to, n); return 0; }
CFStringRef SecCopyErrorMessageString(OSStatus s, void *x) { return CFStringCreateWithFormat(NULL, NULL, CFSTR("Security error %d"), (int)s); }
// Rights beyond those of the user are never given, and signatures of running programs are not known here.
OSStatus AuthorizationCreate(const void *r, const void *e, UInt32 f, void **out) { if (out) *out = NULL; return -60005; }
OSStatus AuthorizationCopyRights(void *a, const void *r, const void *e, UInt32 f, void **out) { return -60005; }
OSStatus AuthorizationFree(void *a, UInt32 f) { return 0; }
OSStatus SecCodeCopySelf(UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return -67062; }
OSStatus SecStaticCodeCreateWithPath(CFURLRef u, UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return -67062; }

// Certificates stay the bytes they are: programs with their own TLS read them themselves.
KEY(kSecAttrAccessControl, "accc") KEY(kSecAttrIssuer, "issr") KEY(kSecAttrSubject, "subj") KEY(kSecAttrSubjectKeyID, "skid") KEY(kSecAttrPublicKeyHash, "pkhh") KEY(kSecAttrProtocolFTPProxy, "ftpx") KEY(kSecAttrProtocolHTTPProxy, "htpx") KEY(kSecAttrProtocolHTTPSProxy, "htsx") KEY(kSecMatchPolicy, "m_Policy") KEY(kSecMatchSearchList, "m_SearchList") KEY(kSecMatchTrustedOnly, "m_TrustedOnly") KEY(kSecUseAuthenticationUI, "r_AuthUI") KEY(kSecUseAuthenticationUIAllow, "u_AuthUIA") KEY(kSecUseOperationPrompt, "r_OpPrompt")
CFTypeID SecCertificateGetTypeID(void) { return CFDataGetTypeID(); } CFDataRef SecCertificateCopyData(CFTypeRef c) { return c ? CFDataCreateCopy(NULL, c) : NULL; } CFTypeRef SecCertificateCreateWithData(CFAllocatorRef a, CFDataRef d) { return d && CFDataGetLength(d) > 4 && CFDataGetBytePtr(d)[0] == 0x30 ? CFDataCreateCopy(a, d) : NULL; }
CFTypeRef SecPolicyCreateBasicX509(void) { return CFSTR("X509"); } OSStatus SecKeychainOpen(const char *p, CFTypeRef *out) { if (out) *out = NULL; return -25294; } // no such keychain
CFTypeRef SecTaskCreateFromSelf(CFAllocatorRef a) { return CFSTR("self"); } CFTypeRef SecTaskCopyValueForEntitlement(CFTypeRef t, CFStringRef k, CFErrorRef *e) { return NULL; }
CFTypeRef SecAccessControlCreateWithFlags(CFAllocatorRef a, CFTypeRef p, CFOptionFlags f, CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, -50, NULL); return NULL; } // nothing could check them
