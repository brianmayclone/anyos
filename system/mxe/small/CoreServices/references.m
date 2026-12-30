// Files by the older references. CoreFoundation keeps the paths behind them.
#import <Foundation/Foundation.h>
#include <sys/stat.h>
typedef struct { UInt8 bytes[80]; } FSRef;
extern bool _MXEReferenceSet(FSRef *, NSString *);
extern NSString *_MXEReferencePath(const FSRef *);
#define set _MXEReferenceSet
#define get _MXEReferencePath
enum { NOT_FOUND = -43, BAD_NAME = -37 };
OSStatus FSPathMakeRef(const UInt8 *path, FSRef *r, Boolean *folder) {
  struct stat s; if (!path || stat((const char *)path, &s)) return NOT_FOUND;
  if (folder) *folder = S_ISDIR(s.st_mode); return set(r, [[[NSFileManager defaultManager] stringWithFileSystemRepresentation:(const char *)path length:strlen((const char *)path)] stringByStandardizingPath]) ? 0 : NOT_FOUND;
}
OSStatus FSRefMakePath(const FSRef *r, UInt8 *out, UInt32 room) { NSString *p = get(r); if (!p) return NOT_FOUND; return [p getFileSystemRepresentation:(char *)out maxLength:room] ? 0 : BAD_NAME; }
OSErr FSCompareFSRefs(const FSRef *a, const FSRef *b) { NSString *p = get(a), *q = get(b); return p && q ? ([p isEqual:q] ? 0 : -1420) : NOT_FOUND; }
OSErr FSFindFolder(SInt16 volume, UInt32 kind, Boolean make, FSRef *out) {
  // The root of the user domain is the existing home, even with kCreateFolder.
  // Other domains must not resolve to the current user's home.
  if (kind == 'dtop') {
    const SInt16 userDomain = -32763;
    if (volume != userDomain) return NOT_FOUND;
    NSString *home = [NSHomeDirectory() stringByStandardizingPath];
    BOOL folder = NO;
    if (![home isAbsolutePath] || [home isEqual:@"/"] ||
        ![[NSFileManager defaultManager] fileExistsAtPath:home isDirectory:&folder] || !folder) return NOT_FOUND;
    return set(out, home) ? 0 : NOT_FOUND;
  }
  static const struct { UInt32 kind; NSSearchPathDirectory place; } known[] = {{'desk', NSDesktopDirectory}, {'docs', NSDocumentDirectory}, {'down', NSDownloadsDirectory}, {'dlib', NSLibraryDirectory}, {'asup', NSApplicationSupportDirectory},
      {'cach', NSCachesDirectory}, {'apps', NSApplicationDirectory}, {0xb5646f63, NSMusicDirectory}, {'pdoc', NSPicturesDirectory}, {'mdoc', NSMoviesDirectory}, {'trsh', NSTrashDirectory}};
  NSString *p = nil; if (kind == 'temp') p = NSTemporaryDirectory(); else if (kind == 'cusr') p = NSHomeDirectory(); else if (kind == 'pref') p = [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Preferences"];
  for (size_t i = 0; !p && i < sizeof known / sizeof *known; i++) if (known[i].kind == kind) p = [NSSearchPathForDirectoriesInDomains(known[i].place, NSUserDomainMask, YES) firstObject];
  if (!p) return NOT_FOUND;
  if (make) [[NSFileManager defaultManager] createDirectoryAtPath:p withIntermediateDirectories:YES attributes:nil error:NULL];
  return [[NSFileManager defaultManager] fileExistsAtPath:p] && set(out, [p stringByStandardizingPath]) ? 0 : NOT_FOUND;
}
const CFStringRef kLSItemDisplayName = CFSTR("LSItemDisplayName"), kMDItemWhereFroms = CFSTR("kMDItemWhereFroms");
OSStatus LSCopyItemAttribute(const FSRef *r, UInt32 roles, CFStringRef k, CFTypeRef *out) {
  if (!out) return -50; *out = NULL; NSString *p = get(r); if (!p) return NOT_FOUND;
  if (!k || !CFEqual(k, kLSItemDisplayName)) return -10813; // no such attribute
  *out = [[[NSFileManager defaultManager] displayNameAtPath:p] retain]; return 0;
}
extern OSStatus LSOpenCFURLRef(CFURLRef, CFURLRef *);
OSStatus LSOpenFromRefSpec(const struct { const FSRef *app; UInt32 count; const FSRef *files; } *s, FSRef *out) {
  if (!s) return -50; OSStatus r = 0;
  for (UInt32 i = 0; !r && i < (s->count ? s->count : 1); i++) { NSString *p = get(s->count ? &s->files[i] : s->app); r = p ? LSOpenCFURLRef((CFURLRef)[NSURL fileURLWithPath:p], NULL) : NOT_FOUND; }
  return r;
}
OSStatus LSSetDefaultRoleHandlerForContentType(CFStringRef type, UInt32 roles, CFStringRef program) { return -10822; } // the settings of anyOS decide
OSStatus LSCopyApplicationForMIMEType(CFStringRef type, UInt32 roles, CFURLRef *out) { if (out) *out = NULL; return -10814; }
CFTypeRef MDItemCreate(CFAllocatorRef a, CFStringRef path) { return NULL; } // there is no index of files

// Search the application bundles known to Foundation. There is no system-wide
// Launch Services database. A match by identifier outranks creator and name.
static BOOL sameText(NSString *wanted, id candidate) {
  return [wanted length] && [candidate isKindOfClass:[NSString class]] && [wanted caseInsensitiveCompare:candidate] == NSOrderedSame;
}
OSStatus LSFindApplicationForInfo(UInt32 creator, CFStringRef identifier, CFStringRef name, FSRef *out, CFURLRef *url) {
  if (url) *url = NULL;
  if (out) *out = (FSRef){0};
  @autoreleasepool {
    const UniChar code[] = {creator >> 24, (creator >> 16) & 255, (creator >> 8) & 255, creator & 255};
    NSString *signature = creator ? [NSString stringWithCharacters:code length:4] : nil;
    NSBundle *best = nil;
    NSString *version = nil;
    int rank = 0;
    for (NSBundle *b in [NSBundle allBundles]) {
      NSString *path = [b bundlePath];
      if (!sameText(@"app", [path pathExtension])) continue;
      id kind = [b objectForInfoDictionaryKey:@"CFBundlePackageType"];
      if (kind && ![kind isEqual:@"APPL"]) continue;
      int match = sameText((NSString *)identifier, [b bundleIdentifier]) ? 3 :
                  sameText(signature, [b objectForInfoDictionaryKey:@"CFBundleSignature"]) ? 2 :
                  sameText((NSString *)name, [path lastPathComponent]) ? 1 : 0;
      if (!match || match < rank) continue;
      BOOL directory = NO;
      if (![[NSFileManager defaultManager] fileExistsAtPath:path isDirectory:&directory] || !directory) continue;
      NSString *v = [b objectForInfoDictionaryKey:@"CFBundleVersion"];
      if (![v isKindOfClass:[NSString class]]) v = @"";
      if (match == rank && [v compare:version options:NSNumericSearch] != NSOrderedDescending) continue;
      best = b;
      version = v;
      rank = match;
    }
    if (!best) return -10814;
    NSURL *location = [best bundleURL];
    if (!location || (out && !set(out, [best bundlePath]))) return -10814;
    if (url) *url = (CFURLRef)[location retain];
    return 0;
  }
}
