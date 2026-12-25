// Pages that go into PDF files and to printers. With a folder as argument the files stay there.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CGPDFContext.h>
#import <CoreGraphics/CGPDFDocument.h>
#import <CoreText/CoreText.h>
#include <stdio.h>
#include <stdlib.h>

static int failures, checks;
#define CHECK(...) do { checks++; if (!(__VA_ARGS__)) { failures++; printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #__VA_ARGS__); } } while (0)
enum { W = 300, H = 400, K = 2 };

static void cell(void *info, CGContextRef c) { CGContextSetRGBFillColor(c, 0, .5, 0, 1); CGContextFillRect(c, CGRectMake(0, 0, 5, 5)); }
static CGImageRef dots(bool alpha) {
  CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(NULL, 40, 40, 8, 0, s, kCGImageAlphaPremultipliedLast); CGColorSpaceRelease(s);
  if (!alpha) { CGContextSetRGBFillColor(c, 1, 1, 0, 1); CGContextFillRect(c, CGRectMake(0, 0, 40, 40)); } CGContextSetRGBFillColor(c, 1, 0, 0, alpha ? .5 : 1); CGContextFillRect(c, CGRectMake(0, 20, 20, 20)); CGImageRef i = CGBitmapContextCreateImage(c); CGContextRelease(c); return i;
}
static void text(CGContextRef c, NSString *t, CGFloat size, CGFloat x, CGFloat y) {
  NSAttributedString *a = [[NSAttributedString alloc] initWithString:t attributes:@{NSFontAttributeName: [NSFont systemFontOfSize:size]}]; CTLineRef l = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)a); CGContextSetTextPosition(c, x, y); CTLineDraw(l, c); CFRelease(l);
}
static void gradient(CGContextRef c, bool clear, CGPoint a, CGPoint b, CGFloat r) {
  CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); CGGradientRef g = CGGradientCreateWithColorComponents(s, (CGFloat[]){1, 0, 0, 1, 0, 0, 1, clear ? 0 : 1}, NULL, 2);
  if (r > 0) CGContextDrawRadialGradient(c, g, a, 0, b, r, 0); else CGContextDrawLinearGradient(c, g, a, b, kCGGradientDrawsBeforeStartLocation | kCGGradientDrawsAfterEndLocation); CGGradientRelease(g); CGColorSpaceRelease(s);
}
// One thing in each field of 100 by 100 points.
static void page(CGContextRef c) {
  for (int n = 0; n < 12; n++) {
    CGContextSaveGState(c); CGContextTranslateCTM(c, n % 3 * 100, n / 3 * 100); CGContextClipToRect(c, CGRectMake(2, 2, 96, 96));
    switch (n) {
      case 0: text(c, @"Grüße 12", 20, 5, 60); text(c, @"kleine Schrift", 9, 5, 30); break;
      case 1: CGContextSetRGBStrokeColor(c, 0, 0, 1, 1); CGContextSetLineWidth(c, 6); CGContextSetLineCap(c, kCGLineCapRound); CGContextSetLineDash(c, 0, (CGFloat[]){10, 12}, 2); CGContextMoveToPoint(c, 10, 10); CGContextAddCurveToPoint(c, 20, 90, 80, 90, 90, 10); CGContextStrokePath(c); break;
      case 2: CGContextSetRGBFillColor(c, 1, .5, 0, .5); CGContextFillEllipseInRect(c, CGRectMake(10, 10, 60, 60)); CGContextFillEllipseInRect(c, CGRectMake(30, 30, 60, 60)); break;
      case 3: gradient(c, false, CGPointMake(10, 0), CGPointMake(90, 0), 0); break;
      case 4: CGContextAddEllipseInRect(c, CGRectMake(10, 10, 80, 80)); CGContextClip(c); gradient(c, false, CGPointMake(50, 50), CGPointMake(50, 50), 45); break;
      case 5: gradient(c, true, CGPointMake(0, 10), CGPointMake(0, 90), 0); break;
      case 6: { CGImageRef i = dots(false); CGContextSetInterpolationQuality(c, kCGInterpolationNone); CGContextDrawImage(c, CGRectMake(10, 10, 80, 80), i); CGImageRelease(i); break; }
      case 7: { CGImageRef i = dots(true); CGContextRotateCTM(c, .2); CGContextDrawImage(c, CGRectMake(30, 10, 60, 60), i); CGImageRelease(i); break; }
      case 8: { CGImageRef i = dots(false); CGContextClipToMask(c, CGRectMake(10, 10, 80, 80), i); CGContextSetRGBFillColor(c, 0, 0, 1, 1); CGContextFillRect(c, CGRectMake(0, 0, 100, 100)); CGImageRelease(i); break; }
      case 9: { CGPatternCallbacks f = {0, cell, NULL}; CGPatternRef p = CGPatternCreate(NULL, CGRectMake(0, 0, 10, 10), CGContextGetUserSpaceToDeviceSpaceTransform(c).a == K ? CGAffineTransformMakeScale(K, K) : CGAffineTransformIdentity, 10, 10, kCGPatternTilingNoDistortion, true, &f); CGColorSpaceRef s = CGColorSpaceCreatePattern(NULL); CGContextSetFillColorSpace(c, s); CGContextSetFillPattern(c, p, (CGFloat[]){1}); CGContextFillRect(c, CGRectMake(10, 10, 80, 80)); CGColorSpaceRelease(s); CGPatternRelease(p); break; }
      case 10: CGContextSetAlpha(c, .5); CGContextBeginTransparencyLayer(c, NULL); CGContextSetRGBFillColor(c, 1, 0, 0, 1); CGContextFillRect(c, CGRectMake(10, 10, 60, 60)); CGContextSetRGBFillColor(c, 0, 0, 1, 1); CGContextFillRect(c, CGRectMake(30, 30, 60, 60)); CGContextEndTransparencyLayer(c); break;
      case 11: CGContextScaleCTM(c, 1, .5); CGContextSetLineWidth(c, 10); CGContextStrokeRect(c, CGRectMake(20, 40, 60, 120)); CGContextSetBlendMode(c, kCGBlendModeMultiply); CGContextSetRGBFillColor(c, 0, 1, 1, 1); CGContextFillRect(c, CGRectMake(10, 20, 40, 100)); CGContextSetRGBFillColor(c, 1, 1, 0, 1); CGContextFillRect(c, CGRectMake(30, 40, 40, 100)); break;
    }
    CGContextRestoreGState(c);
  }
}
static CGContextRef paper(void) { CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(NULL, W * K, H * K, 8, W * K * 4, s, kCGImageAlphaPremultipliedLast); CGColorSpaceRelease(s); CGContextSetRGBFillColor(c, 1, 1, 1, 1); CGContextFillRect(c, CGRectMake(0, 0, W * K, H * K)); CGContextScaleCTM(c, K, K); return c; }
static void keep(NSData *d, const char *folder, NSString *name) { if (folder) [d writeToFile:[@(folder) stringByAppendingPathComponent:name] atomically:NO]; }

