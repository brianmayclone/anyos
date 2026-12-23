// The old names of file types, and small helpers.
#import <Foundation/Foundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kUTTypeItem, "public.item") NAME(kUTTypeData, "public.data") NAME(kUTTypeText, "public.text") NAME(kUTTypePlainText, "public.plain-text") NAME(kUTTypeUTF8PlainText, "public.utf8-plain-text") NAME(kUTTypeHTML, "public.html") NAME(kUTTypeRTF, "public.rtf") NAME(kUTTypeImage, "public.image") NAME(kUTTypePNG, "public.png") NAME(kUTTypeJPEG, "public.jpeg") NAME(kUTTypeTIFF, "public.tiff") NAME(kUTTypeGIF, "com.compuserve.gif") NAME(kUTTypePDF, "com.adobe.pdf") NAME(kUTTypeURL, "public.url") NAME(kUTTypeFileURL, "public.file-url") NAME(kUTTypeFolder, "public.folder") NAME(kUTTypeDirectory, "public.directory") NAME(kUTTypeBundle, "com.apple.bundle") NAME(kUTTypeApplication, "com.apple.application") NAME(kUTTypeApplicationBundle, "com.apple.application-bundle") NAME(kUTTypePackage, "com.apple.package") NAME(kUTTypeAudio, "public.audio") NAME(kUTTypeMovie, "public.movie") NAME(kUTTypeZipArchive, "public.zip-archive") NAME(kUTTypeArchive, "public.archive")
NAME(kUTTagClassFilenameExtension, "public.filename-extension") NAME(kUTTagClassMIMEType, "public.mime-type") NAME(kUTTagClassOSType, "com.apple.ostype")
NAME(kLSQuarantineTypeKey, "LSQuarantineType") NAME(kLSQuarantineAgentNameKey, "LSQuarantineAgentName") NAME(kLSQuarantineOriginURLKey, "LSQuarantineOriginURL") NAME(kLSQuarantineDataURLKey, "LSQuarantineDataURL") NAME(kLSQuarantineTypeWebDownload, "LSQuarantineTypeWebDownload") NAME(kLSQuarantineTypeOtherDownload, "LSQuarantineTypeOtherDownload")
OSStatus CSBackupSetItemExcluded(CFURLRef u, Boolean y, Boolean by) { return 0; }
Boolean CSBackupIsItemExcluded(CFURLRef u, Boolean *by) { if (by) *by = false; return false; }
Boolean UTTypeEqual(CFStringRef a, CFStringRef b) { return a && b && CFStringCompare(a, b, kCFCompareCaseInsensitive) == kCFCompareEqualTo; }
@interface NSObject (Types)
+ (id)typeWithIdentifier:(NSString *)n; + (id)typeWithFilenameExtension:(NSString *)x; + (id)typeWithMIMEType:(NSString *)m; - (BOOL)conformsToType:(id)t; - (NSString *)identifier; - (NSString *)preferredFilenameExtension; - (NSString *)preferredMIMEType;
@end
static id type(CFStringRef n) { return [NSClassFromString(@"UTType") typeWithIdentifier:(id)n]; }
Boolean UTTypeConformsTo(CFStringRef a, CFStringRef b) { return UTTypeEqual(a, b) || [type(a) conformsToType:type(b)]; }
CFStringRef UTTypeCreatePreferredIdentifierForTag(CFStringRef k, CFStringRef v, CFStringRef above) { Class c = NSClassFromString(@"UTType"); return (CFStringRef)[[(CFEqual(k, kUTTagClassMIMEType) ? [c typeWithMIMEType:(id)v] : [c typeWithFilenameExtension:(id)v]) identifier] copy]; }
CFStringRef UTTypeCopyPreferredTagWithClass(CFStringRef n, CFStringRef k) { return (CFStringRef)[(CFEqual(k, kUTTagClassMIMEType) ? [type(n) preferredMIMEType] : [type(n) preferredFilenameExtension]) copy]; }

// Streams of changes in folders. They never report one: the kernel does not
// tell programs of this kind yet.
#include <dispatch/dispatch.h>
typedef struct { int references; CFArrayRef paths; } Stream;
Stream *FSEventStreamCreate(CFAllocatorRef a, void *f, void *c, CFArrayRef paths, uint64_t since, double latency, uint32_t flags) { Stream *s = calloc(1, sizeof *s); s->references = 1; s->paths = paths ? CFRetain(paths) : NULL; return s; }
void FSEventStreamRetain(Stream *s) { if (s) s->references++; } void FSEventStreamRelease(Stream *s) { if (s && !--s->references) { if (s->paths) CFRelease(s->paths); free(s); } }
void FSEventStreamSetDispatchQueue(Stream *s, dispatch_queue_t q) {} void FSEventStreamScheduleWithRunLoop(Stream *s, CFRunLoopRef l, CFStringRef m) {}
Boolean FSEventStreamStart(Stream *s) { return true; } void FSEventStreamStop(Stream *s) {} void FSEventStreamInvalidate(Stream *s) {}
uint64_t FSEventsGetCurrentEventId(void) { return 1; }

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
void FSEventStreamFlushSync(Stream *s) {} void FSEventStreamFlushAsync(Stream *s) {} OSStatus GetIconRef(SInt16 v, UInt32 c, UInt32 t, void **out) { if (out) *out = NULL; return -2580; } OSStatus ReleaseIconRef(void *i) { return 0; }
OSStatus UCKeyTranslate(const void *l, UInt16 k, UInt16 a, UInt32 m, UInt32 t, UInt32 o, UInt32 *dead, unsigned long room, unsigned long *n, UniChar *out) { if (n) *n = 0; return -50; } // the desktop translates keys
NAME(kUTTagClassNSPboardType, "com.apple.nspboard-type")
