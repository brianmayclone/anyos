// Programs by the numbers of the older process manager. A program knows only
// itself.
#import <Foundation/Foundation.h>
#include <unistd.h>
typedef struct { UInt32 high, low; } Number;
enum { NO_PROCESS = -600, CURRENT = 2 };
@interface NSObject (MXEApplication)
+ (id)sharedApplication;
- (void)activateIgnoringOtherApps:(BOOL)y;
@end
static bool own(const Number *n) { return n && !n->high && (n->low == CURRENT || n->low == (UInt32)getpid()); }
OSErr GetCurrentProcess(Number *n) { if (!n) return -50; *n = (Number){0, CURRENT}; return 0; }
OSErr GetProcessInformation(const Number *n, void *info) { return NO_PROCESS; }
OSStatus GetProcessPID(const Number *n, pid_t *out) { if (!own(n)) return NO_PROCESS; *out = getpid(); return 0; }
OSErr SetFrontProcess(const Number *n) { if (!own(n)) return NO_PROCESS; [[NSClassFromString(@"NSApplication") sharedApplication] activateIgnoringOtherApps:YES]; return 0; }
OSStatus PasteboardCopyPasteLocation(CFTypeRef p, CFURLRef *out) { if (out) *out = NULL; return -25133; } // nobody has asked for files
OSErr GetFrontProcess(Number *n) { return GetCurrentProcess(n); } OSErr GetNextProcess(Number *n) { if (!n) return -50; if (n->high || n->low) { *n = (Number){0, 0}; return NO_PROCESS; } *n = (Number){0, CURRENT}; return 0; }
OSStatus CopyProcessName(const Number *n, CFStringRef *out) { if (!out) return -50; *out = NULL; if (!own(n)) return NO_PROCESS; *out = (CFStringRef)[[[NSProcessInfo processInfo] processName] copy]; return 0; }
