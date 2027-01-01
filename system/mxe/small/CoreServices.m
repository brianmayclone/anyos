// Small helpers of the services for files and programs.
#import "CoreServices/dynamictypes.h"
#import <Foundation/Foundation.h>
extern const CFStringRef kUTTagClassFilenameExtension, kUTTagClassMIMEType, kUTTagClassOSType, kUTTagClassNSPboardType; // typenames.m
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kLSQuarantineTypeKey, "LSQuarantineType") NAME(kLSQuarantineAgentNameKey, "LSQuarantineAgentName") NAME(kLSQuarantineOriginURLKey, "LSQuarantineOriginURL") NAME(kLSQuarantineDataURLKey, "LSQuarantineDataURL") NAME(kLSQuarantineTypeWebDownload, "LSQuarantineTypeWebDownload") NAME(kLSQuarantineTypeOtherDownload, "LSQuarantineTypeOtherDownload")
OSStatus CSBackupSetItemExcluded(CFURLRef u, Boolean y, Boolean by) { return 0; }
Boolean CSBackupIsItemExcluded(CFURLRef u, Boolean *by) { if (by) *by = false; return false; }
Boolean UTTypeEqual(CFStringRef a, CFStringRef b) { return a && b && CFStringCompare(a, b, kCFCompareCaseInsensitive) == kCFCompareEqualTo; }
@interface NSObject (Types)
+ (id)typeWithIdentifier:(NSString *)n; + (id)typeWithFilenameExtension:(NSString *)x; + (id)typeWithMIMEType:(NSString *)m; - (BOOL)conformsToType:(id)t; - (NSString *)identifier; - (NSString *)preferredFilenameExtension; - (NSString *)preferredMIMEType;
@end
static id type(CFStringRef n) { return [NSClassFromString(@"UTType") typeWithIdentifier:(id)n]; }
Boolean UTTypeConformsTo(CFStringRef a, CFStringRef b) { return UTTypeEqual(a, b) || [type(a) conformsToType:type(b)]; }
// The names of the clipboard before types had identifiers.
static NSString *clipboard_type(NSString *v) {
  NSDictionary *d = @{@"NSStringPboardType": @"public.utf8-plain-text", @"NSRTFPboardType": @"public.rtf", @"NSTIFFPboardType": @"public.tiff", @"Apple PDF pasteboard type": @"com.adobe.pdf", @"Apple PNG pasteboard type": @"public.png", @"Apple HTML pasteboard type": @"public.html", @"NeXT Rich Text Format v1.0 pasteboard type": @"public.rtf", @"NeXT TIFF v4.0 pasteboard type": @"public.tiff", @"NSURLPboardType": @"public.url"};
  return [d objectForKey:v];
}
CFStringRef UTTypeCreatePreferredIdentifierForTag(CFStringRef k, CFStringRef v, CFStringRef above) {
  if (!k || !v) return NULL; Class c = NSClassFromString(@"UTType");
  NSString *n = CFEqual(k, kUTTagClassMIMEType) ? [[c typeWithMIMEType:(id)v] identifier] : CFEqual(k, kUTTagClassFilenameExtension) ? [[c typeWithFilenameExtension:(id)v] identifier] : CFEqual(k, kUTTagClassNSPboardType) ? clipboard_type((id)v) : nil;
  return (CFStringRef)(n ? [n copy] : dynamic_type((id)k, (id)v));
}
CFStringRef UTTypeCopyPreferredTagWithClass(CFStringRef n, CFStringRef k) {
  if (!n || !k) return NULL; NSString *t = CFEqual(k, kUTTagClassMIMEType) ? [type(n) preferredMIMEType] : CFEqual(k, kUTTagClassFilenameExtension) ? [type(n) preferredFilenameExtension] : nil;
  return (CFStringRef)[(t ? t : dynamic_tag((id)n, (id)k)) copy];
}

