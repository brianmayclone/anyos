// What programs see of the windows of other programs: nothing. A Mac says the same
// while the user has not allowed it. The program's own parts are in AppKit.
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>
enum { DISABLED = -25211, WRONG = -25201 };

CFTypeRef AXUIElementCreateApplication(pid_t p) { int n = p; return CFNumberCreate(NULL, kCFNumberIntType, &n); }
CFTypeID AXUIElementGetTypeID(void) { return CFNumberGetTypeID(); }
static SInt32 none(CFTypeRef *out) { if (!out) return WRONG; *out = NULL; return DISABLED; }
SInt32 AXUIElementCopyAttributeValue(CFTypeRef e, CFStringRef a, CFTypeRef *out) { return none(out); }
SInt32 AXUIElementCopyAttributeNames(CFTypeRef e, CFTypeRef *out) { return none(out); }
SInt32 AXUIElementCopyActionNames(CFTypeRef e, CFTypeRef *out) { return none(out); }
SInt32 AXUIElementCopyParameterizedAttributeNames(CFTypeRef e, CFTypeRef *out) { return none(out); }
SInt32 AXUIElementCopyParameterizedAttributeValue(CFTypeRef e, CFStringRef a, CFTypeRef p, CFTypeRef *out) { return none(out); }
SInt32 AXUIElementSetAttributeValue(CFTypeRef e, CFStringRef a, CFTypeRef v) { return DISABLED; }
SInt32 AXUIElementPerformAction(CFTypeRef e, CFStringRef a) { return DISABLED; }
SInt32 AXObserverCreateWithInfoCallback(pid_t p, void *f, CFTypeRef *out) { return none(out); }
SInt32 AXObserverAddNotification(CFTypeRef o, CFTypeRef e, CFStringRef n, void *x) { return DISABLED; }
CFRunLoopSourceRef AXObserverGetRunLoopSource(CFTypeRef o) { return NULL; }

// Places and sizes for such requests: a number for the kind, then the value itself.
static const size_t sizes[] = {0, sizeof(CGPoint), sizeof(CGSize), sizeof(CGRect), sizeof(CFRange), sizeof(SInt32)};
CFTypeRef AXValueCreate(UInt32 kind, const void *v) {
  if (!v || !kind || kind >= sizeof sizes / sizeof *sizes) return NULL;
  UInt8 all[8 + sizeof(CGRect)] = {(UInt8)kind}; memcpy(all + 8, v, sizes[kind]); return CFDataCreate(NULL, all, 8 + sizes[kind]);
}
CFTypeID AXValueGetTypeID(void) { return CFDataGetTypeID(); }
UInt32 AXValueGetType(CFTypeRef v) { return v ? CFDataGetBytePtr(v)[0] : 0; }
Boolean AXValueGetValue(CFTypeRef v, UInt32 kind, void *out) { if (!out || !kind || AXValueGetType(v) != kind) return false; memcpy(out, CFDataGetBytePtr(v) + 8, sizes[kind]); return true; }
