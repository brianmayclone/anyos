// Files by the older references: 80 bytes that belong to the system. Here they
// hold the number of a path that the program has asked for.
#import "private.h"
typedef struct { UInt32 mark, number; UInt8 rest[72]; } FSRef;
enum { MARK = 0x46535265 };
static NSMutableArray *paths; // each once, so equal numbers are the same file
bool _MXEReferenceSet(FSRef *r, NSString *path) {
  if (!r || ![path length]) return false;
  @synchronized ([NSURL class]) {
    if (!paths) paths = [[NSMutableArray alloc] init];
    NSUInteger i = [paths indexOfObject:path];
    if (i == NSNotFound) {
      i = [paths count];
      [paths addObject:path];
    }
    memset(r, 0, sizeof *r);
    r->mark = MARK;
    r->number = (UInt32)i;
    return true;
  }
}
NSString *_MXEReferencePath(const FSRef *r) {
  if (!r || r->mark != MARK) return nil;
  @synchronized ([NSURL class]) { return r->number < [paths count] ? [paths objectAtIndex:r->number] : nil; }
}
Boolean CFURLGetFSRef(CFURLRef u, FSRef *r) {
  NSURL *v = [(NSURL *)u URLByStandardizingPath];
  return [v isFileURL] && CFURLResourceIsReachable((CFURLRef)v, NULL) && _MXEReferenceSet(r, [v path]);
}
CFURLRef CFURLCreateFromFSRef(CFAllocatorRef a, const FSRef *r) {
  NSString *p = _MXEReferencePath(r);
  return p ? (CFURLRef)[[NSURL fileURLWithPath:p] retain] : NULL;
}