// Encodings of the Text Encoding Converter. Its numbers are those of
// CFStringEncoding; variant 2 of Unicode means decomposed characters.
typedef struct { UInt32 from, to; } Converter;
UInt32 CreateTextEncoding(UInt32 base, UInt32 variant, UInt32 format) { return base | variant << 16 | format << 26; }
static UInt32 plain(UInt32 e) { return (e & 0xffff) >= 0x100 && (e & 0xffff) < 0x200 ? e & 0xfc00ffff : e; }
OSStatus TECCreateConverter(Converter **out, UInt32 from, UInt32 to) { if (!CFStringIsEncodingAvailable(plain(from)) || !CFStringIsEncodingAvailable(plain(to))) return -8748; *out = malloc(sizeof **out); **out = (Converter){from, to}; return 0; }
OSStatus TECDisposeConverter(Converter *c) { free(c); return 0; }
OSStatus TECConvertText(Converter *c, const UInt8 *in, unsigned long n, unsigned long *used, UInt8 *out, unsigned long room, unsigned long *made) {
  if (used) *used = 0; if (made) *made = 0; CFStringRef s = CFStringCreateWithBytes(NULL, in, (CFIndex)n, plain(c->from), false); if (!s) return -8749; CFMutableStringRef m = CFStringCreateMutableCopy(NULL, 0, s); CFRelease(s); CFStringNormalize(m, c->to != plain(c->to) && (c->to >> 16 & 0x3ff) == 2 ? kCFStringNormalizationFormD : kCFStringNormalizationFormC);
  CFIndex all = CFStringGetLength(m), size = 0, done = CFStringGetBytes(m, CFRangeMake(0, all), plain(c->to), '?', false, out, (CFIndex)room, &size); CFRelease(m); if (done < all) return -8785; if (used) *used = n; if (made) *made = (unsigned long)size; return 0;
}
// The parts are bits: 1 language, 4 region.
OSStatus LocaleRefGetPartString(void *l, UInt32 parts, unsigned long room, char *out) {
  CFLocaleRef now = CFLocaleCopyCurrent(); CFStringRef a = CFLocaleGetValue(now, kCFLocaleLanguageCode), b = CFLocaleGetValue(now, kCFLocaleCountryCode); NSMutableString *s = [NSMutableString string]; if (parts & 1 && a) [s appendString:(id)a]; if (parts & 4 && b) [s appendFormat:@"%@%@", [s length] ? @"_" : @"", (id)b]; CFRelease(now); return CFStringGetCString((CFStringRef)s, out, (CFIndex)room, kCFStringEncodingUTF8) ? 0 : -50;
}
OSStatus AESendMessage(const void *e, void *reply, SInt32 mode, long timeout) { return -600; } // no such process
CFURLRef LSCopyDefaultApplicationURLForURL(CFURLRef u, UInt32 r, CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, -10814, NULL); return NULL; } CFURLRef LSCopyDefaultApplicationURLForContentType(CFStringRef t, UInt32 r, CFErrorRef *e) { return LSCopyDefaultApplicationURLForURL(NULL, r, e); } // the desktop opens it

// Layouts have the documented format of `UCKeyboardLayout`, see HIToolbox.m. No key is dead.
OSStatus UCKeyTranslate(const void *l, UInt16 k, UInt16 a, UInt32 m, UInt32 t, UInt32 o, UInt32 *dead, unsigned long room, unsigned long *n, UniChar *out) {
  if (n) *n = 0; if (!l || !n || (room && !out)) return -50; const uint8_t *b = l;
#define SHORT(at) (*(const uint16_t *)(b + (at)))
#define LONG(at) (*(const uint32_t *)(b + (at)))
  if (SHORT(0) != 0x1002 || !LONG(8)) return -50; uint32_t type = 12; for (uint32_t i = 0; i < LONG(8); i++) if (t >= LONG(12 + i * 28) && t <= LONG(16 + i * 28)) { type = 12 + i * 28; break; }
  uint32_t mods = LONG(type + 8), chars = LONG(type + 12); m &= 255; uint32_t table = m < LONG(mods + 4) ? b[mods + 8 + m] : SHORT(mods + 2); if (table >= LONG(chars + 4)) return -50;
  UniChar c = k < SHORT(chars + 2) ? SHORT(LONG(chars + 8 + table * 4) + k * 2) : 0xffff; if (dead) *dead = 0;
  if (c >= 0xfffe || (c >= 0x4000 && c < 0xc000)) return 0; if (!room) return -25340; out[0] = c; *n = 1; return 0;
}
NAME(kUTTagClassNSPboardType, "com.apple.nspboard-type")

