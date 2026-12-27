// Special layers: text, and one that is only a place for others.
#import <QuartzCore/QuartzCore.h>
#include <dlfcn.h>

NSString *const kCAAlignmentNatural = @"natural", *const kCAAlignmentLeft = @"left", *const kCAAlignmentRight = @"right", *const kCAAlignmentCenter = @"center", *const kCAAlignmentJustified = @"justified";
NSString *const kCATruncationNone = @"none", *const kCATruncationStart = @"start", *const kCATruncationEnd = @"end", *const kCATruncationMiddle = @"middle";

@implementation CATransformLayer
// Its own colours and contents never show.
- (void)_drawBack:(CGContextRef)c { }
- (void)setContents:(id)c { }
@end

// CoreText lies above this library.
#define FROM_TEXT(result, name, ...) static result (*name)(__VA_ARGS__); if (!name) name = (result (*)(__VA_ARGS__))dlsym(RTLD_DEFAULT, #name)
#define KEY(name) ({ CFStringRef *k = (CFStringRef *)dlsym(RTLD_DEFAULT, #name); k ? *k : CFSTR(#name); })

@implementation CATextLayer { id _string; CFTypeRef _font; CGColorRef _color; CGFloat _size; NSString *_mode, *_cut; BOOL _wrapped; }
- (id)init { if ((self = [super init])) { _size = 36; _color = CGColorCreateGenericGray(1, 1); _mode = [kCAAlignmentNatural retain]; _cut = [kCATruncationNone retain]; self.needsDisplayOnBoundsChange = YES; } return self; }
- (void)dealloc { [_string release]; if (_font) CFRelease(_font); CGColorRelease(_color); [_mode release]; [_cut release]; [super dealloc]; }
#define COPIED(type, get, set, ivar) - (type)get { return ivar; } - (void)set:(type)v { if (v == ivar) return; [ivar release]; ivar = [v copy]; [self setNeedsDisplay]; }
COPIED(id, string, setString, _string) COPIED(NSString *, alignmentMode, setAlignmentMode, _mode) COPIED(NSString *, truncationMode, setTruncationMode, _cut)
- (CFTypeRef)font { return _font; } - (void)setFont:(CFTypeRef)f { if (f) CFRetain(f); if (_font) CFRelease(_font); _font = f; [self setNeedsDisplay]; }
- (CGColorRef)foregroundColor { return _color; } - (void)setForegroundColor:(CGColorRef)c { CGColorRetain(c); CGColorRelease(_color); _color = c; [self setNeedsDisplay]; }
- (CGFloat)fontSize { return _size; } - (void)setFontSize:(CGFloat)s { _size = s; [self setNeedsDisplay]; }
- (BOOL)isWrapped { return _wrapped; } - (void)setWrapped:(BOOL)y { _wrapped = y; [self setNeedsDisplay]; }
- (BOOL)allowsFontSubpixelQuantization { return NO; } - (void)setAllowsFontSubpixelQuantization:(BOOL)y { }

