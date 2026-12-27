// The functions PM... for programs that draw their pages themselves, such as
// those with Qt. The dialog and the way to the printer are AppKit's.
#import <AppKit/AppKit.h>
#include <CoreGraphics/CGPDFContext.h>
#import "../../appkit/printsession.h"
enum { WRONG = -50, NO_PRINTER = -30872, NOT_BEGUN = -30871, NO_SUCH_KEY = -9589 };
enum { UPRIGHT = 1, SIDEWAYS = 2, IDLE = 3, ONE_SIDE = 1 };
enum { TO_PRINTER = 1, TO_FILE = 2, TO_PREVIEW = 4 };
typedef struct { double h, v; } Resolution;
typedef struct { double top, left, bottom, right; } Edges;
static NSString *const duplex = @"MXEPrintDuplex", *const title = @"MXEPrintJobName", *const across = @"MXEPrintResolution", *const down = @"MXEPrintResolutionDown";
#define VALUES(o) (((MXEPrintSettings *)(o))->_values)
#define NEED(...) do { if (!(__VA_ARGS__)) return WRONG; } while (0)

OSStatus PMRetain(CFTypeRef o) { NEED(o); CFRetain(o); return 0; }
OSStatus PMRelease(CFTypeRef o) { NEED(o); CFRelease(o); return 0; }

// ---- Printers: the one that stands for those of anyOS

OSStatus PMServerCreatePrinterList(void *server, CFArrayRef *out) { NEED(out); *out = (CFArrayRef)[[NSArray alloc] initWithObjects:[NSPrintInfo defaultPrinter], nil]; return 0; }
void *PMPrinterCreateFromPrinterID(CFStringRef n) { return [[NSPrinter printerWithName:(id)n] retain]; }
CFStringRef PMPrinterGetID(void *p) { return (CFStringRef)[(NSPrinter *)p name]; }
CFStringRef PMPrinterGetName(void *p) { return (CFStringRef)[(NSPrinter *)p name]; }
CFStringRef PMPrinterGetLocation(void *p) { return CFSTR(""); }
OSStatus PMPrinterGetMakeAndModelName(void *p, CFStringRef *out) { NEED(p && out); *out = CFSTR("anyOS"); return 0; }
OSStatus PMPrinterGetState(void *p, UInt16 *out) { NEED(p && out); *out = IDLE; return 0; }
OSStatus PMPrinterIsRemote(void *p, Boolean *out) { NEED(p && out); *out = false; return 0; }
Boolean PMPrinterIsDefault(void *p) { return p != NULL; }
Boolean PMPrinterIsPostScriptCapable(void *p) { return false; }
OSStatus PMPrinterGetMimeTypes(void *p, void *settings, CFArrayRef *out) { NEED(p && out); static CFArrayRef types; static dispatch_once_t once; dispatch_once(&once, ^{ types = (CFArrayRef)[[NSArray alloc] initWithObjects:@"application/pdf", nil]; }); *out = types; return 0; }
OSStatus PMPrinterCopyDescriptionURL(void *p, CFStringRef type, CFURLRef *out) { NEED(p && out); *out = NULL; return NO_SUCH_KEY; }
OSStatus PMPrinterGetPaperList(void *p, CFArrayRef *out) { NEED(p && out); *out = (CFArrayRef)[MXEPrintPaper all]; return 0; }
static const double resolutions[] = {300, 600};
OSStatus PMPrinterGetPrinterResolutionCount(void *p, UInt32 *out) { NEED(p && out); *out = 2; return 0; }
OSStatus PMPrinterGetIndexedPrinterResolution(void *p, UInt32 n, Resolution *out) { NEED(p && out && n >= 1 && n <= 2); out->h = out->v = resolutions[n - 1]; return 0; }
OSStatus PMPrinterSetOutputResolution(void *p, void *settings, const Resolution *r) {
  NEED(p && settings && r && r->h > 0 && r->v > 0);
  [VALUES(settings) setObject:[NSNumber numberWithDouble:r->h] forKey:across]; [VALUES(settings) setObject:[NSNumber numberWithDouble:r->v] forKey:down];
  return 0;
}
OSStatus PMPrinterGetOutputResolution(void *p, void *settings, Resolution *out) {
  NEED(p && settings && out); NSNumber *h = [VALUES(settings) objectForKey:across], *v = [VALUES(settings) objectForKey:down];
  if (!h || !v) return NO_SUCH_KEY;
  out->h = [h doubleValue]; out->v = [v doubleValue]; return 0;
}
OSStatus PMPrinterPrintWithFile(void *p, void *settings, void *format, CFStringRef type, CFURLRef file) {
  NEED(p && settings && file); NSData *d = [NSData dataWithContentsOfURL:(id)file];
  return [d length] > 4 && !memcmp([d bytes], "%PDF", 4) && MXEPrintDeliver(VALUES(settings), d) ? 0 : NO_PRINTER;
}
OSStatus PMWorkflowSubmitPDFWithSettings(CFURLRef w, void *settings, CFURLRef pdf) { return NO_PRINTER; }