static void drawing(const char *folder) {
  NSMutableData *d = [NSMutableData data]; CGDataConsumerRef to = CGDataConsumerCreateWithCFData((__bridge CFMutableDataRef)d); CGRect box = CGRectMake(0, 0, W, H);
  CGContextRef c = CGPDFContextCreate(to, &box, (__bridge CFDictionaryRef)@{(__bridge id)kCGPDFContextTitle: @"Prüfung"}); CGDataConsumerRelease(to); CHECK(c && !CGBitmapContextGetData(c));
  CGContextFillRect(c, box); // before the first page: goes nowhere
  CGPDFContextBeginPage(c, NULL); CHECK(CGRectEqualToRect(CGContextGetClipBoundingBox(c), box)); page(c); CGPDFContextEndPage(c);
  CGRect wide = CGRectMake(0, 0, 842, 595); CGPDFContextBeginPage(c, (__bridge CFDictionaryRef)@{(__bridge id)kCGPDFContextMediaBox: [NSData dataWithBytes:&wide length:sizeof wide]}); CGContextSaveGState(c); CGContextFillRect(c, CGRectMake(1, 1, 5, 5)); CGPDFContextEndPage(c);
  CHECK(d.length == 0); CGPDFContextClose(c); CGPDFContextClose(c); CGContextRelease(c); CHECK(d.length > 1000 && d.length < 200000); keep(d, folder, @"drawing.pdf");
  CGDataProviderRef from = CGDataProviderCreateWithCFData((__bridge CFDataRef)d); CGPDFDocumentRef doc = CGPDFDocumentCreateWithProvider(from); CGDataProviderRelease(from); CHECK(CGPDFDocumentGetNumberOfPages(doc) == 2);
  CHECK(CGRectEqualToRect(CGPDFPageGetBoxRect(CGPDFDocumentGetPage(doc, 1), kCGPDFMediaBox), box) && CGRectEqualToRect(CGPDFPageGetBoxRect(CGPDFDocumentGetPage(doc, 2), kCGPDFMediaBox), wide));
  CGContextRef a = paper(), b = paper(); page(a); CGContextDrawPDFPage(b, CGPDFDocumentGetPage(doc, 1)); CGPDFDocumentRelease(doc); const uint8_t *p = CGBitmapContextGetData(a), *q = CGBitmapContextGetData(b);
  for (int n = 0; n < 12; n++) { // the first row of pixels is at the top
    long sum = 0, ink = 0; int far = 0; for (int y = 0; y < 100 * K; y++) for (int x = 0; x < 100 * K; x++) { size_t at = ((size_t)((H - 1 - n / 3 * 100) * K + 1 - y) * W * K + (size_t)(n % 3 * 100 * K + x)) * 4; int most = 0; for (int k = 0; k < 3; k++) { int v = abs(p[at + k] - q[at + k]); sum += v; most = MAX(most, v); ink += 255 - p[at + k]; } far += most > 60; }
    checks++; if (ink < 10000 || sum > 100 * 100 * K * K * 3 * 2 || far > 100 * 100 * K * K / 50) { failures++; printf("FAIL field %d: difference %ld, far %d, ink %ld\n", n, sum, far, ink); }
  }
  if (folder) for (int i = 0; i < 2; i++) { CGImageRef g = CGBitmapContextCreateImage(i ? b : a); NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithCGImage:g]; CGImageRelease(g); keep([r representationUsingType:NSBitmapImageFileTypePNG properties:@{}], folder, i ? @"read.png" : @"direct.png"); }
  CGContextRelease(a); CGContextRelease(b);
}