/// The text with font and colour. Attributed strings bring their own.
- (CFAttributedStringRef)_text CF_RETURNS_RETAINED {
  if ([_string isKindOfClass:[NSAttributedString class]]) return (CFAttributedStringRef)[_string retain];
  FROM_TEXT(CFTypeRef, CTFontCreateWithName, CFStringRef, CGFloat, const CGAffineTransform *); FROM_TEXT(CFTypeRef, CTFontCreateWithGraphicsFont, CGFontRef, CGFloat, const CGAffineTransform *, CFTypeRef);
  FROM_TEXT(CFTypeRef, CTFontCreateCopyWithAttributes, CFTypeRef, CGFloat, const CGAffineTransform *, CFTypeRef); if (!CTFontCreateWithName) return NULL;
  CFTypeRef font; const CFTypeID kind = _font ? CFGetTypeID(_font) : 0;
  if (!_font || kind == CFStringGetTypeID()) font = CTFontCreateWithName(_font ? _font : CFSTR("Helvetica"), _size, NULL);
  else if (kind == CGFontGetTypeID()) font = CTFontCreateWithGraphicsFont((CGFontRef)_font, _size, NULL, NULL);
  else font = CTFontCreateCopyWithAttributes(_font, _size, NULL, NULL);
  CFMutableDictionaryRef a = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  if (font) { CFDictionarySetValue(a, KEY(kCTFontAttributeName), font); CFRelease(font); } if (_color) CFDictionarySetValue(a, KEY(kCTForegroundColorAttributeName), _color);
  CFAttributedStringRef s = CFAttributedStringCreate(NULL, (CFStringRef)[_string description], a); CFRelease(a); return s;
}
- (void)drawInContext:(CGContextRef)c {
  if (![_string length]) return; FROM_TEXT(CFTypeRef, CTTypesetterCreateWithAttributedString, CFAttributedStringRef); FROM_TEXT(CFIndex, CTTypesetterSuggestLineBreak, CFTypeRef, CFIndex, double); FROM_TEXT(CFTypeRef, CTTypesetterCreateLine, CFTypeRef, CFRange);
  FROM_TEXT(double, CTLineGetTypographicBounds, CFTypeRef, CGFloat *, CGFloat *, CGFloat *); FROM_TEXT(void, CTLineDraw, CFTypeRef, CGContextRef); FROM_TEXT(CFTypeRef, CTLineCreateTruncatedLine, CFTypeRef, double, uint32_t, CFTypeRef);
  if (!CTTypesetterCreateWithAttributedString) return; CFAttributedStringRef text = [self _text]; if (!text) return;
  const CGRect all = self.bounds; const CFIndex length = CFAttributedStringGetLength(text); const BOOL down = [self contentsAreFlipped]; CGFloat y = 0; CFTypeRef setter = CTTypesetterCreateWithAttributedString(text); NSString *plain = (NSString *)CFAttributedStringGetString(text);
  CGContextSaveGState(c); CGContextSetTextMatrix(c, CGAffineTransformIdentity); if (down) { CGContextTranslateCTM(c, 0, 2 * all.origin.y + all.size.height); CGContextScaleCTM(c, 1, -1); }
  for (CFIndex at = 0; at < length && y < all.size.height;) {
    CFIndex n; if (_wrapped) n = CTTypesetterSuggestLineBreak(setter, at, all.size.width); else { const NSRange r = [plain rangeOfCharacterFromSet:[NSCharacterSet newlineCharacterSet] options:0 range:NSMakeRange(at, length - at)]; n = r.length ? (CFIndex)NSMaxRange(r) - at : length - at; }
    if (n <= 0) n = 1; CFTypeRef line = CTTypesetterCreateLine(setter, CFRangeMake(at, n)); CGFloat up, under, gap; double width = CTLineGetTypographicBounds(line, &up, &under, &gap);
    if (!_wrapped && width > all.size.width && ![_cut isEqual:kCATruncationNone]) {
      CFAttributedStringRef dots = CFAttributedStringCreate(NULL, CFSTR("\u2026"), CFAttributedStringGetAttributes(text, at, NULL)); CFTypeRef d = CTTypesetterCreateWithAttributedString(dots), mark = CTTypesetterCreateLine(d, CFRangeMake(0, 1));
      CFTypeRef cut = CTLineCreateTruncatedLine(line, all.size.width, [_cut isEqual:kCATruncationStart] ? 0 : [_cut isEqual:kCATruncationEnd] ? 1 : 2, mark); CFRelease(mark); CFRelease(d); CFRelease(dots); if (cut) { CFRelease(line); line = cut; width = CTLineGetTypographicBounds(line, NULL, NULL, NULL); }
    }
    const CGFloat free = all.size.width - width, x = [_mode isEqual:kCAAlignmentRight] ? free : [_mode isEqual:kCAAlignmentCenter] ? free / 2 : 0;
    CGContextSetTextPosition(c, all.origin.x + x, CGRectGetMaxY(all) - y - up); CTLineDraw(line, c); CFRelease(line); y += ceil(up + under + gap); at += n;
  }
  CGContextRestoreGState(c); CFRelease(setter); CFRelease(text);
}
@end