// ---- Papers

#define PAPER(p) ((MXEPrintPaper *)(p))
OSStatus PMPaperGetID(void *p, CFStringRef *out) { NEED(p && out); *out = (CFStringRef)PAPER(p)->_id; return 0; }
OSStatus PMPaperGetPPDPaperName(void *p, CFStringRef *out) { NEED(p && out); *out = PAPER(p)->_custom ? CFSTR("") : (CFStringRef)PAPER(p)->_id; return 0; }
OSStatus PMPaperCreateLocalizedName(void *p, void *printer, CFStringRef *out) { NEED(p && out); *out = (CFStringRef)[PAPER(p)->_title copy]; return 0; }
OSStatus PMPaperGetWidth(void *p, double *out) { NEED(p && out); *out = PAPER(p)->_width; return 0; }
OSStatus PMPaperGetHeight(void *p, double *out) { NEED(p && out); *out = PAPER(p)->_height; return 0; }
OSStatus PMPaperGetMargins(void *p, Edges *out) { NEED(p && out); const CGFloat *m = PAPER(p)->_margins; *out = (Edges){m[0], m[1], m[2], m[3]}; return 0; }
Boolean PMPaperIsCustom(void *p) { return p && PAPER(p)->_custom; }
OSStatus PMPaperCreateCustom(void *printer, CFStringRef n, CFStringRef name, double w, double h, const Edges *m, void **out) {
  NEED(out && w > 0 && h > 0); MXEPrintPaper *x = [[MXEPrintPaper alloc] init];
  x->_id = n ? [(id)n copy] : @""; x->_title = name ? [(id)name copy] : @""; x->_width = w; x->_height = h; x->_custom = YES;
  if (m) { x->_margins[0] = m->top; x->_margins[1] = m->left; x->_margins[2] = m->bottom; x->_margins[3] = m->right; }
  *out = x; return 0;
}

// ---- Page formats