// Bars of 100 points, each a shade darker, with its number.
@interface Bars : NSView { @public NSMutableArray *_seen; int _begun, _ended; }
@end
@implementation Bars
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)r {
  CHECK(NSGraphicsContext.currentContextDrawingToScreen != !!NSPrintOperation.currentOperation); if (!_seen) _seen = [NSMutableArray array]; [_seen addObject:[NSValue valueWithRect:r]];
  for (int i = 0; i * 100 < self.bounds.size.height; i++) { [[NSColor colorWithWhite:1 - i * .04 alpha:1] set]; NSRectFill(NSMakeRect(0, i * 100, self.bounds.size.width, 100)); [[NSString stringWithFormat:@"Zeile %d", i] drawAtPoint:NSMakePoint(10, i * 100 + 40) withAttributes:@{NSFontAttributeName: [NSFont boldSystemFontOfSize:18]}]; }
}
- (void)beginDocument { _begun++; } - (void)endDocument { _ended++; }
@end
@interface Slides : NSView
@end
@implementation Slides
- (BOOL)knowsPageRange:(NSRangePointer)r { *r = NSMakeRange(1, 5); return YES; } - (NSRect)rectForPage:(NSInteger)n { return NSMakeRect(0, (n - 1) * 50, 100, 50); }
- (void)drawRect:(NSRect)r { [NSColor.redColor set]; NSRectFill(NSMakeRect(0, 100, 100, 50)); }
@end
static NSData *printed(NSView *v, NSPrintInfo *i, BOOL good) {
  NSURL *u = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:@"mxe-print.pdf"]]; [NSFileManager.defaultManager removeItemAtURL:u error:NULL]; i.jobDisposition = NSPrintSaveJob; i.dictionary[NSPrintJobSavingURL] = u;
  NSPrintOperation *o = [NSPrintOperation printOperationWithView:v printInfo:i]; o.showsPrintPanel = NO; CHECK([o runOperation] == good); CHECK(!NSPrintOperation.currentOperation); return [NSData dataWithContentsOfURL:u];
}
static CGPDFDocumentRef opened(NSData *d) { CGDataProviderRef from = CGDataProviderCreateWithCFData((__bridge CFDataRef)d); CGPDFDocumentRef doc = CGPDFDocumentCreateWithProvider(from); CGDataProviderRelease(from); return doc; }
// The red part of a pixel; y counts from above.
static int shade(CGPDFDocumentRef d, size_t n, int x, int y) {
  static CGPDFDocumentRef last; static size_t page; static CGContextRef drawn; // the page asked for last
  if (last == d && page == n) return ((uint8_t *)CGBitmapContextGetData(drawn))[((size_t)y * CGBitmapContextGetWidth(drawn) + (size_t)x) * 4];
  CGPDFPageRef p = CGPDFDocumentGetPage(d, n); CGRect r = CGPDFPageGetBoxRect(p, kCGPDFMediaBox); size_t w = (size_t)ceil(r.size.width), h = (size_t)ceil(r.size.height); CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(NULL, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedLast); CGColorSpaceRelease(s); CGContextSetRGBFillColor(c, 0, 1, 1, 1); CGContextFillRect(c, CGRectMake(0, 0, w, h));
  CGContextDrawPDFPage(c, p); int v = ((uint8_t *)CGBitmapContextGetData(c))[((size_t)y * w + (size_t)x) * 4]; if (drawn) CGContextRelease(drawn); if (last) CGPDFDocumentRelease(last); drawn = c; last = CGPDFDocumentRetain(d); page = n; return v;
}
static void views(const char *folder) {
  NSPrintInfo *i = [[NSPrintInfo alloc] init]; i.paperName = @"iso-a4"; CHECK(fabs(i.paperSize.width - 595.28) < .1 && i.orientation == NSPaperOrientationPortrait); i.orientation = NSPaperOrientationLandscape; CHECK(i.paperSize.width > 841); NSPrintInfo *j = [i copy]; j.paperSize = NSMakeSize(612, 792); CHECK(j.orientation == NSPaperOrientationPortrait && [j.paperName isEqual:@"na-letter"] && i.paperSize.width > 841);
  i = [NSKeyedUnarchiver unarchiveObjectWithData:[NSKeyedArchiver archivedDataWithRootObject:j]]; CHECK(i.paperSize.height == 792 && i.leftMargin == 72);
  i.leftMargin = i.rightMargin = i.topMargin = i.bottomMargin = 50; i.verticallyCentered = NO; i.horizontallyCentered = NO; // 512 x 692 for a view of 400 x 2000: three pages
  Bars *v = [[Bars alloc] initWithFrame:NSMakeRect(0, 0, 400, 2000)]; NSData *d = printed(v, i, YES); keep(d, folder, @"bars.pdf"); CGPDFDocumentRef p = opened(d); CHECK(CGPDFDocumentGetNumberOfPages(p) == 3 && v->_seen.count == 3 && v->_begun == 1 && v->_ended == 1);
  CHECK(shade(p, 1, 300, 20) == 0 && shade(p, 1, 300, 60) == 255 && shade(p, 1, 300, 741) >= 193 && shade(p, 1, 300, 745) == 0 && shade(p, 1, 40, 300) == 0 && shade(p, 1, 452, 300) == 0); CHECK(shade(p, 2, 300, 55) == shade(p, 1, 300, 741)); CHECK(shade(p, 3, 300, 600) < 80 && shade(p, 3, 300, 700) == 0); CGPDFDocumentRelease(p);
  i.dictionary[NSPrintAllPages] = @NO; i.dictionary[NSPrintFirstPage] = @2; i.dictionary[NSPrintLastPage] = @2; p = opened(printed(v, i, YES)); CHECK(CGPDFDocumentGetNumberOfPages(p) == 1 && shade(p, 1, 300, 55) > 185); CGPDFDocumentRelease(p); i.dictionary[NSPrintFirstPage] = @9; i.dictionary[NSPrintLastPage] = @9; CHECK(!printed(v, i, NO)); i.dictionary[NSPrintAllPages] = @YES;
  i.verticalPagination = NSPrintingPaginationModeFit; p = opened(printed(v, i, YES)); CHECK(CGPDFDocumentGetNumberOfPages(p) == 1 && shade(p, 1, 60, 55) == 255 && shade(p, 1, 60, 740) < 80 && shade(p, 1, 195, 300) == 0); CGPDFDocumentRelease(p); i.verticalPagination = NSPrintingPaginationModeAutomatic;
  p = opened(printed([[Slides alloc] initWithFrame:NSMakeRect(0, 0, 100, 250)], i, YES)); CHECK(CGPDFDocumentGetNumberOfPages(p) == 5 && shade(p, 3, 60, 60) == 255 && shade(p, 2, 60, 60) == 0); CGPDFDocumentRelease(p);
  // A copy of a part has its size and no margins.
  p = opened([v dataWithPDFInsideRect:NSMakeRect(0, 1900, 200, 100)]); CHECK(CGPDFDocumentGetNumberOfPages(p) == 1 && CGPDFPageGetBoxRect(CGPDFDocumentGetPage(p, 1), kCGPDFMediaBox).size.width == 200 && shade(p, 1, 180, 5) < 80); CGPDFDocumentRelease(p);
  NSTextView *t = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 300, 100)]; NSMutableString *s = [NSMutableString string]; for (int n = 1; n <= 120; n++) [s appendFormat:@"%d. Zwölf Boxkämpfer jagen Viktor quer über den großen Sylter Deich.\n", n]; t.string = s; d = printed(t, i, YES); keep(d, folder, @"text.pdf"); p = opened(d); size_t pages = CGPDFDocumentGetNumberOfPages(p); CHECK(pages >= 2 && pages <= 5);
  int ink = 0; for (int y = 50; y < 70; y++) for (int x = 50; x < 120; x += 1) if (y % 4 == 0) ink += shade(p, 2, x, y) == 0; CHECK(ink > 10); CGPDFDocumentRelease(p);
}
// With a desktop: the dialog, and what goes to the printer.
@interface Asks : NSObject <NSApplicationDelegate>
@end
@implementation Asks
- (void)applicationDidFinishLaunching:(NSNotification *)n {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 400, 500) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO]; w.title = @"Bericht"; w.contentView = [[Bars alloc] initWithFrame:NSMakeRect(0, 0, 400, 500)]; [w makeKeyAndOrderFront:nil]; [self performSelector:@selector(ask:) withObject:w afterDelay:1];
}
- (void)ask:(NSWindow *)w { NSPrintOperation *o = [NSPrintOperation printOperationWithView:w.contentView]; BOOL y = [o runOperation]; NSSize s = o.printInfo.paperSize; if (failures) printf("wrong context\n"); printf("printed %d copies %d paper %.0f x %.0f\n", y, [o.printInfo.dictionary[NSPrintCopies] intValue], s.width, s.height); fflush(stdout); [NSApp terminate:nil]; }
@end

