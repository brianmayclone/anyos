// What Launch Services know about a file: its kind, as flags, and its ending.
#import <Foundation/Foundation.h>
#include <sys/stat.h>
typedef struct { UInt8 bytes[80]; } FSRef;
extern NSString *_MXEReferencePath(const FSRef *);
typedef struct { UInt32 flags; OSType type, creator; CFStringRef extension; } Info;
// 0x8000 in `st_flags` is the mark for hidden files.
enum { WANT_EXTENSION = 1, WANT_FLAGS = 4 | 8 | 16, PLAIN = 1, PACKAGE = 2, APPLICATION = 4, CONTAINER = 8, SYMLINK = 0x20, INVISIBLE = 0x40, NATIVE = 0x80 };
static OSStatus info(NSString *p, UInt32 want, Info *out) {
  if (!p || !out) return -50; memset(out, 0, sizeof *out); struct stat s; if (lstat([p fileSystemRepresentation], &s)) return -43;
  NSString *e = [p pathExtension]; if (want & WANT_EXTENSION && [e length]) out->extension = (CFStringRef)[e copy]; if (!(want & WANT_FLAGS)) return 0;
  if (S_ISDIR(s.st_mode)) {
    static NSSet *packages; static dispatch_once_t once; dispatch_once(&once, ^{ packages = [[NSSet alloc] initWithObjects:@"app", @"bundle", @"framework", @"plugin", @"component", @"vst", @"vst3", @"rtfd", @"kext", @"xpc", @"pkg", nil]; });
    e = [e lowercaseString]; out->flags |= CONTAINER; if ([packages containsObject:e] && ![e isEqual:@"framework"]) out->flags |= PACKAGE; if ([e isEqual:@"app"]) out->flags |= APPLICATION | NATIVE;
  } else out->flags |= S_ISLNK(s.st_mode) ? PLAIN | SYMLINK : PLAIN;
  if ([[p lastPathComponent] hasPrefix:@"."] || s.st_flags & 0x8000) out->flags |= INVISIBLE; return 0;
}
OSStatus LSCopyItemInfoForURL(CFURLRef u, UInt32 want, Info *out) { @autoreleasepool { return info([(NSURL *)u isFileURL] ? [(NSURL *)u path] : nil, want, out); } }
OSStatus LSCopyItemInfoForRef(const FSRef *r, UInt32 want, Info *out) { @autoreleasepool { return info(_MXEReferencePath(r), want, out); } }
