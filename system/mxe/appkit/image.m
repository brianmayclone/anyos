// Images, and the view that shows one. A picture is drawn with CoreGraphics;
// files are read by ImageIO.
#import "view.h"
#include <CoreGraphics/CGPDFDocument.h>
#include <objc/runtime.h>
#import "signs.h"
NAMED(NSImageHintCTM, "NSImageHintCTM") NAMED(NSImageHintInterpolation, "NSImageHintInterpolation") NAMED(NSImageHintUserInterfaceLayoutDirection, "NSImageHintUserInterfaceLayoutDirection")
NAMED(NSImageNameApplicationIcon, "NSApplicationIcon") NAMED(NSImageNameCaution, "NSCaution") NAMED(NSImageNameFolder, "NSFolder") NAMED(NSImageNameMultipleDocuments, "NSMultipleDocuments") NAMED(NSImageNameInfo, "NSInfo") NAMED(NSImageNameAdvanced, "NSAdvanced") NAMED(NSImageNamePreferencesGeneral, "NSPreferencesGeneral") NAMED(NSImageNameColorPanel, "NSColorPanel") NAMED(NSImageNameQuickLookTemplate, "NSQuickLookTemplate") NAMED(NSImageNameShareTemplate, "NSShareTemplate")
NAMED(NSImageNameStatusAvailable, "NSStatusAvailable") NAMED(NSImageNameStatusPartiallyAvailable, "NSStatusPartiallyAvailable") NAMED(NSImageNameStatusUnavailable, "NSStatusUnavailable") NAMED(NSImageNameStatusNone, "NSStatusNone") NAMED(NSImageNameAddTemplate, "NSAddTemplate") NAMED(NSImageNameRemoveTemplate, "NSRemoveTemplate") NAMED(NSImageNameMenuOnStateTemplate, "NSMenuCheckmark") NAMED(NSImageNameMenuMixedStateTemplate, "NSMenuMixedState") NAMED(NSImageNameGoLeftTemplate, "NSGoLeftTemplate") NAMED(NSImageNameGoRightTemplate, "NSGoRightTemplate") NAMED(NSImageNameStopProgressTemplate, "NSStopProgressTemplate")
static CGContextRef now(void) { return [[NSGraphicsContext currentContext] CGContext]; }

// The first page of a PDF file, which stays sharp in each size.
@implementation NSPDFImageRep { NSData *_data; CGPDFDocumentRef _file; NSInteger _page; }
+ (id)imageRepWithData:(NSData *)d { return [[[self alloc] initWithData:d] autorelease]; }
- (id)initWithData:(NSData *)d { if (!(self = [super init])) return nil; CGDataProviderRef p = d ? CGDataProviderCreateWithCFData((CFDataRef)d) : NULL; _file = CGPDFDocumentCreateWithProvider(p); CGDataProviderRelease(p); if (!CGPDFDocumentGetNumberOfPages(_file)) { [self release]; return nil; } _data = [d copy]; [self setAlpha:YES]; [self setSize:[self bounds].size]; return self; }
- (void)dealloc { [_data release]; CGPDFDocumentRelease(_file); [super dealloc]; } - (id)copyWithZone:(NSZone *)z { NSPDFImageRep *r = [super copyWithZone:z]; r->_data = [_data retain]; r->_file = CGPDFDocumentRetain(_file); r->_page = _page; return r; }
- (NSData *)PDFRepresentation { return _data; } - (NSInteger)pageCount { return (NSInteger)CGPDFDocumentGetNumberOfPages(_file); } - (NSInteger)currentPage { return _page; } - (void)setCurrentPage:(NSInteger)n { if (n >= 0 && n < [self pageCount]) _page = n; }
- (NSRect)bounds { return CGPDFPageGetBoxRect(CGPDFDocumentGetPage(_file, (size_t)_page + 1), kCGPDFCropBox); }
- (BOOL)draw { CGContextRef c = now(); NSRect b = [self bounds]; NSSize s = [self size]; if (!c || NSIsEmptyRect(b)) return NO; CGContextSaveGState(c); CGContextScaleCTM(c, s.width / b.size.width, s.height / b.size.height); CGContextTranslateCTM(c, -b.origin.x, -b.origin.y); CGContextDrawPDFPage(c, CGPDFDocumentGetPage(_file, (size_t)_page + 1)); CGContextRestoreGState(c); return YES; }
@end
static NSArray *data_reps(NSData *d) { if ([d length] > 8 && !memcmp([d bytes], "%PDF-", 5)) { id r = [NSPDFImageRep imageRepWithData:d]; return r ? [NSArray arrayWithObject:r] : nil; } return [NSBitmapImageRep imageRepsWithData:d]; }

