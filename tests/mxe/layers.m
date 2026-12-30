// Layers: trees, coordinates, pictures, shapes, memory shared with them.
#import <AppKit/AppKit.h>
#include <IOSurface/IOSurface.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
#define PIXEL(x, y, v) do { uint32_t p_ = pixels[(y) * 40 + (x)]; checks++; if (p_ != (uint32_t)(v)) { failures++; printf("FAIL %d: pixel %d,%d is %08x\n", __LINE__, x, y, p_); } } while (0)
static uint32_t pixels[40 * 40]; // the first row is the uppermost
static void draw(CALayer *l) {
  memset(pixels, 0, sizeof pixels); CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(pixels, 40, 40, 8, 160, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
  if (l.geometryFlipped) { CGContextTranslateCTM(c, 0, 40); CGContextScaleCTM(c, 1, -1); } [l renderInContext:c]; CGContextRelease(c); CGColorSpaceRelease(s);
}
static CGColorRef color(CGFloat r, CGFloat g, CGFloat b) { return (CGColorRef)CFAutorelease(CGColorCreateGenericRGB(r, g, b, 1)); }
static CALayer *box(CGFloat x, CGFloat y, CGFloat w, CGFloat h, CGColorRef c) { CALayer *l = [CALayer layer]; l.frame = CGRectMake(x, y, w, h); l.backgroundColor = c; return l; }

@interface Painter : NSObject <CALayerDelegate>
@property int displays, places;
@end
@implementation Painter
- (void)drawLayer:(CALayer *)l inContext:(CGContextRef)c { self.displays++; CGContextSetRGBFillColor(c, 0, 0, 1, 1); CGContextFillRect(c, CGRectMake(0, 0, 10, 10)); }
- (void)layoutSublayersOfLayer:(CALayer *)l { self.places++; }
@end
@interface Filled : NSView
@property int displays;
@end
@implementation Filled
- (BOOL)wantsLayer { return YES; } - (BOOL)isFlipped { return YES; }
- (void)displayLayer:(CALayer *)l { self.displays++; }
- (void)drawRect:(NSRect)r { abort(); }
@end

static void tree(void) {
  CALayer *root = box(0, 0, 40, 40, color(1, 0, 0)), *a = box(10, 10, 20, 20, color(0, 1, 0)), *b = box(0, 0, 5, 5, color(0, 0, 1));
  CHECK(CGPointEqualToPoint(a.position, CGPointMake(20, 20))); CHECK(CGRectEqualToRect(a.bounds, CGRectMake(0, 0, 20, 20))); CHECK(root.sublayers == nil);
  [root addSublayer:a]; [a addSublayer:b]; CHECK(b.superlayer == a && a.superlayer == root && root.sublayers.count == 1);
  CHECK(CGPointEqualToPoint([b convertPoint:CGPointMake(1, 2) toLayer:root], CGPointMake(11, 12))); CHECK([root hitTest:CGPointMake(12, 12)] == b); CHECK([root hitTest:CGPointMake(28, 28)] == a); CHECK([root hitTest:CGPointMake(50, 1)] == nil);
  draw(root); PIXEL(0, 0, 0xffff0000); PIXEL(20, 20, 0xff00ff00); PIXEL(12, 27, 0xff0000ff); PIXEL(12, 12, 0xff00ff00);
  root.geometryFlipped = YES; draw(root); PIXEL(12, 12, 0xff0000ff); PIXEL(12, 27, 0xff00ff00); root.geometryFlipped = NO;
  a.hidden = YES; draw(root); PIXEL(20, 20, 0xffff0000); a.hidden = NO; a.zPosition = -1; CALayer *c = box(10, 10, 20, 20, color(1, 1, 1)); [root insertSublayer:c below:a]; draw(root); PIXEL(20, 20, 0xffffffff); a.zPosition = 0; draw(root); PIXEL(20, 20, 0xff00ff00);
  [root insertSublayer:c above:a]; CHECK(root.sublayers[1] == c); [c removeFromSuperlayer]; CHECK(c.superlayer == nil && root.sublayers.count == 1);
  a.opacity = .5; draw(root); uint32_t p = pixels[20 * 40 + 25]; CHECK((p >> 16 & 255) > 120 && (p >> 16 & 255) < 135 && (p >> 8 & 255) > 120 && (p >> 8 & 255) < 135); a.opacity = 1;
  a.affineTransform = CGAffineTransformMakeScale(.5, .5); CHECK(CGRectEqualToRect(a.frame, CGRectMake(15, 15, 10, 10))); draw(root); PIXEL(12, 20, 0xffff0000); PIXEL(20, 20, 0xff00ff00); a.affineTransform = CGAffineTransformIdentity;
  b.frame = CGRectMake(15, 15, 20, 20); draw(root); PIXEL(32, 7, 0xff0000ff); a.masksToBounds = YES; draw(root); PIXEL(32, 7, 0xffff0000); PIXEL(28, 12, 0xff0000ff);
  @try { [b addSublayer:root]; CHECK(0); } @catch (NSException *e) { CHECK(1); }
  root.cornerRadius = 10; draw(root); PIXEL(0, 0, 0); root.borderWidth = 2; root.borderColor = color(0, 0, 0); draw(root); PIXEL(20, 0, 0xff000000); PIXEL(20, 4, 0xffff0000);
}
static void painted(void) {
  CALayer *l = [CALayer layer]; @autoreleasepool { Painter *d = [Painter new]; l.delegate = d; l.frame = CGRectMake(0, 0, 40, 40); [l setNeedsDisplay]; [l setNeedsLayout]; CHECK(l.needsDisplay); draw(l); CHECK(d.displays == 1 && d.places == 1 && !l.needsDisplay); PIXEL(2, 38, 0xff0000ff); PIXEL(2, 2, 0); draw(l); CHECK(d.displays == 1); } CHECK(l.delegate == nil);
  CAShapeLayer *s = [CAShapeLayer layer]; s.frame = CGRectMake(0, 0, 40, 40); CGPathRef p = CGPathCreateWithRect(CGRectMake(5, 5, 10, 10), NULL); s.path = p; s.fillColor = color(0, 1, 0); draw(s); PIXEL(10, 30, 0xff00ff00); PIXEL(20, 20, 0); s.fillColor = NULL; s.strokeColor = color(1, 0, 0); s.lineWidth = 2; draw(s); PIXEL(10, 30, 0); PIXEL(5, 30, 0xffff0000);
  CALayer *m = box(0, 0, 40, 40, color(1, 1, 1)), *top = [CALayer layer]; top.frame = CGRectMake(0, 0, 40, 40); [top addSublayer:m]; s.fillColor = color(0, 0, 0); m.mask = s; draw(top); PIXEL(10, 30, 0xffffffff); PIXEL(20, 20, 0); CGPathRelease(p);
  CATransform3D t = CATransform3DRotate(CATransform3DMakeTranslation(5, 6, 7), 1, 0, 0, 1); CGAffineTransform q = CGAffineTransformRotate(CGAffineTransformMakeTranslation(5, 6), 1), r = CATransform3DGetAffineTransform(t); CHECK(fabs(q.a - r.a) < 1e-9 && fabs(q.b - r.b) < 1e-9 && fabs(q.tx - r.tx) < 1e-9 && fabs(q.ty - r.ty) < 1e-9); CHECK(CATransform3DIsIdentity(CATransform3DIdentity) && !CATransform3DIsIdentity(t));
}
static void shared(void) {
  CHECK(IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @0, (id)kIOSurfaceHeight: @4}) == NULL); CHECK(IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @40, (id)kIOSurfaceHeight: @40, (id)kIOSurfaceBytesPerRow: @100}) == NULL); CHECK(IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @40, (id)kIOSurfaceHeight: @40, (id)kIOSurfaceAllocSize: @1}) == NULL);
  IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @40, (id)kIOSurfaceHeight: @40, (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfacePixelFormat: @((uint32_t)'BGRA')}); CHECK(s && IOSurfaceGetWidth(s) == 40 && IOSurfaceGetBytesPerRow(s) == 192);
  CHECK(IOSurfaceGetPixelFormat(s) == 'BGRA');
  // A picture of a film: white above, black below.
  IOSurfaceRef film = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @40, (id)kIOSurfaceHeight: @40, (id)kIOSurfacePixelFormat: @((uint32_t)'420v'), (id)kIOSurfacePlaneInfo: @[@{(id)kIOSurfacePlaneWidth: @40, (id)kIOSurfacePlaneHeight: @40}, @{(id)kIOSurfacePlaneWidth: @20, (id)kIOSurfacePlaneHeight: @20, (id)kIOSurfacePlaneBytesPerElement: @2}]}); CHECK(film);
  size_t wide = IOSurfaceGetBytesPerRowOfPlane(film, 0); memset(IOSurfaceGetBaseAddressOfPlane(film, 0), 235, wide * 20); memset((char *)IOSurfaceGetBaseAddressOfPlane(film, 0) + wide * 20, 16, wide * 20); memset(IOSurfaceGetBaseAddressOfPlane(film, 1), 128, IOSurfaceGetBytesPerRowOfPlane(film, 1) * 20);
  CALayer *shown = [CALayer layer]; shown.frame = CGRectMake(0, 0, 40, 40); shown.contents = (__bridge id)film; draw(shown); PIXEL(5, 5, 0xffffffff); PIXEL(5, 35, 0xff000000); CFRelease(film);
  uint32_t seed = 0, now = 0; IOSurfaceLock(s, 0, &seed); uint8_t *m = IOSurfaceGetBaseAddress(s); size_t row = IOSurfaceGetBytesPerRow(s); for (int y = 0; y < 40; y++) for (int x = 0; x < 40; x++) ((uint32_t *)(m + y * row))[x] = y < 20 ? 0xffff0000 : 0xff00ff00; IOSurfaceUnlock(s, 0, &now); CHECK(now != seed);
  IOSurfaceIncrementUseCount(s); CHECK(IOSurfaceIsInUse(s)); IOSurfaceDecrementUseCount(s); CHECK(!IOSurfaceIsInUse(s)); IOSurfaceSetValue(s, CFSTR("a"), CFSTR("b")); CFTypeRef v = IOSurfaceCopyValue(s, CFSTR("a")); CHECK(v && CFEqual(v, CFSTR("b"))); CFRelease(v);
  CALayer *l = [CALayer layer]; l.frame = CGRectMake(0, 0, 40, 40); l.contents = (__bridge id)s; draw(l); PIXEL(5, 5, 0xffff0000); PIXEL(5, 35, 0xff00ff00); l.geometryFlipped = YES; draw(l); PIXEL(5, 5, 0xffff0000); PIXEL(5, 35, 0xff00ff00);
  l.contentsRect = CGRectMake(0, .5, 1, .5); draw(l); PIXEL(5, 5, 0xff00ff00); l.contentsRect = CGRectMake(0, 0, 1, 1); l.bounds = CGRectMake(0, 0, 40, 80); l.contentsGravity = kCAGravityTopLeft; draw(l); PIXEL(5, 5, 0xffff0000); CFRelease(s);
}
// The way of Qt: it draws into memory that is not on the screen and says so.
static void turns(void) {
  IOSurfaceRef s[2]; for (int i = 0; i < 2; i++) s[i] = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @40, (id)kIOSurfaceHeight: @40, (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfacePixelFormat: @((uint32_t)'BGRA')});
  @autoreleasepool {
    CALayer *l = [CALayer layer]; l.frame = CGRectMake(0, 0, 40, 40); l.contents = (__bridge id)s[0]; CHECK(!IOSurfaceIsInUse(s[0])); draw(l); CHECK(IOSurfaceIsInUse(s[0]) && !IOSurfaceIsInUse(s[1])); draw(l); CHECK(IOSurfaceGetUseCount(s[0]) == 1);
    l.contents = (__bridge id)s[1]; CHECK(IOSurfaceIsInUse(s[0])); draw(l); CHECK(!IOSurfaceIsInUse(s[0]) && IOSurfaceIsInUse(s[1])); CALayer *top = [CALayer layer]; top.frame = l.frame; [top addSublayer:l]; l.contents = nil; draw(top); CHECK(!IOSurfaceIsInUse(s[1]));
    l.contents = (__bridge id)s[0]; draw(top); CHECK(IOSurfaceIsInUse(s[0]));
  }
  CHECK(!IOSurfaceIsInUse(s[0])); CFRelease(s[0]); CFRelease(s[1]);
}
static void views(void) {
  NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(5, 5, 30, 20)]; CHECK(v.layer == nil); v.wantsLayer = YES; CALayer *l = v.layer; CHECK(l && l.delegate == (id)v && CGSizeEqualToSize(l.bounds.size, CGSizeMake(30, 20))); [v setFrameSize:NSMakeSize(12, 13)]; CHECK(CGSizeEqualToSize(l.bounds.size, CGSizeMake(12, 13)));
  Filled *f = [[Filled alloc] initWithFrame:NSMakeRect(0, 0, 40, 40)]; NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 40, 40) styleMask:0 backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO; w.contentView = f; CHECK(f.layer.geometryFlipped); [f.layer layoutIfNeeded]; int n = f.displays; [f setNeedsDisplay:YES]; [f.layer displayIfNeeded]; CHECK(f.displays == n + 1);
}
// Qt sets the scale of its layer only when AppKit tells of it: once the view is in a window.
@interface Scaled : NSView { @public int told; }
@end
@implementation Scaled
- (void)viewDidChangeBackingProperties { told += self.window != nil; self.layer.contentsScale = self.window.backingScaleFactor; }
@end
static void scaled(void) {
  Scaled *v = [[Scaled alloc] initWithFrame:NSMakeRect(0, 0, 20, 10)]; v.wantsLayer = YES; v.layer.contentsScale = 0; NSView *over = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 40, 40)]; [over addSubview:v]; CHECK(v->told == 0);
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 40, 40) styleMask:0 backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO; [w.contentView addSubview:over]; CHECK(v->told == 1 && v.layer.contentsScale == w.backingScaleFactor);
  [over removeFromSuperview]; CHECK(v->told == 1); [w close];
}
// Programs such as Zed draw when the screen shows the next picture.
@interface Pictures : NSObject { @public int seen; CADisplayLink *last; }
@end
@implementation Pictures
- (void)next:(CADisplayLink *)l { seen++; last = l; }
@end
static void pictures(void) {
  Pictures *p = [Pictures new]; NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 9, 9)]; CADisplayLink *l = [v displayLinkWithTarget:p selector:@selector(next:)]; void (^turn)(double) = ^(double s) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:s]]; };
  [l addToRunLoop:NSRunLoop.currentRunLoop forMode:NSDefaultRunLoopMode]; turn(.5); CHECK(p->seen >= 10 && p->seen <= 32 && p->last == l); CHECK(l.timestamp > 0 && l.targetTimestamp > l.timestamp && fabs(l.duration - 1.0 / 60) < 1e-6);
  l.paused = YES; int n = p->seen; turn(.1); CHECK(p->seen == n); l.paused = NO; turn(.2); CHECK(p->seen > n); [l invalidate]; n = p->seen; turn(.1); CHECK(p->seen == n);
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 40, 40) styleMask:0 backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO; NSWindowTabGroup *g = w.tabGroup; CHECK(g && g == w.tabGroup && g.windows.count == 1 && g.selectedWindow == w && !g.tabBarVisible && !w.tabbedWindows); [w close];
  NSMenuItem *i = [NSMenuItem new]; CHECK(i.allowsAutomaticKeyEquivalentLocalization); i.allowsAutomaticKeyEquivalentLocalization = NO; CHECK(!i.allowsAutomaticKeyEquivalentLocalization && i.allowsAutomaticKeyEquivalentMirroring);
}
static int ink(CALayer *l, int from, int to) { // columns with something in them
  const int w = l.bounds.size.width, h = l.bounds.size.height; uint8_t *px = calloc(w * h, 4); CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(px, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedLast); [l drawInContext:c]; int n = 0;
  for (int x = from; x < to; x++) for (int y = 0; y < h; y++) if (px[(y * w + x) * 4 + 3]) { n++; break; } CGContextRelease(c); CGColorSpaceRelease(s); free(px); return n; }