// The version that programs find out by the oldest way.
OSStatus Gestalt(UInt32 what, SInt32 *out) { NSOperatingSystemVersion v = [[NSProcessInfo processInfo] operatingSystemVersion]; SInt32 r; switch (what) { case 'sysv': r = 0x10F0; break; case 'sys1': r = (SInt32)v.majorVersion; break; case 'sys2': r = (SInt32)v.minorVersion; break; case 'sys3': r = (SInt32)v.patchVersion; break; case 'sysa': r = 10; break; case 'pgsz': r = 4096; break; default: return -5551; } if (out) *out = r; return 0; }
// Order of words, by ICU.
#include <_foundation_unicode/ucol.h>
OSStatus LocaleRefFromLocaleString(const char *n, void **out) { if (!n || !out) return -50; *out = (void *)[[NSString stringWithUTF8String:n] retain]; return 0; }
OSStatus UCCreateCollator(void *l, UInt32 v, UInt32 o, void **out) { UErrorCode e = U_ZERO_ERROR; UCollator *c = ucol_open(l ? [(NSString *)l UTF8String] : NULL, &e); if (U_FAILURE(e)) return -50; if (o & 1 << 16) ucol_setAttribute(c, UCOL_NUMERIC_COLLATION, UCOL_ON, &e); ucol_setStrength(c, o & 4 ? UCOL_SECONDARY : UCOL_TERTIARY); if (!(o & 1 << 9)) ucol_setAttribute(c, UCOL_ALTERNATE_HANDLING, UCOL_NON_IGNORABLE, &e); *out = c; return 0; }
OSStatus UCDisposeCollator(void **c) { if (c && *c) { ucol_close(*c); *c = NULL; } return 0; }
OSStatus UCCompareText(void *c, const UniChar *a, unsigned long n, const UniChar *b, unsigned long m, Boolean *same, SInt32 *order) { if (!c) return -50; int r = ucol_strcoll(c, (const UChar *)a, (int32_t)n, (const UChar *)b, (int32_t)m); if (same) *same = r == 0; if (order) *order = r; return 0; }
// A key is two numbers, the options and the size of everything in bytes, and then
// weights that memcmp can compare. GLib takes it apart by itself.
struct key { unsigned long options, bytes; uint8_t weights[]; };
OSStatus UCGetCollationKey(void *c, const UniChar *t, unsigned long n, unsigned long room, unsigned long *used, UInt32 *out) {
  if (!c) return -50;
  int32_t weights = ucol_getSortKey(c, (const UChar *)t, (int32_t)n, NULL, 0);
  unsigned long words = (sizeof(struct key) + (unsigned long)weights + 3) / 4;
  if (used) *used = words;
  if (words > room || !out) return -25340;
  memset(out, 0, words * 4);
  struct key head = {0, words * 4};
  memcpy(out, &head, sizeof head);
  ucol_getSortKey(c, (const UChar *)t, (int32_t)n, (uint8_t *)out + sizeof head, weights);
  return 0;
}
OSStatus UCCompareCollationKeys(const UInt32 *a, unsigned long n, const UInt32 *b, unsigned long m, Boolean *same, SInt32 *order) {
  const unsigned long head = sizeof(struct key) / 4;
  if (!a || !b || n < head || m < head) return -50;
  int r = memcmp(a + head, b + head, (MIN(n, m) - head) * 4);
  if (!r) r = n < m ? -1 : n > m;
  if (same) *same = !r;
  if (order) *order = r < 0 ? -1 : r > 0;
  return 0;
}
CFDictionaryRef UTTypeCopyDeclaration(CFStringRef t) { return NULL; } OSStatus LSGetExtensionInfo(unsigned long n, const UniChar *t, unsigned long *at) { if (!at) return -50; *at = (unsigned long)-1; for (unsigned long i = n; i-- > 0;) { if (t[i] == '/') break; if (t[i] == '.') { if (i && i + 1 < n) *at = i + 1; break; } } return 0; }
CFArrayRef LSCopyAllHandlersForURLScheme(CFStringRef s) { return NULL; } CFStringRef LSCopyDefaultHandlerForURLScheme(CFStringRef s) { return NULL; } CFArrayRef LSCopyAllRoleHandlersForContentType(CFStringRef t, UInt32 r) { return NULL; }
CFArrayRef LSCopyApplicationURLsForBundleIdentifier(CFStringRef i, CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kCFErrorDomainOSStatus, -10814, NULL); return NULL; }
CFStringRef UTTypeCopyDescription(CFStringRef n) { return (CFStringRef)[[type(n) localizedDescription] copy]; }
NAME(kMDItemFSName, "kMDItemFSName") NAME(kMDItemTextContent, "kMDItemTextContent")