#define FORMAT(f) ((MXEPageFormat *)(f))
static NSMutableDictionary *usual(void) { return [NSMutableDictionary dictionaryWithDictionary:[[[[NSPrintInfo alloc] init] autorelease] dictionary]]; }
OSStatus PMCreatePageFormat(void **out) { NEED(out); *out = [[MXEPageFormat alloc] initWithValues:usual()]; return 0; }
OSStatus PMCreatePageFormatWithPMPaper(void **out, void *paper) { NEED(out && paper); PMCreatePageFormat(out); [FORMAT(*out) setPaper:PAPER(paper) wide:NO]; return 0; }
OSStatus PMCopyPageFormat(void *from, void *to) { NEED(from && to); [FORMAT(to) setPaper:[FORMAT(from) paper] wide:[FORMAT(from) wide]]; id k = [VALUES(from) objectForKey:NSPrintScalingFactor]; if (k) [VALUES(to) setObject:k forKey:NSPrintScalingFactor]; return 0; }
OSStatus PMGetPageFormatPaper(void *f, void **out) { NEED(f && out); *out = [FORMAT(f) paper]; return 0; }
OSStatus PMSetOrientation(void *f, UInt16 o, Boolean lock) { NEED(f && o >= 1 && o <= 4); [FORMAT(f) setPaper:[FORMAT(f) paper] wide:o == SIDEWAYS || o == 4]; return 0; }
OSStatus PMGetOrientation(void *f, UInt16 *out) { NEED(f && out); *out = [FORMAT(f) wide] ? SIDEWAYS : UPRIGHT; return 0; }
OSStatus PMSetScale(void *f, double percent) { NEED(f && percent > 0); [VALUES(f) setObject:[NSNumber numberWithDouble:percent / 100] forKey:NSPrintScalingFactor]; return 0; }
OSStatus PMGetScale(void *f, double *out) { NEED(f && out); *out = [[VALUES(f) objectForKey:NSPrintScalingFactor] doubleValue] * 100; return 0; }
// Relative to the area that can be printed, which begins at 0, 0.
static OSStatus area(void *f, BOOL sheet, Edges *out) {
  NEED(f && out); MXEPrintPaper *p = [FORMAT(f) paper]; BOOL wide = [FORMAT(f) wide]; const CGFloat *m = p->_margins; double w = wide ? p->_height : p->_width, h = wide ? p->_width : p->_height;
  *out = sheet ? (Edges){-m[0], -m[1], h - m[0], w - m[1]} : (Edges){0, 0, h - m[0] - m[2], w - m[1] - m[3]}; return 0;
}
OSStatus PMGetAdjustedPaperRect(void *f, Edges *out) { return area(f, YES, out); } OSStatus PMGetUnadjustedPaperRect(void *f, Edges *out) { return area(f, YES, out); }
OSStatus PMGetAdjustedPageRect(void *f, Edges *out) { return area(f, NO, out); } OSStatus PMGetUnadjustedPageRect(void *f, Edges *out) { return area(f, NO, out); }

// ---- Settings