// ---- The functions PM..., used the way Qt does

typedef struct { double h, v; } Resolution;
typedef struct { double top, left, bottom, right; } Edges;
OSStatus PMServerCreatePrinterList(void *, CFArrayRef *); void *PMPrinterCreateFromPrinterID(CFStringRef); CFStringRef PMPrinterGetID(void *); Boolean PMPrinterIsDefault(void *); OSStatus PMPrinterGetPaperList(void *, CFArrayRef *);
OSStatus PMPrinterSetOutputResolution(void *, void *, const Resolution *); OSStatus PMPrinterGetOutputResolution(void *, void *, Resolution *);
OSStatus PMPaperGetPPDPaperName(void *, CFStringRef *); OSStatus PMPaperGetWidth(void *, double *); OSStatus PMPaperGetHeight(void *, double *); OSStatus PMPaperCreateCustom(void *, CFStringRef, CFStringRef, double, double, const Edges *, void **);
OSStatus PMCreatePageFormatWithPMPaper(void **, void *); OSStatus PMCopyPageFormat(void *, void *); OSStatus PMGetPageFormatPaper(void *, void **); OSStatus PMSetOrientation(void *, UInt16, Boolean); OSStatus PMGetOrientation(void *, UInt16 *);
OSStatus PMSetCopies(void *, UInt32, Boolean); OSStatus PMSetFirstPage(void *, UInt32, Boolean); OSStatus PMSetLastPage(void *, UInt32, Boolean); OSStatus PMGetFirstPage(void *, UInt32 *); OSStatus PMGetLastPage(void *, UInt32 *); OSStatus PMPrintSettingsSetJobName(void *, CFStringRef);
OSStatus PMSessionValidatePageFormat(void *, void *, Boolean *); OSStatus PMSessionSetDestination(void *, void *, UInt16, CFStringRef, CFURLRef); OSStatus PMSessionGetDestinationType(void *, void *, UInt16 *);
OSStatus PMSessionBeginCGDocumentNoDialog(void *, void *, void *); OSStatus PMSessionBeginPageNoDialog(void *, void *, const Edges *); OSStatus PMSessionGetCGGraphicsContext(void *, CGContextRef *); OSStatus PMSessionEndPageNoDialog(void *); OSStatus PMSessionEndDocumentNoDialog(void *); OSStatus PMRelease(CFTypeRef);