// ---- Opening, comparing names, and the lists of the Finder, which programs find empty.
@interface NSObject (Opening)
+ (id)sharedWorkspace; - (BOOL)openURL:(NSURL *)u; - (BOOL)openURLs:(NSArray *)a withApplicationAtURL:(NSURL *)u options:(NSUInteger)o configuration:(NSDictionary *)d error:(NSError **)e;
@end
typedef struct { CFURLRef app; CFArrayRef items; const void *extra; UInt32 flags; void *x; } LaunchSpec;
OSStatus LSOpenFromURLSpec(const LaunchSpec *s, CFURLRef *out) { if (out) *out = NULL; if (!s) return -50; id w = [NSClassFromString(@"NSWorkspace") sharedWorkspace]; BOOL y = w != nil; if (s->app) return y && [w openURLs:s->items ? (id)s->items : [NSArray array] withApplicationAtURL:(NSURL *)s->app options:0 configuration:[NSDictionary dictionary] error:NULL] ? 0 : -10810; for (NSURL *u in (NSArray *)s->items) y &= [w openURL:u]; return y ? 0 : -10810; }
NAME(kLSSharedFileListFavoriteItems, "com.apple.LSSharedFileList.FavoriteItems") NAME(kLSSharedFileListSessionLoginItems, "com.apple.LSSharedFileList.SessionLoginItems") const CFStringRef kLSSharedFileListItemLast = CFSTR("last"), kLSSharedFileListItemBeforeFirst = CFSTR("first");
// MXE has no shared Finder favorites. Readers still need a valid list and
// an owned, empty snapshot. Login items and changes remain unsupported.
static const CFStringRef favorites = CFSTR("org.anyos.mxe.empty-favorites");
CFTypeRef LSSharedFileListCreate(CFAllocatorRef a, CFStringRef k, CFTypeRef o) {
  if (!k || !CFEqual(k, kLSSharedFileListFavoriteItems)) return NULL;
  return CFRetain(favorites);
}
CFArrayRef LSSharedFileListCopySnapshot(CFTypeRef list, UInt32 *seed) {
  if (list != favorites) return NULL;
  if (seed) *seed = 1;
  return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks);
}
CFTypeRef LSSharedFileListInsertItemURL(CFTypeRef l, CFTypeRef after, CFStringRef n, void *icon, CFURLRef u, CFDictionaryRef s, CFArrayRef c) { return NULL; }
OSStatus LSSharedFileListItemRemove(CFTypeRef l, CFTypeRef i) { return -50; }
OSStatus UCCompareTextDefault(UInt32 options, const UniChar *a, unsigned long n, const UniChar *b, unsigned long m, Boolean *same, SInt32 *order) {
  CFStringRef x = CFStringCreateWithCharacters(NULL, a, (CFIndex)n), y = CFStringCreateWithCharacters(NULL, b, (CFIndex)m); CFStringCompareFlags f = kCFCompareLocalized | kCFCompareNonliteral; if (options & 1) f |= kCFCompareCaseInsensitive; if (options & 2) f |= kCFCompareDiacriticInsensitive; if (options & (1 << 16 | 1 << 17)) f |= kCFCompareNumerically;
  CFComparisonResult r = CFStringCompare(x, y, f); CFRelease(x); CFRelease(y); if (same) *same = r == 0; if (order) *order = (SInt32)r; return 0;
}
OSStatus LSOpenCFURLRef(CFURLRef u, CFURLRef *out) { LaunchSpec s = {.items = u ? (CFArrayRef)[NSArray arrayWithObject:(id)u] : NULL}; return u ? LSOpenFromURLSpec(&s, out) : -50; }
NAME(kMDItemAuthors, "kMDItemAuthors") NAME(kMDItemDescription, "kMDItemDescription") NAME(kMDItemKeywords, "kMDItemKeywords") NAME(kMDItemKind, "kMDItemKind") NAME(kMDItemTitle, "kMDItemTitle")