static void kinds(void) {
  CATextLayer *t = [CATextLayer layer]; t.bounds = CGRectMake(0, 0, 200, 40); CHECK(t.fontSize == 36 && !t.wrapped && [t.alignmentMode isEqual:kCAAlignmentNatural]); CHECK(ink(t, 0, 200) == 0); t.string = @"HH"; t.fontSize = 20;
  const int left = ink(t, 0, 60); CHECK(left > 10 && !ink(t, 100, 200)); t.alignmentMode = kCAAlignmentRight; CHECK(ink(t, 140, 200) > 10 && !ink(t, 0, 100)); t.string = @"HHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHH"; t.truncationMode = kCATruncationEnd; CHECK(ink(t, 0, 200) > 120);
  CATransformLayer *place = [CATransformLayer layer]; place.contents = @"no"; CHECK(!place.contents);
  NSTabViewController *c = [NSTabViewController new]; NSViewController *a = [NSViewController new], *b = [NSViewController new]; a.view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 9, 9)]; b.view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 9, 9)]; a.title = @"One"; b.title = @"Two";
  [c addChildViewController:a]; [c addTabViewItem:[NSTabViewItem tabViewItemWithViewController:b]]; CHECK(c.tabViewItems.count == 2 && c.childViewControllers.count == 2 && c.selectedTabViewItemIndex == 0 && a.view.superview == c.view); c.selectedTabViewItemIndex = 1; CHECK(b.view.superview == c.view && !a.view.superview && [c.title isEqual:@"Two"] && [c.tabViewItems[0].label isEqual:@"One"]);
  [c removeChildViewControllerAtIndex:0]; CHECK(c.tabViewItems.count == 1 && !a.parentViewController);
  NSScrubber *s = [[NSScrubber alloc] initWithFrame:NSMakeRect(0, 0, 100, 30)]; [s registerClass:[NSScrubberTextItemView class] forItemIdentifier:@"t"]; NSScrubberTextItemView *v = [s makeItemWithIdentifier:@"t" owner:nil]; v.title = @"x"; CHECK([v.title isEqual:@"x"] && s.selectedIndex == -1 && s.scrubberLayout.scrubber == s);
}
// Chromium learns this way when its picture has been shown.
@interface CATransaction : NSObject
+ (void)addCommitHandler:(void (^)(void))f forPhase:(int)p;
@end
static void phases(void) {
  NSMutableString *order = [NSMutableString string]; __block BOOL again = NO;
  [CATransaction addCommitHandler:^{ [order appendString:@"after "]; [CATransaction addCommitHandler:^{ again = YES; } forPhase:2]; } forPhase:2];
  [CATransaction addCommitHandler:^{ [order appendString:@"layout "]; } forPhase:0]; [CATransaction addCommitHandler:^{ [order appendString:@"commit "]; } forPhase:1];
  CHECK(!order.length);
  for (int i = 0; i < 100 && !again; i++) [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
  CHECK([order isEqual:@"layout commit after "]); CHECK(again);
}
// The layer of a hidden window is drawn once it is marked, and only then.
@interface Unseen : NSView { @public int times; BOOL whole; } @end
@implementation Unseen
- (void)drawRect:(NSRect)r { times++; whole = [NSView focusView] == self && NSContainsRect(CGContextGetClipBoundingBox(NSGraphicsContext.currentContext.CGContext), self.bounds); }
@end
static void unseen(void) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
  Unseen *v = [[Unseen alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)]; w.contentView = v; v.wantsLayer = YES;
#define TURN() [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.05] inMode:NSDefaultRunLoopMode dequeue:NO]
  TURN(); const int before = v->times; TURN(); CHECK(v->times == before);
  [v.layer setNeedsDisplayInRect:v.bounds]; v.needsDisplay = YES; TURN();
  CHECK(v->times == before + 1 && v->whole && !v.needsDisplay && !w.visible);
  [v.layer setNeedsDisplayInRect:v.bounds]; TURN(); TURN(); CHECK(v->times == before + 2);
  // Without a size it waits.
  [w setContentSize:NSMakeSize(200, 100)]; v.frameSize = NSZeroSize; TURN(); const int small = v->times;
  [v.layer setNeedsDisplayInRect:CGRectMake(0, 0, 1, 1)]; TURN(); CHECK(v->times == small && v.layer.needsDisplay);
  v.frameSize = NSMakeSize(50, 40); TURN(); CHECK(v->times == small + 1 && v->whole);
}

int main(void) { @autoreleasepool { [NSApplication sharedApplication]; tree(); painted(); shared(); turns(); views(); scaled(); pictures(); kinds(); phases(); unseen(); } printf("layers: %d checks, %d failures\n", checks, failures); return failures != 0; }
