// Controls and cells that a program draws into a place of its own. The pictures
// come from libanyui, so they look like the controls in windows.
#import "view.h"
#import <objc/runtime.h>

// Pictures by what they show. The same ones come again and again.
static CGImageRef picture(int kind, int value, int look, uint32_t color, int w, int h) {
  static NSMutableDictionary *all; if (!all) all = [[NSMutableDictionary alloc] init];
  NSString *k = [NSString stringWithFormat:@"%d %d %d %x %d %d %d %d", kind, value, look, color, w, h, display.scale, display.dark]; id i = [all objectForKey:k]; if (i) return i == [NSNull null] ? NULL : (CGImageRef)i;
  int width = (w * display.scale + 50) / 100, height = (h * display.scale + 50) / 100; uint32_t *p = display_picture(kind, value, look, color, w, h, width, height, ""); CGImageRef m = NULL;
  if (p) { CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(p, (size_t)width, (size_t)height, 8, (size_t)width * 4, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); if (c) m = CGBitmapContextCreateImage(c); CGContextRelease(c); CGColorSpaceRelease(s); free(p); }
  if ([all count] > 500) [all removeAllObjects]; [all setObject:m ? (id)m : [NSNull null] forKey:k]; CGImageRelease(m); return m;
}
// `upright`: turned by a quarter, for controls that libanyui only has lying.
void control_paint(NSRect r, int kind, int value, int look, uint32_t color, BOOL upright) {
  NSGraphicsContext *g = [NSGraphicsContext currentContext]; CGContextRef c = [g CGContext]; int w = (int)lround(r.size.width), h = (int)lround(r.size.height); if (!c || w < 1 || h < 1) return; CGImageRef i = upright ? picture(kind, value, look, color, h, w) : picture(kind, value, look, color, w, h); if (!i) return;
  CGContextSaveGState(c); CGContextTranslateCTM(c, r.origin.x, r.origin.y); if ([g isFlipped]) { CGContextTranslateCTM(c, 0, h); CGContextScaleCTM(c, 1, -1); } if (upright) { CGContextTranslateCTM(c, w, 0); CGContextRotateCTM(c, M_PI_2); w = h; h = (int)lround(r.size.width); }
  CGContextDrawImage(c, CGRectMake(0, 0, w, h), i); CGContextRestoreGState(c);
}
static int look(NSCell *c) { return ([c isHighlighted] ? LOOK_PRESSED : 0) | ([c isEnabled] ? 0 : LOOK_DISABLED); }