// Names of the computer, of files and their kinds; programs for files are chosen by the desktop.
CFStringRef CSCopyMachineName(void) { return (CFStringRef)[[[NSProcessInfo processInfo] hostName] copy]; }
OSStatus LSCopyKindStringForTypeInfo(UInt32 t, UInt32 c, CFStringRef x, CFStringRef *out) { if (out) *out = x ? CFStringCreateWithFormat(NULL, NULL, CFSTR("%@ file"), [(NSString *)x uppercaseString]) : CFStringCreateCopy(NULL, CFSTR("Document")); return 0; }
OSStatus LSGetApplicationForInfo(UInt32 t, UInt32 c, CFStringRef x, UInt32 r, void *f, CFURLRef *u) { if (u) *u = NULL; return -10814; }
OSStatus LSRegisterURL(CFURLRef u, Boolean y) { return 0; }
CFTypeRef LSSharedFileListItemCopyProperty(CFTypeRef i, CFStringRef k) { return NULL; }
CFURLRef LSSharedFileListItemCopyResolvedURL(CFTypeRef i, UInt32 f, CFErrorRef *e) { if (e) *e = NULL; return NULL; }
CFArrayRef LSCopyApplicationURLsForURL(CFURLRef u, UInt32 roles) { return NULL; }
OSStatus LSSetDefaultHandlerForURLScheme(CFStringRef s, CFStringRef id) { return -10822; }
OSType UTGetOSTypeFromString(CFStringRef s) { uint8_t c[4] = {0}; CFIndex n = 0; if (!s || CFStringGetLength(s) != 4 || CFStringGetBytes(s, CFRangeMake(0, 4), kCFStringEncodingMacRoman, 0, false, c, 4, &n) != 4) return 0; return (OSType)c[0] << 24 | (OSType)c[1] << 16 | (OSType)c[2] << 8 | c[3]; }
CFStringRef UTCreateStringForOSType(OSType t) { const uint8_t c[4] = {(uint8_t)(t >> 24), (uint8_t)(t >> 16), (uint8_t)(t >> 8), (uint8_t)t}; return CFStringCreateWithBytes(NULL, c, 4, kCFStringEncodingMacRoman, false); }
// Text for a number of the system, as the lists of errors of the documentation name them.
const char *GetMacOSStatusErrorString(OSStatus e) {
  static const struct { OSStatus number; const char *name; } known[] = {{0, "noErr"}, {-34, "dskFulErr"}, {-35, "nsvErr"}, {-36, "ioErr"}, {-37, "bdNamErr"}, {-38, "fnOpnErr"}, {-39, "eofErr"}, {-43, "fnfErr"}, {-47, "fBsyErr"}, {-48, "dupFNErr"},
    {-50, "paramErr"}, {-54, "permErr"}, {-61, "wrPermErr"}, {-108, "memFullErr"}, {-120, "dirNFErr"}, {-128, "userCanceledErr"}, {-600, "procNotFound"}, {-1701, "errAEDescNotFound"}, {-1708, "errAEEventNotHandled"}, {-9870, "eventParameterNotFoundErr"}, {-9874, "eventNotHandledErr"}};
  for (size_t i = 0; i < sizeof known / sizeof *known; i++) if (known[i].number == e) return known[i].name;
  return "";
}
const char *GetMacOSStatusCommentString(OSStatus e) { return ""; }
#define ITEM(k) const CFStringRef k = CFSTR(#k);
ITEM(kMDItemBitsPerSample) ITEM(kMDItemColorSpace) ITEM(kMDItemCreator) ITEM(kMDItemHasAlphaChannel) ITEM(kMDItemHeadline) ITEM(kMDItemLayerNames) ITEM(kMDItemPixelCount) ITEM(kMDItemPixelHeight) ITEM(kMDItemPixelWidth) ITEM(kMDItemProfileName) ITEM(kMDItemResolutionHeightDPI) ITEM(kMDItemResolutionWidthDPI)
OSStatus LSSharedFileListItemResolve(CFTypeRef i, UInt32 f, CFURLRef *u, void *r) { if (u) *u = NULL; return -43; }
// Between the parts of a browser: whether its helpers appear in the list of programs.
OSStatus _LSSetApplicationLaunchServicesServerConnectionStatus(uint64_t flags, bool (^allow)(CFDictionaryRef)) { return 0; } void _CSCheckFixDisable(void) { }