OSStatus PMCreatePrintSettings(void **out) { NEED(out); *out = [[MXEPrintSettings alloc] initWithValues:usual()]; return 0; }
OSStatus PMCopyPrintSettings(void *from, void *to) {
  NEED(from && to); if (VALUES(from) == VALUES(to)) return 0;
  for (NSString *k in [NSArray arrayWithObjects:NSPrintCopies, NSPrintMustCollate, NSPrintAllPages, NSPrintFirstPage, NSPrintLastPage, NSPrintJobDisposition, NSPrintJobSavingURL, duplex, title, across, down, nil]) { id v = [VALUES(from) objectForKey:k]; if (v) [VALUES(to) setObject:v forKey:k]; else [VALUES(to) removeObjectForKey:k]; }
  return 0;
}
static OSStatus put(void *s, NSString *k, id v) { NEED(s); if (v) [VALUES(s) setObject:v forKey:k]; else [VALUES(s) removeObjectForKey:k]; return 0; }
static NSNumber *number(void *s, NSString *k) { return [VALUES(s) objectForKey:k]; }
OSStatus PMSetCopies(void *s, UInt32 n, Boolean lock) { NEED(n > 0 && n <= INT_MAX); return put(s, NSPrintCopies, [NSNumber numberWithInt:(int)n]); }
OSStatus PMGetCopies(void *s, UInt32 *out) { NEED(s && out); *out = [number(s, NSPrintCopies) unsignedIntValue]; return 0; }
OSStatus PMSetCollate(void *s, Boolean y) { return put(s, NSPrintMustCollate, [NSNumber numberWithBool:y]); }
OSStatus PMGetCollate(void *s, Boolean *out) { NEED(s && out); *out = [number(s, NSPrintMustCollate) boolValue]; return 0; }
OSStatus PMSetDuplex(void *s, UInt32 mode) { return put(s, duplex, [NSNumber numberWithUnsignedInt:mode]); }
OSStatus PMGetDuplex(void *s, UInt32 *out) { NEED(s && out); NSNumber *n = number(s, duplex); *out = n ? [n unsignedIntValue] : ONE_SIDE; return 0; }
OSStatus PMSetPageRange(void *s, UInt32 least, UInt32 most) { NEED(s); return 0; } // what the dialog may offer
static OSStatus page(void *s, NSString *k, UInt32 n) { NEED(s && n > 0); put(s, NSPrintAllPages, [NSNumber numberWithBool:NO]); return put(s, k, [NSNumber numberWithInt:n > INT_MAX ? INT_MAX : (int)n]); }
OSStatus PMSetFirstPage(void *s, UInt32 n, Boolean lock) { return page(s, NSPrintFirstPage, n); }
OSStatus PMSetLastPage(void *s, UInt32 n, Boolean lock) { return page(s, NSPrintLastPage, n); }
OSStatus PMGetPageRange(void *s, UInt32 *least, UInt32 *most) { NEED(s && least && most); *least = 1; *most = INT32_MAX; return 0; }
OSStatus PMGetFirstPage(void *s, UInt32 *out) { NEED(s && out); *out = [number(s, NSPrintAllPages) boolValue] ? 1 : [number(s, NSPrintFirstPage) unsignedIntValue]; return 0; }
OSStatus PMGetLastPage(void *s, UInt32 *out) { NEED(s && out); *out = [number(s, NSPrintAllPages) boolValue] ? INT_MAX : [number(s, NSPrintLastPage) unsignedIntValue]; return 0; }
OSStatus PMPrintSettingsSetJobName(void *s, CFStringRef n) { return put(s, title, [[(id)n copy] autorelease]); }
OSStatus PMPrintSettingsGetJobName(void *s, CFStringRef *out) { NEED(s && out); *out = (CFStringRef)[VALUES(s) objectForKey:title]; return *out ? 0 : NO_SUCH_KEY; }
// Settings for a certain kind of printer. They are kept but have no effect.
OSStatus PMPrintSettingsSetValue(void *s, CFStringRef k, CFTypeRef v, Boolean lock) { NEED(k); return put(s, [@"MXEPrintValue " stringByAppendingString:(id)k], (id)v); }
OSStatus PMPrintSettingsGetValue(void *s, CFStringRef k, CFTypeRef *out) { NEED(s && k && out); *out = [VALUES(s) objectForKey:[@"MXEPrintValue " stringByAppendingString:(id)k]]; return *out ? 0 : NO_SUCH_KEY; }

// ---- Sessions

#define SESSION(s) ((MXEPrintSession *)(s))
OSStatus PMCreateSession(void **out) { NEED(out); *out = [[MXEPrintSession alloc] init]; return 0; }
OSStatus PMSessionError(void *s) { NEED(s); return SESSION(s)->_error; }
OSStatus PMSessionSetError(void *s, OSStatus e) { NEED(s); SESSION(s)->_error = e; return 0; }
OSStatus PMSessionDefaultPageFormat(void *s, void *f) { NEED(s && f); MXEPageFormat *d = [[[MXEPageFormat alloc] initWithValues:usual()] autorelease]; return PMCopyPageFormat(d, f); }
OSStatus PMSessionDefaultPrintSettings(void *s, void *o) { NEED(s && o); MXEPrintSettings *d = [[[MXEPrintSettings alloc] initWithValues:usual()] autorelease]; return PMCopyPrintSettings(d, o); }
OSStatus PMSessionValidatePageFormat(void *s, void *f, Boolean *changed) { NEED(s && f); if (changed) *changed = false; return 0; }
OSStatus PMSessionValidatePrintSettings(void *s, void *o, Boolean *changed) { NEED(s && o); if (changed) *changed = false; return 0; }
OSStatus PMSessionGetCurrentPrinter(void *s, void **out) { NEED(s && out); *out = SESSION(s)->_printer; return *out ? 0 : NO_PRINTER; }
OSStatus PMSessionSetCurrentPMPrinter(void *s, void *p) { NEED(s && p); [(id)p retain]; [SESSION(s)->_printer release]; SESSION(s)->_printer = p; return 0; }
OSStatus PMSessionSetDestination(void *s, void *o, UInt16 to, CFStringRef type, CFURLRef where) {
  NEED(s && o); if (to == TO_PRINTER) { put(o, NSPrintJobSavingURL, nil); return put(o, NSPrintJobDisposition, NSPrintSpoolJob); }
  NEED(to == TO_FILE && where && (!type || CFEqual(type, CFSTR("application/pdf")))); put(o, NSPrintJobSavingURL, (id)where); return put(o, NSPrintJobDisposition, NSPrintSaveJob);
}
OSStatus PMSessionGetDestinationType(void *s, void *o, UInt16 *out) { NEED(s && o && out); NSString *how = [VALUES(o) objectForKey:NSPrintJobDisposition]; *out = [how isEqualToString:NSPrintSaveJob] ? TO_FILE : [how isEqualToString:NSPrintPreviewJob] ? TO_PREVIEW : TO_PRINTER; return 0; }
OSStatus PMSessionCopyDestinationLocation(void *s, void *o, CFURLRef *out) { NEED(s && o && out); *out = (CFURLRef)[[VALUES(o) objectForKey:NSPrintJobSavingURL] retain]; return *out ? 0 : NO_SUCH_KEY; }