@implementation NSCell (Drawing)
- (NSControl *)_owner { NSView *v = [self controlView]; return [v isKindOfClass:[NSControl class]] && [(NSControl *)v cell] == self ? (NSControl *)v : nil; }
- (NSTextAlignment)_side { NSControl *o = [self _owner]; return [o respondsToSelector:@selector(alignment)] ? [o alignment] : [self alignment]; }
- (NSDictionary *)_style { NSMutableParagraphStyle *p = [[[NSMutableParagraphStyle alloc] init] autorelease]; [p setAlignment:[self _side]]; NSLineBreakMode m = [self lineBreakMode]; [p setLineBreakMode:m > NSLineBreakByClipping ? m : NSLineBreakByTruncatingTail]; NSColor *c = [self isEnabled] ? [self respondsToSelector:@selector(textColor)] ? [(id)self textColor] : nil : [NSColor disabledControlTextColor]; if (!c && [[self _owner] respondsToSelector:@selector(textColor)]) c = [(id)[self _owner] textColor]; NSFont *f = [self font]; if (!f && [[self _owner] respondsToSelector:@selector(font)]) f = [(id)[self _owner] font]; return [NSDictionary dictionaryWithObjectsAndKeys:f ? f : [NSFont systemFontOfSize:13], NSFontAttributeName, c ? c : [NSColor controlTextColor], NSForegroundColorAttributeName, p, NSParagraphStyleAttributeName, nil]; }
- (NSAttributedString *)_words { id v = [self objectValue]; return [v isKindOfClass:[NSAttributedString class]] ? with_defaults(v, [self _style]) : [[[NSAttributedString alloc] initWithString:[self stringValue] attributes:[self _style]] autorelease]; }
- (void)_write:(NSAttributedString *)s in:(NSRect)r { if (![s length]) return; CGFloat h = ceil([s boundingRectWithSize:NSMakeSize(r.size.width, 1e6) options:NSStringDrawingUsesLineFragmentOrigin].size.height); if (h < r.size.height) { r.origin.y += floor((r.size.height - h) / 2); r.size.height = h; } [s drawInRect:r]; }
- (NSRect)drawingRectForBounds:(NSRect)r { return [self isBezeled] ? NSInsetRect(r, 5, 3) : [self isBordered] ? NSInsetRect(r, 1, 1) : r; }
- (NSRect)titleRectForBounds:(NSRect)r { return [self drawingRectForBounds:r]; } - (NSRect)imageRectForBounds:(NSRect)r { return [self drawingRectForBounds:r]; }
- (NSSize)cellSize { NSControl *o = [self _owner]; if (o) { NSSize s = [o intrinsicContentSize]; if (s.width >= 0 && s.height >= 0) return s; } NSSize s = [[self _words] size]; return NSMakeSize(ceil(s.width) + 4, ceil(s.height) + ([self isBezeled] ? 6 : 0)); } 
- (NSAttributedString *)_wrapped:(NSAttributedString *)w {
  NSMutableAttributedString *m = [[w mutableCopy] autorelease]; NSMutableParagraphStyle *p = [[[NSMutableParagraphStyle alloc] init] autorelease]; [p setAlignment:[self _side]];
  [m addAttribute:NSParagraphStyleAttributeName value:p range:NSMakeRange(0, [m length])]; return m;
}
// Words that wrap get higher where there is less room.
- (NSSize)cellSizeForBounds:(NSRect)r {
  NSSize s = [self cellSize]; id v = [self objectValue]; if (s.width <= r.size.width || r.size.width < 8 || [v isKindOfClass:[NSImage class]] || [self isKindOfClass:[NSButtonCell class]]) return s;
  NSAttributedString *w = [self _words]; if (![w length]) return s;
  NSParagraphStyle *p = [v isKindOfClass:[NSAttributedString class]] ? [v attribute:NSParagraphStyleAttributeName atIndex:0 effectiveRange:NULL] : nil;
  if (p ? [p lineBreakMode] > NSLineBreakByCharWrapping : ![self wraps]) return s;
  if (!p) w = [self _wrapped:w];
  NSSize t = [w boundingRectWithSize:NSMakeSize(r.size.width - 4, 1e6) options:NSStringDrawingUsesLineFragmentOrigin].size;
  return NSMakeSize(fmin(r.size.width, ceil(t.width) + 4), fmin(r.size.height, ceil(t.height) + ([self isBezeled] ? 6 : 0)));
}
- (void)drawInteriorWithFrame:(NSRect)r inView:(NSView *)v { id o = [self objectValue]; if ([o isKindOfClass:[NSImage class]]) { [(NSImage *)o drawInRect:[self imageRectForBounds:r]]; return; } NSAttributedString *w = [self _words]; r = [self titleRectForBounds:r]; if ([w length] && ![o isKindOfClass:[NSAttributedString class]] && [self wraps] && r.size.height >= 2 * [w size].height) w = [self _wrapped:w]; [self _write:w in:r]; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v { [self drawInteriorWithFrame:r inView:v]; }
- (void)highlight:(BOOL)y withFrame:(NSRect)r inView:(NSView *)v { [self setHighlighted:y]; [self drawWithFrame:r inView:v]; }
- (BOOL)startTrackingAt:(NSPoint)p inView:(NSView *)v { return YES; } - (BOOL)continueTracking:(NSPoint)p at:(NSPoint)q inView:(NSView *)v { return YES; } - (void)stopTracking:(NSPoint)p at:(NSPoint)q inView:(NSView *)v mouseIsUp:(BOOL)y { }
// Programs call this from their own `mouseDown:`. A button that is let go inside does what it is for.
- (BOOL)trackMouse:(NSEvent *)e inRect:(NSRect)r ofView:(NSView *)v untilMouseUp:(BOOL)whole {
  NSPoint last = [v convertPoint:[e locationInWindow] fromView:nil];
  if (![self isEnabled] || ![self startTrackingAt:last inView:v]) return NO;
  for (;;) @autoreleasepool {
    NSEvent *n = [NSApp nextEventMatchingMask:NSEventMaskLeftMouseUp | NSEventMaskLeftMouseDragged untilDate:[NSDate distantFuture] inMode:NSEventTrackingRunLoopMode dequeue:YES];
    if (!n) return NO;
    const NSPoint p = [v convertPoint:[n locationInWindow] fromView:nil];
    const BOOL up = [n type] == NSEventTypeLeftMouseUp, in = NSPointInRect(p, r);
    if (up || (!in && !whole) || ![self continueTracking:last at:p inView:v]) {
      [self stopTracking:last at:p inView:v mouseIsUp:up];
      if (!up || !in) return NO;
      NSControl *o = [self _owner];
      if (o) [o performClick:nil]; else if ([self action]) [NSApp sendAction:[self action] to:[self target] from:v];
      return YES;
    }
    last = p;
  }
}
@end
@implementation NSTextFieldCell (Drawing)
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v { if ([self isBezeled] || [self isBordered]) control_paint(r, KIND_TEXTFIELD, 0, look(self), 0, NO); else if ([self drawsBackground] && [self backgroundColor]) { [[self backgroundColor] set]; NSRectFill(r); } [self drawInteriorWithFrame:r inView:v]; }
@end

@interface NSButtonCell (Steps) - (NSAttributedString *)attributedTitle; - (NSRect)drawTitle:(NSAttributedString *)s withFrame:(NSRect)r inView:(NSView *)v; - (void)drawImage:(NSImage *)i withFrame:(NSRect)r inView:(NSView *)v; @end
// What a button is only its control knows, if it has one.
@implementation NSButtonCell (Drawing)
- (int)_part { NSControl *o = [self _owner]; if ([o isKindOfClass:[NSButton class]]) return [o _part]; int k = [self _sort]; return k == NSButtonTypeSwitch ? KIND_CHECKBOX : k == NSButtonTypeRadio ? KIND_RADIO : KIND_BUTTON; }
- (NSButton *)_button { NSControl *o = [self _owner]; return [o isKindOfClass:[NSButton class]] ? (NSButton *)o : nil; }
- (BOOL)_choice { int p = [self _part]; return p == KIND_CHECKBOX || p == KIND_RADIO; }
- (BOOL)_edged { NSButton *b = [self _button]; return b ? [b isBordered] : [self isBordered]; }
- (int)_look { NSButton *b = [self _button]; return ([self isHighlighted] ? LOOK_PRESSED : 0) | ((b ? [b isEnabled] : [self isEnabled]) ? 0 : LOOK_DISABLED); }
- (NSInteger)_on { NSButton *b = [self _button]; return b ? [b state] : [self state]; }
- (NSRect)titleRectForBounds:(NSRect)r { if ([self _choice]) { CGFloat w = fmin(24, r.size.width); r.origin.x += w; r.size.width -= w; return r; } return NSInsetRect(r, 6, 2); }
- (void)drawBezelWithFrame:(NSRect)r inView:(NSView *)v { if ([self _choice] || ![self _edged]) return; NSButton *b = [self _button]; BOOL lit = [b ? [b keyEquivalent] : [self keyEquivalent] isEqual:@"\r"] || ([self _on] && b && [b _stays]); control_paint(r, KIND_BUTTON, 0, [self _look], lit ? argb([NSColor controlAccentColor]) : 0, NO); }
- (void)drawInteriorWithFrame:(NSRect)r inView:(NSView *)v {
  NSButton *b = [self _button]; NSString *t = b ? [b title] : [self title]; NSImage *i = b ? [b image] : [self image]; if ([self _choice]) control_paint(NSMakeRect(r.origin.x, r.origin.y, fmin(24, r.size.width), r.size.height), [self _part], [self _on] != 0, [self _look], 0, NO); else if (i) { NSSize s = [i size]; BOOL alone = ![t length] || (b && [b imagePosition] == NSImageOnly); [self drawImage:i withFrame:NSMakeRect(alone ? NSMidX(r) - s.width / 2 : r.origin.x + 6, NSMidY(r) - s.height / 2, s.width, s.height) inView:v]; if (alone) return; r.origin.x += s.width + 6; r.size.width -= s.width + 6; }
  if (![t length]) return; NSMutableDictionary *d = [NSMutableDictionary dictionaryWithDictionary:[self _style]]; if (![self _choice]) { NSMutableParagraphStyle *p = [[[d objectForKey:NSParagraphStyleAttributeName] mutableCopy] autorelease]; [p setAlignment:NSTextAlignmentCenter]; [d setObject:p forKey:NSParagraphStyleAttributeName]; } NSAttributedString *own = b ? [b _ownTitle] : [self attributedTitle]; [self drawTitle:own ? with_defaults(own, d) : [[[NSAttributedString alloc] initWithString:t attributes:d] autorelease] withFrame:[self titleRectForBounds:r] inView:v];
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v { [self drawBezelWithFrame:r inView:v]; [self drawInteriorWithFrame:r inView:v]; }
@end
@implementation NSPopUpButtonCell (Drawing)
// 0 is none, then only the edge of a button is left.
static char arrow_key;
- (NSUInteger)arrowPosition { NSNumber *n = objc_getAssociatedObject(self, &arrow_key); return n ? [n unsignedIntegerValue] : 2; }
- (void)setArrowPosition:(NSUInteger)p { objc_setAssociatedObject(self, &arrow_key, [NSNumber numberWithUnsignedInteger:p], OBJC_ASSOCIATION_RETAIN); }
// As on macOS never quite opaque: Qt recolours what is, for the tab of a window in the background.
- (void)drawBezelWithFrame:(NSRect)r inView:(NSView *)v {
  if (![self _edged]) return;
  CGContextRef c = [[NSGraphicsContext currentContext] CGContext];
  CGContextSaveGState(c);
  CGContextSetAlpha(c, 254 / 255.);
  control_paint(r, [self arrowPosition] ? KIND_DROPDOWN : KIND_BUTTON, 0, [self _look], 0, NO);
  CGContextRestoreGState(c);
}
- (void)drawInteriorWithFrame:(NSRect)r inView:(NSView *)v { NSButton *b = [self _button]; NSString *t = b ? [(NSPopUpButton *)b titleOfSelectedItem] : [self title]; if (![t length]) return; r.origin.x += 8; r.size.width = fmax(0, r.size.width - 30); [self _write:[[[NSAttributedString alloc] initWithString:t attributes:[self _style]] autorelease] in:r]; }
@end

@implementation NSSliderCell { double _least, _most; BOOL _upright; NSUInteger _type; }
- (NSUInteger)sliderType { return _type; } - (void)setSliderType:(NSUInteger)t { _type = t; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _least = [c decodeDoubleForKey:@"NSMinValue"]; _most = [c containsValueForKey:@"NSMaxValue"] ? [c decodeDoubleForKey:@"NSMaxValue"] : 1; if ([c containsValueForKey:@"NSValue"]) [self setDoubleValue:[c decodeDoubleForKey:@"NSValue"]]; } return self; }
- (id)init { if ((self = [super init])) _most = 1; return self; }
- (NSSlider *)_slider { NSControl *o = [self _owner]; return [o isKindOfClass:[NSSlider class]] ? (NSSlider *)o : nil; }
- (id)objectValue { NSSlider *s = [self _slider]; return s ? [s objectValue] : [super objectValue]; } - (void)setObjectValue:(id)v { NSSlider *s = [self _slider]; if (s) [s setObjectValue:v]; else [super setObjectValue:v]; }
- (double)minValue { NSSlider *s = [self _slider]; return s ? [s minValue] : _least; } - (void)setMinValue:(double)v { _least = v; [[self _slider] setMinValue:v]; } - (double)maxValue { NSSlider *s = [self _slider]; return s ? [s maxValue] : _most; } - (void)setMaxValue:(double)v { _most = v; [[self _slider] setMaxValue:v]; }
- (BOOL)isVertical { NSSlider *s = [self _slider]; NSSize z = [s bounds].size; return s ? z.height > z.width : _upright; } - (void)setVertical:(BOOL)y { _upright = y; }
- (double)_share { NSSlider *s = [self _slider]; double a = [self minValue], b = [self maxValue], v = s ? [s doubleValue] : [[self objectValue] doubleValue]; return b > a ? fmax(0, fmin(1, (v - a) / (b - a))) : 0; }
- (NSRect)barRectFlipped:(BOOL)f { NSRect r = [[self controlView] bounds]; return [self isVertical] ? NSMakeRect(NSMidX(r) - 2, r.origin.y + 2, 4, fmax(0, r.size.height - 4)) : NSMakeRect(r.origin.x + 2, NSMidY(r) - 2, fmax(0, r.size.width - 4), 4); }
- (NSRect)knobRectFlipped:(BOOL)f { NSRect r = [[self controlView] bounds]; CGFloat k = 18; double s = [self _share]; if ([self isVertical]) return NSMakeRect(NSMidX(r) - k / 2, r.origin.y + (f ? 1 - s : s) * fmax(0, r.size.height - k), k, k); return NSMakeRect(r.origin.x + s * fmax(0, r.size.width - k), NSMidY(r) - k / 2, k, k); }
// Bar and knob are one picture. It fills the control, whatever part of it is asked for.
- (void)drawBarInside:(NSRect)r flipped:(BOOL)f { NSView *v = [self controlView]; if (v) r = [v bounds]; int l = look(self); NSSlider *s = [self _slider]; if (s && ![s isEnabled]) l |= LOOK_DISABLED; control_paint(r, KIND_SLIDER, (int)lround([self _share] * 100), l, 0, [self isVertical]); }
- (void)drawKnob:(NSRect)r { } - (void)drawKnob { } - (void)drawInteriorWithFrame:(NSRect)r inView:(NSView *)v { [self drawBarInside:r flipped:[v isFlipped]]; [self drawTickMarks]; }
- (NSInteger)numberOfTickMarks { NSSlider *s = [self _slider]; return s ? [s numberOfTickMarks] : 0; }
- (NSRect)rectOfTickMarkAtIndex:(NSInteger)i { NSInteger n = [self numberOfTickMarks]; if (i < 0 || i >= n) return NSZeroRect; NSRect b = [[self controlView] bounds]; double k = n > 1 ? (double)i / (n - 1) : .5; if ([self isVertical]) return NSMakeRect(NSMaxX(b) - 4, b.origin.y + 9 + k * fmax(0, b.size.height - 18), 4, 1); return NSMakeRect(b.origin.x + 9 + k * fmax(0, b.size.width - 18), [[self controlView] isFlipped] ? NSMaxY(b) - 4 : b.origin.y, 1, 4); }
- (void)drawTickMarks { [[NSColor tertiaryLabelColor] set]; for (NSInteger i = 0; i < [self numberOfTickMarks]; i++) NSRectFill([self rectOfTickMarkAtIndex:i]); }
@end
static char ticks_key, place_key;
@implementation NSSlider (Drawing)
- (BOOL)isVertical { return [(NSSliderCell *)[self cell] isVertical]; } - (void)setVertical:(BOOL)y { }
- (NSInteger)numberOfTickMarks { return [objc_getAssociatedObject(self, &ticks_key) integerValue]; } - (void)setNumberOfTickMarks:(NSInteger)n { objc_setAssociatedObject(self, &ticks_key, [NSNumber numberWithInteger:n], OBJC_ASSOCIATION_RETAIN); }
- (NSUInteger)tickMarkPosition { return [objc_getAssociatedObject(self, &place_key) unsignedIntegerValue]; } - (void)setTickMarkPosition:(NSUInteger)p { objc_setAssociatedObject(self, &place_key, [NSNumber numberWithUnsignedInteger:p], OBJC_ASSOCIATION_RETAIN); }
- (NSRect)rectOfTickMarkAtIndex:(NSInteger)i { return [(NSSliderCell *)[self cell] rectOfTickMarkAtIndex:i]; }
- (NSRect)knobRectFlipped:(BOOL)f { return [(NSSliderCell *)[self cell] knobRectFlipped:f]; } - (NSRect)barRectFlipped:(BOOL)f { return [(NSSliderCell *)[self cell] barRectFlipped:f]; } - (CGFloat)knobThickness { return 18; }
@end
@interface NSStepperCell : NSActionCell
@end
@implementation NSStepperCell (Drawing)
- (void)drawInteriorWithFrame:(NSRect)r inView:(NSView *)v {
  // Two small buttons one above the other, as programs reserve the place for them.
  CGFloat h = floor(r.size.height / 2); BOOL f = [[NSGraphicsContext currentContext] isFlipped]; NSRect up = NSMakeRect(r.origin.x, f ? r.origin.y : NSMaxY(r) - h, r.size.width, h), down = NSMakeRect(r.origin.x, f ? r.origin.y + h : r.origin.y, r.size.width, h); control_paint(up, KIND_BUTTON, 0, look(self), 0, NO); control_paint(down, KIND_BUTTON, 0, look(self), 0, NO);
  [[self isEnabled] ? [NSColor controlTextColor] : [NSColor disabledControlTextColor] set]; for (int i = 0; i < 2; i++) { NSRect a = i ? down : up; CGFloat s = (f ? 1 : -1) * (i ? 1 : -1) * 1.5, x = NSMidX(a), y = NSMidY(a); NSBezierPath *p = [NSBezierPath bezierPath]; [p setLineWidth:1.3]; [p moveToPoint:NSMakePoint(x - 3, y - s)]; [p lineToPoint:NSMakePoint(x, y + s)]; [p lineToPoint:NSMakePoint(x + 3, y - s)]; [p stroke]; }
}
@end

@implementation NSButton (Drawing)
- (void)highlight:(BOOL)y { [[self cell] setHighlighted:y]; } - (BOOL)isHighlighted { return [[self cell] isHighlighted]; } - (void)setHighlighted:(BOOL)y { [self highlight:y]; }
@end

// ---- Views without a window, or into a picture
@implementation NSView (Drawing)
- (NSRect)alignmentRectForFrame:(NSRect)r { return r; } - (NSRect)frameForAlignmentRect:(NSRect)r { return r; }
- (void)displayRectIgnoringOpacity:(NSRect)r inContext:(NSGraphicsContext *)g {
  CGContextRef c = [g CGContext]; if (!c || [self isHidden]) return; [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:g]; CGContextSaveGState(c);
  @try { draw_view(self, r); for (NSView *v in [self subviews]) { NSRect f = [v frame]; BOOL flip = [v isFlipped] != [g isFlipped]; CGContextSaveGState(c); CGContextTranslateCTM(c, f.origin.x, f.origin.y + (flip ? f.size.height : 0)); if (flip) CGContextScaleCTM(c, 1, -1); [v displayRectIgnoringOpacity:[v bounds] inContext:flip ? [NSGraphicsContext graphicsContextWithCGContext:c flipped:[v isFlipped]] : g]; CGContextRestoreGState(c); } }
  @finally { CGContextRestoreGState(c); [NSGraphicsContext restoreGraphicsState]; }
}
- (NSBitmapImageRep *)bitmapImageRepForCachingDisplayInRect:(NSRect)r { NSInteger w = MAX(1, (NSInteger)ceil(r.size.width)), h = MAX(1, (NSInteger)ceil(r.size.height)); return [[[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:w * 4 bitsPerPixel:32] autorelease]; }
- (void)cacheDisplayInRect:(NSRect)r toBitmapImageRep:(NSBitmapImageRep *)b {
  CGContextRef c = [[NSGraphicsContext graphicsContextWithBitmapImageRep:b] CGContext]; if (!c) return; CGContextSaveGState(c); BOOL f = [self isFlipped]; if (f) { CGContextTranslateCTM(c, 0, r.size.height); CGContextScaleCTM(c, 1, -1); } CGContextTranslateCTM(c, -r.origin.x, -r.origin.y); [self displayRectIgnoringOpacity:r inContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:f]]; CGContextRestoreGState(c);
}
@end