@implementation NSImageRep
@synthesize size = _size, pixelsWide = _wide, pixelsHigh = _high, bitsPerSample = _bits, alpha = _alpha, opaque = _opaque, colorSpaceName = _space;
- (void)dealloc { [_space release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSImageRep *r = [[[self class] alloc] init]; r->_size = _size; r->_wide = _wide; r->_high = _high; r->_bits = _bits; r->_alpha = _alpha; r->_opaque = _opaque; r->_space = [_space copy]; return r; }
- (BOOL)draw { return NO; }
- (BOOL)drawAtPoint:(NSPoint)p { return [self drawInRect:NSMakeRect(p.x, p.y, _size.width, _size.height)]; }
- (BOOL)drawInRect:(NSRect)r { CGContextRef c = now(); if (!c || !_size.width || !_size.height) return NO; CGContextSaveGState(c); CGContextTranslateCTM(c, r.origin.x, r.origin.y); CGContextScaleCTM(c, r.size.width / _size.width, r.size.height / _size.height); BOOL y = [self draw]; CGContextRestoreGState(c); return y; }
// A picture of whatever the subclass draws.
- (CGImageRef)CGImageForProposedRect:(NSRect *)r context:(NSGraphicsContext *)g hints:(NSDictionary *)h {
  NSSize s = r ? r->size : _size; size_t w = (size_t)ceil(s.width), t = (size_t)ceil(s.height); if (!w || !t || w > 16384 || t > 16384) return NULL; CGColorSpaceRef k = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(NULL, w, t, 8, 0, k, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(k); if (!c) return NULL;
  [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:NO]]; @try { [self drawInRect:NSMakeRect(0, 0, w, t)]; } @finally { [NSGraphicsContext restoreGraphicsState]; } CGImageRef i = CGBitmapContextCreateImage(c); CGContextRelease(c); return (CGImageRef)[(id)i autorelease];
}
+ (NSArray *)imageRepsWithContentsOfFile:(NSString *)p { NSData *d = p ? [NSData dataWithContentsOfFile:p] : nil; return d ? data_reps(d) : nil; }
+ (NSArray *)imageRepsWithContentsOfURL:(NSURL *)u { NSData *d = u ? [NSData dataWithContentsOfURL:u] : nil; return d ? data_reps(d) : nil; }
@end

// Either a finished picture, or memory that the program writes to.
@implementation NSBitmapImageRep { CGImageRef _image; unsigned char *_data; BOOL _own; NSInteger _row, _depth, _samples; NSBitmapFormat _format; }
- (void)dealloc { CGImageRelease(_image); if (_own) free(_data); [super dealloc]; }
- (id)initWithCGImage:(CGImageRef)i { if (!i) { [self release]; return nil; } if ((self = [super init])) { _image = CGImageRetain(i); NSInteger w = (NSInteger)CGImageGetWidth(i), h = (NSInteger)CGImageGetHeight(i); CGImageAlphaInfo a = CGImageGetAlphaInfo(i); [self setPixelsWide:w]; [self setPixelsHigh:h]; [self setSize:NSMakeSize(w, h)]; [self setBitsPerSample:(NSInteger)CGImageGetBitsPerComponent(i)]; [self setAlpha:a != kCGImageAlphaNone && a != kCGImageAlphaNoneSkipFirst && a != kCGImageAlphaNoneSkipLast]; [self setColorSpaceName:NSCalibratedRGBColorSpace]; _row = (NSInteger)CGImageGetBytesPerRow(i); _depth = (NSInteger)CGImageGetBitsPerPixel(i); _samples = [self hasAlpha] ? 4 : 3; } return self; }
+ (NSArray *)imageRepsWithData:(NSData *)d {
  CGImageSourceRef s = d ? CGImageSourceCreateWithData((CFDataRef)d, NULL) : NULL; if (!s) return nil; NSMutableArray *a = [NSMutableArray array]; for (size_t i = 0; i < CGImageSourceGetCount(s); i++) { CGImageRef m = CGImageSourceCreateImageAtIndex(s, i, NULL); if (!m) continue; NSBitmapImageRep *r = [[self alloc] initWithCGImage:m]; NSDictionary *k = [(NSDictionary *)CGImageSourceCopyPropertiesAtIndex(s, i, NULL) autorelease]; double dots = [[k objectForKey:(id)kCGImagePropertyDPIWidth] doubleValue];
    if (dots > 0) [r setSize:NSMakeSize([r pixelsWide] * 72 / dots, [r pixelsHigh] * 72 / dots)]; [a addObject:r]; [r release]; CGImageRelease(m); } CFRelease(s); return [a count] ? a : nil;
}
+ (id)imageRepWithData:(NSData *)d { return [[[self alloc] initWithData:d] autorelease]; }
- (id)initWithData:(NSData *)d { NSBitmapImageRep *r = [[NSBitmapImageRep imageRepsWithData:d] firstObject]; return [self initWithCGImage:r ? r->_image : NULL]; }
- (id)initWithBitmapDataPlanes:(unsigned char **)p pixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h bitsPerSample:(NSInteger)b samplesPerPixel:(NSInteger)s hasAlpha:(BOOL)a isPlanar:(BOOL)planar colorSpaceName:(NSString *)n bytesPerRow:(NSInteger)row bitsPerPixel:(NSInteger)bpp { return [self initWithBitmapDataPlanes:p pixelsWide:w pixelsHigh:h bitsPerSample:b samplesPerPixel:s hasAlpha:a isPlanar:planar colorSpaceName:n bitmapFormat:0 bytesPerRow:row bitsPerPixel:bpp]; }
- (id)initWithBitmapDataPlanes:(unsigned char **)p pixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h bitsPerSample:(NSInteger)b samplesPerPixel:(NSInteger)s hasAlpha:(BOOL)a isPlanar:(BOOL)planar colorSpaceName:(NSString *)n bitmapFormat:(NSBitmapFormat)f bytesPerRow:(NSInteger)row bitsPerPixel:(NSInteger)bpp {
  if (!bpp) bpp = b * s; if (!row) row = (w * bpp + 7) / 8; if (w < 1 || h < 1 || w > 32768 || h > 32768 || (b != 8 && b != 16) || s < 1 || s > 4 || (a && s != 2 && s != 4) || (!a && s != 1 && s != 3) || (planar && s > 1) || bpp < b * s || bpp > 64 || row < (w * bpp + 7) / 8) { NSLog(@"NSBitmapImageRep: %ld x %ld with %ld samples of %ld bits, alpha %d, planar %d, %ld bits a pixel and %ld bytes a row is not supported", (long)w, (long)h, (long)s, (long)b, a, planar, (long)bpp, (long)row); [self release]; return nil; }
  if (!(self = [super init])) return nil; [self setPixelsWide:w]; [self setPixelsHigh:h]; [self setSize:NSMakeSize(w, h)]; [self setBitsPerSample:b]; [self setAlpha:a]; [self setColorSpaceName:n]; _row = row; _depth = bpp; _samples = s; _format = f; _data = p ? p[0] : NULL; if (!_data) { _data = calloc((size_t)h, (size_t)row); _own = YES; } return self;
}
- (id)copyWithZone:(NSZone *)z { NSBitmapImageRep *r = [super copyWithZone:z]; r->_image = CGImageRetain(_image); r->_row = _row; r->_depth = _depth; r->_samples = _samples; r->_format = _format; if (_data) { size_t n = (size_t)_row * (size_t)[self pixelsHigh]; r->_data = malloc(n); memcpy(r->_data, _data, n); r->_own = YES; } return r; }
- (NSInteger)bytesPerRow { return _row; } - (NSInteger)bitsPerPixel { return _depth; } - (NSInteger)samplesPerPixel { return _samples; } - (NSBitmapFormat)bitmapFormat { return _format; }
- (CGBitmapInfo)_layout { BOOL first = _format & NSBitmapFormatAlphaFirst; return [self hasAlpha] ? (_format & NSBitmapFormatAlphaNonpremultiplied ? (first ? kCGImageAlphaFirst : kCGImageAlphaLast) : first ? kCGImageAlphaPremultipliedFirst : kCGImageAlphaPremultipliedLast) : _depth > [self bitsPerSample] * _samples ? (first ? kCGImageAlphaNoneSkipFirst : kCGImageAlphaNoneSkipLast) : kCGImageAlphaNone; }
// The program can change its memory at any time, so each picture is a copy.
- (CGImageRef)CGImage {
  if (!_data) return _image; CFDataRef d = CFDataCreate(NULL, _data, _row * [self pixelsHigh]); CGDataProviderRef p = CGDataProviderCreateWithCFData(d); CFRelease(d); CGColorSpaceRef s = _samples < 3 ? CGColorSpaceCreateDeviceGray() : CGColorSpaceCreateDeviceRGB();
  CGImageRef i = CGImageCreate((size_t)[self pixelsWide], (size_t)[self pixelsHigh], (size_t)[self bitsPerSample], (size_t)_depth, (size_t)_row, s, [self _layout] | ([self bitsPerSample] == 16 ? kCGBitmapByteOrder16Little : 0), p, NULL, true, kCGRenderingIntentDefault); CGColorSpaceRelease(s); CGDataProviderRelease(p); return (CGImageRef)[(id)i autorelease];
}
- (unsigned char *)bitmapData {
  if (_data) return _data; size_t w = (size_t)[self pixelsWide], h = (size_t)[self pixelsHigh]; _data = calloc(h, w * 4); _own = YES; _row = (NSInteger)w * 4; _depth = 32; _samples = 4; _format = 0; [self setBitsPerSample:8]; [self setAlpha:YES];
  CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(_data, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedLast); CGColorSpaceRelease(s); CGContextDrawImage(c, CGRectMake(0, 0, w, h), _image); CGContextRelease(c); return _data;
}
- (NSColor *)colorAtX:(NSInteger)x y:(NSInteger)y {
  if (x < 0 || y < 0 || x >= [self pixelsWide] || y >= [self pixelsHigh]) return nil; uint32_t v = 0; CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(&v, 1, 1, 8, 4, s, kCGImageAlphaPremultipliedLast); CGColorSpaceRelease(s); CGContextSetInterpolationQuality(c, kCGInterpolationNone); CGContextDrawImage(c, CGRectMake(-x, y + 1 - [self pixelsHigh], [self pixelsWide], [self pixelsHigh]), [self CGImage]); CGContextRelease(c);
  CGFloat a = (v >> 24) / 255.; return a ? [NSColor colorWithDeviceRed:fmin(1, (v & 255) / 255. / a) green:fmin(1, (v >> 8 & 255) / 255. / a) blue:fmin(1, (v >> 16 & 255) / 255. / a) alpha:a] : [NSColor colorWithDeviceRed:0 green:0 blue:0 alpha:0];
}
- (CGImageRef)CGImageForProposedRect:(NSRect *)r context:(NSGraphicsContext *)g hints:(NSDictionary *)h { return [self CGImage]; }
- (NSData *)representationUsingType:(NSBitmapImageFileType)t properties:(NSDictionary *)p {
  CFStringRef name = t == NSBitmapImageFileTypePNG ? CFSTR("public.png") : t == NSBitmapImageFileTypeTIFF ? CFSTR("public.tiff") : NULL; CGImageRef i = name ? [self CGImage] : NULL; if (!i) return nil;
  NSMutableData *d = [NSMutableData data]; CGImageDestinationRef to = CGImageDestinationCreateWithData((CFMutableDataRef)d, name, 1, NULL); CGImageDestinationAddImage(to, i, NULL); BOOL good = CGImageDestinationFinalize(to); CFRelease(to); return good ? d : nil;
}
- (NSData *)TIFFRepresentation { return [self representationUsingType:NSBitmapImageFileTypeTIFF properties:@{}]; }
- (BOOL)draw { NSSize s = [self size]; return [self drawInRect:NSMakeRect(0, 0, s.width, s.height)]; }
- (BOOL)drawInRect:(NSRect)r { CGContextRef c = now(); CGImageRef i = [self CGImage]; if (!c || !i) return NO; CGContextDrawImage(c, r, i); return YES; }
@end
@implementation NSGraphicsContext (NSImages)
+ (NSGraphicsContext *)graphicsContextWithBitmapImageRep:(NSBitmapImageRep *)r { unsigned char *b = [r bitmapData]; if (!b) return nil; CGColorSpaceRef s = [r samplesPerPixel] < 3 ? CGColorSpaceCreateDeviceGray() : CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(b, (size_t)[r pixelsWide], (size_t)[r pixelsHigh], (size_t)[r bitsPerSample], (size_t)[r bytesPerRow], s, [r _layout]); CGColorSpaceRelease(s); if (!c) return nil; objc_setAssociatedObject((id)c, @selector(bitmapData), r, OBJC_ASSOCIATION_RETAIN); NSGraphicsContext *g = [self graphicsContextWithCGContext:c flipped:NO]; CGContextRelease(c); return g; }
@end

// What a block of the program draws.
@interface MXEBlockRep : NSImageRep { @public BOOL (^_block)(NSRect); BOOL _flipped; }
@end
@implementation MXEBlockRep
- (void)dealloc { [_block release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { MXEBlockRep *r = [super copyWithZone:z]; r->_block = [_block copy]; r->_flipped = _flipped; return r; }
- (BOOL)draw {
  CGContextRef c = now(); if (!c) return NO; NSSize s = [self size]; if (_flipped) { CGContextTranslateCTM(c, 0, s.height); CGContextScaleCTM(c, 1, -1); }
  [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:_flipped]]; BOOL y = NO; @try { y = _block(NSMakeRect(0, 0, s.width, s.height)); } @finally { [NSGraphicsContext restoreGraphicsState]; } return y;
}
@end

@implementation NSImage { NSMutableArray *_reps; NSString *_name; NSSize _size; NSBitmapImageRep *_canvas; BOOL _first; }
@synthesize template = _template, flipped = _flipped, accessibilityDescription = _words, backgroundColor = _back, capInsets = _caps, resizingMode = _mode;
static NSMutableDictionary *names(void) { static NSMutableDictionary *n; static dispatch_once_t once; dispatch_once(&once, ^{ n = [[NSMutableDictionary alloc] init]; }); return n; }
- (id)init { return [self initWithSize:NSZeroSize]; } - (id)initWithSize:(NSSize)s { if ((self = [super init])) { _reps = [[NSMutableArray alloc] init]; _size = s; } return self; }
- (void)dealloc { [_reps release]; [_name release]; [_canvas release]; [_words release]; [_back release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSImage *i = [[[self class] alloc] initWithSize:_size]; for (NSImageRep *r in _reps) { NSImageRep *k = [r copy]; [i->_reps addObject:k]; [k release]; } i->_cachedSeparately = _cachedSeparately; i->_template = _template; i->_flipped = _flipped; i->_first = _first; i->_caps = _caps; i->_mode = _mode; i->_words = [_words copy]; i->_back = [_back copy]; return i; }
- (id)_with:(NSArray *)r { if (![r count]) { [self release]; return nil; } if ((self = [self initWithSize:NSZeroSize])) [_reps addObjectsFromArray:r]; return self; }
- (id)initWithData:(NSData *)d { return [self _with:data_reps(d)]; }
- (id)initWithContentsOfURL:(NSURL *)u { return [u isFileURL] ? [self initWithContentsOfFile:[u path]] : [self initWithData:[NSData dataWithContentsOfURL:u]]; }
// "name@2x.png" holds the same picture with twice the pixels.
static NSArray *reps_of(NSString *p) {
  if (!p) return nil; NSMutableArray *a = [NSMutableArray array]; NSString *e = [p pathExtension], *n = [p stringByDeletingPathExtension]; BOOL twice = [n hasSuffix:@"@2x"];
  for (NSImageRep *r in [NSImageRep imageRepsWithContentsOfFile:p]) { if (twice) [r setSize:NSMakeSize([r pixelsWide] / 2., [r pixelsHigh] / 2.)]; [a addObject:r]; }
  if (!twice && [a count] == 1) for (NSImageRep *r in [NSImageRep imageRepsWithContentsOfFile:[[n stringByAppendingString:@"@2x"] stringByAppendingPathExtension:e]]) { [r setSize:[(NSImageRep *)[a objectAtIndex:0] size]]; [a addObject:r]; } return a;
}
- (id)initWithContentsOfFile:(NSString *)p { return [self _with:reps_of(p)]; } - (id)initByReferencingFile:(NSString *)p { if ((self = [self initWithSize:NSZeroSize])) [_reps addObjectsFromArray:reps_of(p) ? reps_of(p) : [NSArray array]]; return self; }
- (id)initWithCGImage:(CGImageRef)i size:(NSSize)s { if ((self = [self initWithSize:s]) && i) { NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithCGImage:i]; if (s.width > 0 && s.height > 0) [r setSize:s]; [_reps addObject:r]; [r release]; } return self; }
+ (id)imageWithSize:(NSSize)s flipped:(BOOL)f drawingHandler:(BOOL (^)(NSRect))b { NSImage *i = [[[self alloc] initWithSize:s] autorelease]; MXEBlockRep *r = [[MXEBlockRep alloc] init]; r->_block = [b copy]; r->_flipped = f; [r setSize:s]; [i->_reps addObject:r]; [r release]; return i; }
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeSize:[self size] forKey:@"NSSize"]; if (_name) [c encodeObject:_name forKey:@"NSName"]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [self initWithSize:[c containsValueForKey:@"NSSize"] ? [c decodeSizeForKey:@"NSSize"] : NSZeroSize])) { NSImage *i = [NSImage imageNamed:[c decodeObjectForKey:@"NSName"]]; if (i) [_reps setArray:i->_reps]; } return self; }