static CGRect sheet(void *f) { MXEPrintPaper *p = [FORMAT(f) paper]; return [FORMAT(f) wide] ? CGRectMake(0, 0, p->_height, p->_width) : CGRectMake(0, 0, p->_width, p->_height); }
OSStatus PMSessionBeginCGDocumentNoDialog(void *session, void *o, void *f) {
  NEED(session && o && f); MXEPrintSession *s = SESSION(session); if (s->_context) return NOT_BEGUN;
  CGRect box = sheet(f); NSString *name = [VALUES(o) objectForKey:title]; s->_data = [[NSMutableData alloc] init]; s->_job = [(id)o retain]; s->_error = 0;
  CGDataConsumerRef to = CGDataConsumerCreateWithCFData((CFMutableDataRef)s->_data); s->_context = CGPDFContextCreate(to, &box, name ? (CFDictionaryRef)[NSDictionary dictionaryWithObject:name forKey:(id)kCGPDFContextTitle] : NULL); CGDataConsumerRelease(to);
  return s->_context ? 0 : NOT_BEGUN;
}
OSStatus PMSessionBeginPageNoDialog(void *session, void *f, const Edges *frame) {
  NEED(session); MXEPrintSession *s = SESSION(session); if (!s->_context || s->_page) return NOT_BEGUN;
  CGRect box = frame ? CGRectMake(0, 0, frame->right - frame->left, frame->bottom - frame->top) : f ? sheet(f) : CGRectNull;
  CGContextBeginPage(s->_context, CGRectIsNull(box) ? NULL : &box); CGContextSaveGState(s->_context); s->_page = YES; return 0;
}
OSStatus PMSessionGetCGGraphicsContext(void *s, CGContextRef *out) { NEED(s && out); *out = SESSION(s)->_page ? SESSION(s)->_context : NULL; return *out ? 0 : NOT_BEGUN; }
OSStatus PMSessionEndPageNoDialog(void *session) { NEED(session); MXEPrintSession *s = SESSION(session); if (!s->_page) return NOT_BEGUN; CGContextRestoreGState(s->_context); CGContextEndPage(s->_context); s->_page = NO; return s->_error; }
OSStatus PMSessionEndDocumentNoDialog(void *session) {
  NEED(session); MXEPrintSession *s = SESSION(session); if (!s->_context) return NOT_BEGUN; if (s->_page) PMSessionEndPageNoDialog(session);
  CGPDFContextClose(s->_context); CGContextRelease(s->_context); s->_context = NULL;
  BOOL good = !s->_error && MXEPrintDeliver(s->_job->_values, s->_data);
  [s->_job release]; s->_job = nil; [s->_data release]; s->_data = nil;
  return s->_error ? s->_error : good ? 0 : NO_PRINTER;
}
