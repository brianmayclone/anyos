// The functions for printing below AppKit's. Programs print through NSPrintInfo
// and NSPrintOperation; without a session of their own these find no printer.
#include <CoreFoundation/CoreFoundation.h>
enum { NO_PRINTER = -30872, NOT_INITIALIZED = -30871 };
OSStatus PMRetain(CFTypeRef o) { if (o) CFRetain(o); return o ? 0 : -50; }
OSStatus PMRelease(CFTypeRef o) { if (o) CFRelease(o); return o ? 0 : -50; }
#define REFUSED(name, ...) OSStatus name(__VA_ARGS__) { return NOT_INITIALIZED; }
REFUSED(PMSetFirstPage, void *s, UInt32 n, Boolean lock) REFUSED(PMSetLastPage, void *s, UInt32 n, Boolean lock) REFUSED(PMSetOrientation, void *f, UInt16 o, Boolean lock)
REFUSED(PMPrintSettingsSetJobName, void *s, CFStringRef n) REFUSED(PMPrintSettingsSetValue, void *s, CFStringRef k, CFTypeRef v, Boolean lock)
REFUSED(PMSessionBeginCGDocumentNoDialog, void *s, void *p, void *f) REFUSED(PMSessionBeginPageNoDialog, void *s, void *f, const void *r) REFUSED(PMSessionEndPageNoDialog, void *s) REFUSED(PMSessionEndDocumentNoDialog, void *s)
OSStatus PMSessionGetCGGraphicsContext(void *s, void **out) { if (out) *out = NULL; return NOT_INITIALIZED; }
OSStatus PMSessionGetCurrentPrinter(void *s, void **out) { if (out) *out = NULL; return NO_PRINTER; }
OSStatus PMSessionGetDestinationType(void *s, void *settings, UInt16 *out) { if (out) *out = 0; return NOT_INITIALIZED; }
OSStatus PMSessionCopyDestinationLocation(void *s, void *settings, CFURLRef *out) { if (out) *out = NULL; return NOT_INITIALIZED; }
OSStatus PMPrinterPrintWithFile(void *p, void *settings, void *f, CFStringRef type, CFURLRef file) { return NO_PRINTER; }
OSStatus PMWorkflowSubmitPDFWithSettings(CFURLRef w, void *settings, CFURLRef pdf) { return NO_PRINTER; }