// ---- Names
static BOOL line(NSRect r, const CGFloat *p, int n) { CGContextRef c = now(); CGContextSetStrokeColorWithColor(c, [[NSColor blackColor] CGColor]); CGContextSetLineWidth(c, r.size.width * .12); CGContextSetLineCap(c, kCGLineCapRound); CGContextSetLineJoin(c, kCGLineJoinRound); for (int i = 0; i < n; i++) { CGFloat x = p[i * 3 + 1] * r.size.width, y = p[i * 3 + 2] * r.size.height; if (p[i * 3]) CGContextAddLineToPoint(c, x, y); else CGContextMoveToPoint(c, x, y); } CGContextStrokePath(c); return YES; }
// Simple signs of our own; the names are those that programs ask for.
static NSImage *sign(NSString *n) {
  static const struct { const char *name; int count; CGFloat p[12]; } signs[] = {{"NSAddTemplate", 4, {0, .5, .15, 1, .5, .85, 0, .15, .5, 1, .85, .5}}, {"NSRemoveTemplate", 2, {0, .15, .5, 1, .85, .5}}, {"NSMenuMixedState", 2, {0, .2, .5, 1, .8, .5}}, {"NSMenuCheckmark", 3, {0, .15, .5, 1, .4, .22, 1, .85, .8}}, {"NSAscendingSortIndicator", 3, {0, .2, .35, 1, .5, .65, 1, .8, .35}}, {"NSDescendingSortIndicator", 3, {0, .2, .65, 1, .5, .35, 1, .8, .65}}, {"NSGoLeftTemplate", 3, {0, .65, .15, 1, .3, .5, 1, .65, .85}}, {"NSGoRightTemplate", 3, {0, .35, .15, 1, .7, .5, 1, .35, .85}}, {"NSStopProgressTemplate", 4, {0, .2, .2, 1, .8, .8, 0, .2, .8, 1, .8, .2}}};
  static const struct { const char *name; CGFloat c[3]; } dots[] = {{"NSStatusAvailable", {.2, .75, .3}}, {"NSStatusPartiallyAvailable", {.95, .7, .1}}, {"NSStatusUnavailable", {.9, .25, .2}}, {"NSStatusNone", {.6, .6, .6}}}; const char *u = [n UTF8String];
  for (size_t i = 0; i < sizeof signs / sizeof *signs; i++) if (!strcmp(u, signs[i].name)) { const CGFloat *p = signs[i].p; int k = signs[i].count; NSImage *m = [NSImage imageWithSize:NSMakeSize(12, 12) flipped:NO drawingHandler:^(NSRect r) { return line(r, p, k); }]; [m setTemplate:YES]; return m; }
  for (size_t i = 0; i < sizeof dots / sizeof *dots; i++) if (!strcmp(u, dots[i].name)) { const CGFloat *k = dots[i].c; return [NSImage imageWithSize:NSMakeSize(16, 16) flipped:NO drawingHandler:^(NSRect r) { CGContextRef c = now(); CGContextSetRGBFillColor(c, k[0], k[1], k[2], 1); CGContextFillEllipseInRect(c, NSInsetRect(r, 3, 3)); return YES; }]; }
  return nil;
}
static NSImage *file(NSBundle *b, NSString *n) {
  NSString *e = [n pathExtension]; NSArray *types = [NSArray arrayWithObjects:@"png", @"icns", @"jpg", @"jpeg", @"gif", @"webp", @"bmp", @"ico", @"pdf", @"tiff", @"tif", nil]; NSString *p = [types containsObject:[e lowercaseString]] ? [b pathForResource:[n stringByDeletingPathExtension] ofType:e] : nil;
  for (NSString *t in types) { if (p) break; p = [b pathForResource:n ofType:t]; if (!p) p = [b pathForResource:[n stringByAppendingString:@"@2x"] ofType:t]; } return p ? [[[NSImage alloc] initWithContentsOfFile:p] autorelease] : nil;
}
// Most programs keep their pictures in one catalog.
extern uint32_t *mxe_catalog_picture(const void *data, size_t n, const char *name, int scale, uint32_t *out);
static void release_pixels(void *info, const void *data, size_t n) { free((void *)data); }
NSData *asset_catalog(NSBundle *b) {
  static char key; NSData *d; @synchronized(b) { d = objc_getAssociatedObject(b, &key); if (!d) { NSString *p = [b pathForResource:@"Assets" ofType:@"car"]; d = p ? [NSData dataWithContentsOfFile:p] : nil; if (!d) d = [NSData data]; objc_setAssociatedObject(b, &key, d, OBJC_ASSOCIATION_RETAIN); } } return d;
}
static NSImage *from_catalog(NSBundle *b, NSString *n) {
  NSData *d = asset_catalog(b); if (![d length]) return nil; NSImage *i = nil;
  for (int k = 1; k <= 3; k++) {
    uint32_t f[3], *px = mxe_catalog_picture([d bytes], [d length], [n UTF8String], k, f); if (!px) continue; size_t bytes = (size_t)f[0] * f[1] * 4; CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); CGDataProviderRef p = CGDataProviderCreateWithData(NULL, px, bytes, release_pixels); CGImageRef m = CGImageCreate(f[0], f[1], 8, 32, f[0] * 4, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little, p, NULL, true, kCGRenderingIntentDefault); CGDataProviderRelease(p); CGColorSpaceRelease(s); if (!m) continue;
    NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithCGImage:m]; CGImageRelease(m); [r setSize:NSMakeSize(f[0] / (double)k, f[1] / (double)k)]; if (!i) i = [[[NSImage alloc] initWithSize:[r size]] autorelease]; [i addRepresentation:r]; [r release]; if (f[2]) [i setTemplate:YES];
  }
  return i;
}
+ (NSImage *)imageNamed:(NSString *)n {
  if (![n length]) return nil; NSBundle *b = [NSBundle mainBundle]; NSMutableDictionary *d = names(); @synchronized(d) {
    NSImage *i = [d objectForKey:n]; if (i) return [[i retain] autorelease]; if ([n isEqual:NSImageNameApplicationIcon]) { NSString *k = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleIconFile"]; i = [k length] ? file(b, k) : nil; } else i = file(b, n); if (!i) i = from_catalog(b, n); if (!i) i = sign(n); if (!i && [n isEqual:@"NSShareTemplate"]) i = [self imageWithSystemSymbolName:@"square.and.arrow.up" accessibilityDescription:nil]; if (!i && [n isEqual:@"NSActionTemplate"]) i = [self imageWithSystemSymbolName:@"gearshape" accessibilityDescription:nil]; if (!i && [n isEqual:@"NSQuickLookTemplate"]) i = [self imageWithSystemSymbolName:@"eye" accessibilityDescription:nil]; if (!i && [n isEqual:NSImageNameCaution]) i = MXESign('caut'); if (!i && [n isEqual:@"NSFolder"]) i = [[NSWorkspace sharedWorkspace] iconForFileType:@"public.folder"];
    if (!i) { if (getenv("MXE_DEBUG")) NSLog(@"no image %@", n); return nil; } if ([[n stringByDeletingPathExtension] hasSuffix:@"Template"]) [i setTemplate:YES]; i->_name = [n copy]; [d setObject:i forKey:n]; return [[i retain] autorelease]; }
}
// Symbols are pictures of anyOS with a similar meaning, see symbols.txt.
extern const unsigned char mxe_symbols[];
+ (id)imageWithSystemSymbolName:(NSString *)n accessibilityDescription:(NSString *)w {
  uint32_t count; memcpy(&count, mxe_symbols, 4); const char *want = [n UTF8String]; NSMutableDictionary *d = names(); if (!want) return nil; NSString *key = [@"symbol:" stringByAppendingString:n];
  @synchronized(d) { NSImage *i = [d objectForKey:key]; if (i) return [[i copy] autorelease]; for (uint32_t k = 0; k < count; k++) if (!strncmp(want, (const char *)mxe_symbols + 4 + 64 * k, 64)) {
    const unsigned char *a = mxe_symbols + 4 + 64 * count + 1024 * k; uint32_t pixels[1024]; for (int p = 0; p < 1024; p++) pixels[p] = (uint32_t)a[p] << 24; CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(pixels, 32, 32, 8, 128, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(s); CGImageRef m = c ? CGBitmapContextCreateImage(c) : NULL; if (c) CGContextRelease(c); if (!m) return nil;
    i = [[[NSImage alloc] initWithCGImage:m size:NSMakeSize(16, 16)] autorelease]; CGImageRelease(m); [i setTemplate:YES]; [d setObject:i forKey:key]; return [[i copy] autorelease]; } }
  if (getenv("MXE_DEBUG")) NSLog(@"no symbol %@", n); return nil;
}
- (NSImage *)imageWithSymbolConfiguration:(id)c { return self; }
- (NSString *)name { return _name; }
- (BOOL)setName:(NSString *)n { NSMutableDictionary *d = names(); @synchronized(d) { if (n && [d objectForKey:n] && [d objectForKey:n] != self) return NO; [self retain]; if (_name && [d objectForKey:_name] == self) [d removeObjectForKey:_name]; [_name release]; _name = [n copy]; if (n) [d setObject:self forKey:n]; [self release]; return YES; } }
+ (NSArray *)imageTypes { return [(NSArray *)CGImageSourceCopyTypeIdentifiers() autorelease]; } + (NSArray *)imageUnfilteredTypes { return [self imageTypes]; }

// ---- Representations
// Without a size of its own an image is as large as its largest picture.
- (NSSize)size { if (_size.width > 0 && _size.height > 0) return _size; if (_first && [_reps count]) return [[_reps objectAtIndex:0] size]; NSSize s = NSZeroSize; for (NSImageRep *r in _reps) if ([r size].width > s.width) s = [r size]; return s; }
- (void)setSize:(NSSize)s { _size = s; } - (BOOL)isValid { return [_reps count] > 0; } - (void)recache { }
- (NSArray *)representations { return [[_reps copy] autorelease]; } // Without a size of its own an image has that of the first picture it gets. The others show the same with more pixels.
- (void)addRepresentation:(NSImageRep *)r { if (!r) return; if (![_reps count] && !(_size.width > 0 && _size.height > 0)) _first = YES; [_reps addObject:r]; } - (void)addRepresentations:(NSArray *)r { for (NSImageRep *o in r) [self addRepresentation:o]; } - (void)removeRepresentation:(NSImageRep *)r { [_reps removeObjectIdenticalTo:r]; }
// The smallest picture with enough pixels, or else the largest.
- (NSImageRep *)_best:(CGFloat)w { NSImageRep *b = nil; for (NSImageRep *r in _reps) { if ([r isKindOfClass:[MXEBlockRep class]] || [r isKindOfClass:[NSPDFImageRep class]]) return r; if (!b) { b = r; continue; } NSInteger p = [r pixelsWide], q = [b pixelsWide]; if (q + .5 < w ? p > q : p + .5 >= w && p < q) b = r; } return b; }
static CGFloat pixels(NSRect r, NSGraphicsContext *g) { CGContextRef c = [g CGContext]; if (!c) return r.size.width; CGSize s = CGContextConvertSizeToDeviceSpace(c, CGSizeMake(r.size.width, 0)); return hypot(s.width, s.height); }
- (NSImageRep *)bestRepresentationForRect:(NSRect)r context:(NSGraphicsContext *)c hints:(NSDictionary *)h { return [self _best:pixels(r, c ? c : [NSGraphicsContext currentContext])]; }
- (CGImageRef)CGImageForProposedRect:(NSRect *)r context:(NSGraphicsContext *)c hints:(NSDictionary *)h { NSRect a = {NSZeroPoint, [self size]}; if (r) a = *r; return [[self bestRepresentationForRect:a context:c hints:h] CGImageForProposedRect:&a context:c hints:h]; }

// ---- Drawing into it
- (void)lockFocus { [self lockFocusFlipped:NO]; }
- (void)lockFocusFlipped:(BOOL)f {
  NSSize s = [self size]; CGFloat k = MAX(1, display.scale / 100.); NSInteger w = (NSInteger)ceil(s.width * k), h = (NSInteger)ceil(s.height * k); if (w < 1 || h < 1) [NSException raise:@"NSImageCacheException" format:@"An image without a size cannot be drawn into."];
  NSBitmapImageRep *b = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0]; if (!b) return; [b setSize:s]; NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:b]; CGContextRef c = [g CGContext]; CGContextScaleCTM(c, w / s.width, h / s.height);
  [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:g]; [self drawInRect:NSMakeRect(0, 0, s.width, s.height)]; if (f) { CGContextTranslateCTM(c, 0, s.height); CGContextScaleCTM(c, 1, -1); [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:YES]]; } [_canvas release]; _canvas = b;
}
- (void)unlockFocus { if (!_canvas) return; [NSGraphicsContext restoreGraphicsState]; [_reps removeAllObjects]; [_reps addObject:_canvas]; [_canvas release]; _canvas = nil; }