static void session(const char *folder) {
  CFArrayRef list = NULL;
  CHECK(PMServerCreatePrinterList(NULL, &list) == 0 && CFArrayGetCount(list) == 1);
  void *printer = PMPrinterCreateFromPrinterID(PMPrinterGetID((void *)CFArrayGetValueAtIndex(list, 0)));
  CHECK(printer && PMPrinterIsDefault(printer)); CFRelease(list);
  CHECK(PMPrinterCreateFromPrinterID(CFSTR("another")) == NULL);
  CFArrayRef papers = NULL; void *a5 = NULL;
  CHECK(PMPrinterGetPaperList(printer, &papers) == 0 && CFArrayGetCount(papers) >= 5);
  for (CFIndex n = 0; n < CFArrayGetCount(papers); n++) { CFStringRef name; void *p = (void *)CFArrayGetValueAtIndex(papers, n); if (PMPaperGetPPDPaperName(p, &name) == 0 && CFEqual(name, CFSTR("A5"))) a5 = p; }
  CHECK(a5);

  // What the functions change is what NSPrintInfo says, and the other way round.
  NSPrintInfo *i = [[NSPrintInfo alloc] init];
  void *s = i.PMPrintSession, *set = i.PMPrintSettings, *f = i.PMPageFormat, *own = NULL, *paper = NULL; UInt16 way = 0; UInt32 first = 0, last = 0; double w = 0, h = 0;
  CHECK(s && set && f && s == i.PMPrintSession);
  CHECK(PMCreatePageFormatWithPMPaper(&own, a5) == 0 && PMSetOrientation(own, 2, false) == 0 && PMCopyPageFormat(own, f) == 0 && PMSessionValidatePageFormat(s, f, NULL) == 0); PMRelease(own);
  CHECK(fabs(i.paperSize.width - 595.28) < .1 && fabs(i.paperSize.height - 419.53) < .1 && i.orientation == NSPaperOrientationLandscape);
  CHECK(PMGetFirstPage(set, &first) == 0 && PMGetLastPage(set, &last) == 0 && first == 1 && last == INT_MAX);
  CHECK(PMSetFirstPage(set, 2, false) == 0 && PMSetLastPage(set, 3, false) == 0 && ![i.dictionary[NSPrintAllPages] boolValue] && [i.dictionary[NSPrintLastPage] intValue] == 3);
  CHECK(PMSetCopies(set, 4, false) == 0 && [i.dictionary[NSPrintCopies] intValue] == 4 && PMSetCopies(set, 0, false) != 0);
  i.orientation = NSPaperOrientationPortrait; CHECK(PMGetOrientation(f, &way) == 0 && way == 1);
  CHECK(PMGetPageFormatPaper(f, &paper) == 0 && PMPaperGetWidth(paper, &w) == 0 && PMPaperGetHeight(paper, &h) == 0 && fabs(w - 419.53) < .1 && fabs(h - 595.28) < .1);
  NSPrintInfo *other = [i copy]; CHECK(other.PMPrintSettings != set && PMSetCopies(other.PMPrintSettings, 1, false) == 0 && [i.dictionary[NSPrintCopies] intValue] == 4);
  Resolution r = {0, 0}; CHECK(PMPrinterGetOutputResolution(printer, set, &r) != 0); r.h = r.v = 300; CHECK(PMPrinterSetOutputResolution(printer, set, &r) == 0); r.h = 0; CHECK(PMPrinterGetOutputResolution(printer, set, &r) == 0 && r.h == 300);

  // Two pages into a file, on paper of the program's own size.
  Edges edges = {10, 10, 10, 10}; void *custom = NULL; CFStringRef name = NULL; CGContextRef c = NULL;
  CHECK(PMPaperCreateCustom(printer, CFSTR("Custom.1"), CFSTR("Card"), 200, 300, &edges, &custom) == 0 && PMPaperGetPPDPaperName(custom, &name) == 0 && CFStringGetLength(name) == 0);
  CHECK(PMCreatePageFormatWithPMPaper(&own, custom) == 0 && PMCopyPageFormat(own, f) == 0 && i.paperSize.width == 200); PMRelease(own); PMRelease(custom);
  NSString *file = [(folder ? @(folder) : NSTemporaryDirectory()) stringByAppendingPathComponent:@"session.pdf"]; [NSFileManager.defaultManager removeItemAtPath:file error:NULL];
  CHECK(PMSessionSetDestination(s, set, 2, CFSTR("application/pdf"), (__bridge CFURLRef)[NSURL fileURLWithPath:file]) == 0 && PMSessionGetDestinationType(s, set, &way) == 0 && way == 2 && [i.jobDisposition isEqualToString:NSPrintSaveJob]);
  PMPrintSettingsSetJobName(set, CFSTR("Karte")); CHECK(PMSessionGetCGGraphicsContext(s, &c) != 0 && !c);
  CHECK(PMSessionBeginCGDocumentNoDialog(s, set, f) == 0 && PMSessionBeginCGDocumentNoDialog(s, set, f) != 0);
  for (int n = 0; n < 2; n++) { CHECK(PMSessionBeginPageNoDialog(s, f, NULL) == 0 && PMSessionGetCGGraphicsContext(s, &c) == 0 && c); CGContextScaleCTM(c, 72 / 300., 72 / 300.); CGContextSetRGBFillColor(c, 1, 0, 0, 1); CGContextFillRect(c, CGRectMake(0, 0, n ? 400 : 100, 100)); if (!n) CHECK(PMSessionEndPageNoDialog(s) == 0); }
  CHECK(PMSessionEndPageNoDialog(s) == 0 && PMSessionEndPageNoDialog(s) != 0 && PMSessionEndDocumentNoDialog(s) == 0);
  CGPDFDocumentRef p = opened([NSData dataWithContentsOfFile:file]);
  CHECK(p && CGPDFDocumentGetNumberOfPages(p) == 2 && CGPDFPageGetBoxRect(CGPDFDocumentGetPage(p, 1), kCGPDFMediaBox).size.height == 300 && shade(p, 1, 20, 290) == 255 && shade(p, 1, 90, 290) == 0 && shade(p, 2, 90, 290) == 255 && shade(p, 2, 90, 270) == 0); CGPDFDocumentRelease(p);

  // Nothing goes to the printer without the dialog.
  CHECK(PMSessionSetDestination(s, set, 1, NULL, NULL) == 0 && PMSessionBeginCGDocumentNoDialog(s, set, f) == 0 && PMSessionBeginPageNoDialog(s, f, NULL) == 0 && PMSessionEndPageNoDialog(s) == 0 && PMSessionEndDocumentNoDialog(s) != 0);
  PMRelease(printer);
}

int main(int argc, char **argv) {
  @autoreleasepool { const char *folder = argc > 1 ? argv[1] : NULL; if (folder && !strcmp(folder, "window")) { NSApplication *a = NSApplication.sharedApplication; Asks *asks = [[Asks alloc] init]; a.delegate = asks; [a run]; return 0; }
    drawing(folder); views(folder); session(folder); printf("%d checks, %d failures\n", checks, failures); } return failures != 0;
}