// ---- Drawing
- (void)drawInRect:(NSRect)r { [self drawInRect:r fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil]; }
- (void)drawAtPoint:(NSPoint)p fromRect:(NSRect)f operation:(NSCompositingOperation)o fraction:(CGFloat)a { NSSize s = NSIsEmptyRect(f) ? [self size] : f.size; [self drawInRect:NSMakeRect(p.x, p.y, s.width, s.height) fromRect:f operation:o fraction:a]; }
- (void)drawInRect:(NSRect)r fromRect:(NSRect)f operation:(NSCompositingOperation)o fraction:(CGFloat)a { [self drawInRect:r fromRect:f operation:o fraction:a respectFlipped:NO hints:nil]; }
- (void)drawInRect:(NSRect)r fromRect:(NSRect)f operation:(NSCompositingOperation)o fraction:(CGFloat)a respectFlipped:(BOOL)y hints:(NSDictionary *)h {
  NSGraphicsContext *g = [NSGraphicsContext currentContext]; CGContextRef c = [g CGContext]; NSSize s = [self size]; if (!c || s.width <= 0 || s.height <= 0) return; if (NSIsEmptyRect(r)) r.size = NSIsEmptyRect(f) ? s : f.size; if (NSIsEmptyRect(f)) f = (NSRect){NSZeroPoint, s};
  NSSize whole = {s.width * r.size.width / f.size.width, s.height * r.size.height / f.size.height}; NSImageRep *b = [self _best:pixels((NSRect){NSZeroPoint, whole}, g)]; if (!b) return; [g saveGraphicsState]; NSCompositingOperation before = [g compositingOperation]; [g setCompositingOperation:o]; CGContextSetAlpha(c, a); CGContextTranslateCTM(c, r.origin.x, r.origin.y); if (y && [g isFlipped]) { CGContextTranslateCTM(c, 0, r.size.height); CGContextScaleCTM(c, 1, -1); }
  CGRect to = {{0, 0}, r.size}; CGContextClipToRect(c, to); BOOL layer = ![b isKindOfClass:[NSBitmapImageRep class]]; if (layer) CGContextBeginTransparencyLayer(c, NULL); if (_back) { CGContextSetFillColorWithColor(c, [_back CGColor]); CGContextFillRect(c, to); }
  NSRect at = {{-f.origin.x * r.size.width / f.size.width, -f.origin.y * r.size.height / f.size.height}, whole}; NSEdgeInsets e = _caps; CGImageRef i = !layer && (e.left || e.right || e.top || e.bottom) && NSEqualSizes(f.size, s) ? [(NSBitmapImageRep *)b CGImage] : NULL;
  if (!i) [b drawInRect:at]; else {
    // The edges keep their size, the middle fills the rest.
    CGFloat kx = CGImageGetWidth(i) / s.width, ky = CGImageGetHeight(i) / s.height, X[4] = {0, e.left, s.width - e.right, s.width}, Y[4] = {0, e.bottom, s.height - e.top, s.height}, U[4] = {0, e.left, whole.width - e.right, whole.width}, V[4] = {0, e.bottom, whole.height - e.top, whole.height};
    for (int m = 0; m < 3; m++) for (int n = 0; n < 3; n++) { CGRect q = {{U[m], V[n]}, {U[m + 1] - U[m], V[n + 1] - V[n]}}; if (q.size.width <= 0 || q.size.height <= 0) continue; CGImageRef k = CGImageCreateWithImageInRect(i, CGRectMake(X[m] * kx, (s.height - Y[n + 1]) * ky, (X[m + 1] - X[m]) * kx, (Y[n + 1] - Y[n]) * ky)); if (k) CGContextDrawImage(c, q, k); CGImageRelease(k); }
  }
  if (layer) CGContextEndTransparencyLayer(c); [g setCompositingOperation:before]; [g restoreGraphicsState];
}
@end

@implementation NSImageView { NSImage *_image; NSImageScaling _scaling; NSImageAlignment _place; NSImageFrameStyle _look; NSColor *_tint; BOOL _editable; }
@synthesize animates = _animates, allowsCutCopyPaste = _pastes;
+ (id)imageViewWithImage:(NSImage *)i { NSSize s = [i size]; NSImageView *v = [[[self alloc] initWithFrame:NSMakeRect(0, 0, s.width, s.height)] autorelease]; [v setImage:i]; return v; }
- (void)dealloc { [_image release]; [_tint release]; [super dealloc]; }
#define SHOWN(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; [self setNeedsDisplay:YES]; }
SHOWN(NSImageScaling, imageScaling, setImageScaling, _scaling) SHOWN(NSImageAlignment, imageAlignment, setImageAlignment, _place) SHOWN(NSImageFrameStyle, imageFrameStyle, setImageFrameStyle, _look)
- (NSImage *)image { return _image; } - (void)setImage:(NSImage *)i { if (i != _image) { [_image autorelease]; _image = [i retain]; } [self setNeedsDisplay:YES]; } - (NSColor *)contentTintColor { return _tint; } - (void)setContentTintColor:(NSColor *)c { [_tint autorelease]; _tint = [c copy]; [self setNeedsDisplay:YES]; }
- (id)objectValue { return _image; } - (void)setObjectValue:(id)v { [self setImage:[v isKindOfClass:[NSImage class]] ? v : nil]; } - (BOOL)isEditable { return _editable; } - (void)setEditable:(BOOL)y { _editable = y; } - (BOOL)acceptsFirstResponder { return NO; }
- (NSSize)intrinsicContentSize { return _image ? [_image size] : NSMakeSize(-1, -1); }
- (NSRect)_imageRect {
  NSRect b = [self bounds]; NSSize s = [_image size]; if (s.width <= 0 || s.height <= 0) return NSZeroRect; CGFloat k = fmin(b.size.width / s.width, b.size.height / s.height); if (_scaling == NSImageScaleAxesIndependently) s = b.size; else if (_scaling == NSImageScaleProportionallyUpOrDown || (_scaling == NSImageScaleProportionallyDown && k < 1)) { s.width *= k; s.height *= k; }
  CGFloat x = (b.size.width - s.width) / 2, y = (b.size.height - s.height) / 2; NSImageAlignment p = _place; if (p == NSImageAlignLeft || p == NSImageAlignTopLeft || p == NSImageAlignBottomLeft) x = 0; if (p == NSImageAlignRight || p == NSImageAlignTopRight || p == NSImageAlignBottomRight) x *= 2; if (p == NSImageAlignBottom || p == NSImageAlignBottomLeft || p == NSImageAlignBottomRight) y = 0; if (p == NSImageAlignTop || p == NSImageAlignTopLeft || p == NSImageAlignTopRight) y *= 2; if ([self isFlipped]) y = b.size.height - s.height - y;
  return NSMakeRect(b.origin.x + x, b.origin.y + y, s.width, s.height);
}
// A template only gives the shape; the colour is that of the text around it.
- (void)drawRect:(NSRect)r {
  if (!_image) return; NSRect at = [self _imageRect]; CGFloat a = [self isEnabled] ? 1 : .5; CGContextRef c = now(); if (![_image isTemplate]) { [_image drawInRect:at fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:a respectFlipped:YES hints:nil]; return; }
  CGContextSaveGState(c); CGContextSetAlpha(c, a); CGContextBeginTransparencyLayer(c, NULL); [_image drawInRect:at]; CGContextSetBlendMode(c, kCGBlendModeSourceIn); CGContextSetFillColorWithColor(c, [_tint ? _tint : [NSColor labelColor] CGColor]); CGContextFillRect(c, [self bounds]); CGContextEndTransparencyLayer(c); CGContextRestoreGState(c);
}
@end

@implementation NSBundle (NSBundleImageExtension)
- (NSImage *)imageForResource:(NSString *)n { if (![n length]) return nil; NSImage *i = file(self, n); if (!i) i = from_catalog(self, n); if (i && [[n stringByDeletingPathExtension] hasSuffix:@"Template"]) [i setTemplate:YES]; return i; }
@end

// ---- Pictures in the controls of the desktop
NSData *picture_data(NSImage *i, NSSize most, NSColor *tint) {
  NSSize s = [i size]; if (!i || s.width <= 0 || s.height <= 0) return nil; CGFloat k = display.scale / 100., f = fmin(1, fmin(fmin(most.width, 256 / k) / s.width, fmin(most.height, 256 / k) / s.height)); if (f <= 0) return nil;
  int32_t w = MIN(256, MAX(1, (int)lround(s.width * f * k))), h = MIN(256, MAX(1, (int)lround(s.height * f * k))); NSMutableData *d = [NSMutableData dataWithLength:8 + (size_t)w * (size_t)h * 4]; int32_t *head = [d mutableBytes]; head[0] = w; head[1] = h; uint32_t *px = (uint32_t *)head + 2;
  CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(px, (size_t)w, (size_t)h, 8, (size_t)w * 4, space, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(space); if (!c) return nil; NSRect all = NSMakeRect(0, 0, w, h);
  [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:NO]]; @try { [i drawInRect:all]; } @finally { [NSGraphicsContext restoreGraphicsState]; }
  if ([i isTemplate]) { CGContextSetBlendMode(c, kCGBlendModeSourceIn); CGContextSetFillColorWithColor(c, [tint ? tint : [NSColor labelColor] CGColor]); CGContextFillRect(c, all); } CGContextRelease(c);
  // The desktop keeps colours apart from alpha.
  for (int n = 0; n < w * h; n++) { uint32_t p = px[n], a = p >> 24, o = a << 24; if (a == 0 || a == 255) { px[n] = a ? p : 0; continue; } for (int b = 0; b < 24; b += 8) { uint32_t v = ((p >> b & 255) * 255 + a / 2) / a; o |= MIN(v, 255u) << b; } px[n] = o; }
  return d;
}
void control_picture(NSView *v, NSInteger column, NSInteger row, BOOL symbol, NSData *p) {
  if (!v->_number) return; static const int32_t none[2]; int32_t head[3] = {(int32_t)column, (int32_t)row, symbol}; NSMutableData *d = [NSMutableData dataWithBytes:head length:sizeof head]; if (p) [d appendData:p]; else [d appendBytes:none length:sizeof none]; display_send(MESSAGE_PICTURE, v->_number, [d bytes], [d length]);
}
@implementation NSImage (Files)
- (NSData *)TIFFRepresentation { CGImageRef i = [self CGImageForProposedRect:NULL context:nil hints:nil]; return i ? [[[[NSBitmapImageRep alloc] initWithCGImage:i] autorelease] TIFFRepresentation] : nil; }
- (NSData *)TIFFRepresentationUsingCompression:(NSUInteger)c factor:(float)f { return [self TIFFRepresentation]; }
@end
// Pictures of buttons are always shown as large as they fit, which is what this value usually asks for.
@implementation NSButton (Scaling)
- (NSImageScaling)imageScaling { return NSImageScaleProportionallyDown; } - (void)setImageScaling:(NSImageScaling)s { }
@end
