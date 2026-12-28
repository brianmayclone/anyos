// The signs of messages: plain shapes that can be seen on dark and on light.
#import "signs.h"
#include <math.h>

enum { SIDE = 32 }; // the drawings below are made for this size

static void color(CGContextRef c, uint32_t rgb) { CGContextSetRGBFillColor(c, (rgb >> 16) / 255.0, (rgb >> 8 & 255) / 255.0, (rgb & 255) / 255.0, 1); }

static void bar(CGContextRef c, CGFloat y, CGFloat height) {
  CGPathRef p = CGPathCreateWithRoundedRect(CGRectMake(14.25, y, 3.5, height), 1.75, 1.75, NULL);
  CGContextAddPath(c, p);
  CGContextFillPath(c);
  CGPathRelease(p);
}
static void dot(CGContextRef c, CGFloat y) { CGContextFillEllipseInRect(c, CGRectMake(14, y, 4, 4)); }

/// A filled shape with equal sides and soft corners, the first one at `turn`.
static void shape(CGContextRef c, int corners, CGFloat y, CGFloat radius, CGFloat turn, uint32_t rgb) {
  CGMutablePathRef p = CGPathCreateMutable();
  for (int i = 0; i < corners; i++) {
    const CGFloat a = turn + 2 * M_PI * i / corners;
    (i ? CGPathAddLineToPoint : CGPathMoveToPoint)(p, NULL, 16 + radius * cos(a), y + radius * sin(a));
  }
  CGPathCloseSubpath(p);
  color(c, rgb);
  CGContextSetRGBStrokeColor(c, (rgb >> 16) / 255.0, (rgb >> 8 & 255) / 255.0, (rgb & 255) / 255.0, 1);
  CGContextSetLineJoin(c, kCGLineJoinRound);
  CGContextSetLineWidth(c, 4);
  CGContextAddPath(c, p);
  CGContextDrawPath(c, kCGPathFillStroke);
  CGPathRelease(p);
}

static void draw(CGContextRef c, uint32_t letters) {
  switch (letters) {
    case 'caut':
      shape(c, 3, 12.5, 14, M_PI_2, 0xF5A623);
      color(c, 0x2B2B2B);
      bar(c, 12, 10);
      dot(c, 6);
      break;
    case 'stop':
      shape(c, 8, 16, 12.5, M_PI / 8, 0xE0443E);
      color(c, 0xFFFFFF);
      bar(c, 13.5, 11);
      dot(c, 7);
      break;
    case 'note':
      color(c, 0x3B82F6);
      CGContextFillEllipseInRect(c, CGRectMake(2, 2, 28, 28));
      color(c, 0xFFFFFF);
      bar(c, 7, 11);
      dot(c, 20.5);
      break;
    case 'ques':
      color(c, 0x3B82F6);
      CGContextFillEllipseInRect(c, CGRectMake(2, 2, 28, 28));
      color(c, 0xFFFFFF);
      dot(c, 6.5);
      CGContextSetRGBStrokeColor(c, 1, 1, 1, 1);
      CGContextSetLineCap(c, kCGLineCapRound);
      CGContextSetLineWidth(c, 3.25);
      CGContextMoveToPoint(c, 11.5, 19.75);
      CGContextAddCurveToPoint(c, 11.5, 26, 20.5, 26, 20.5, 20);
      CGContextAddCurveToPoint(c, 20.5, 16.5, 16, 16.75, 16, 13.5);
      CGContextStrokePath(c);
      break;
  }
}

NSImage *MXESign(uint32_t letters) {
  NSWorkspace *w = [NSWorkspace sharedWorkspace];
  switch (letters) {
    case 'fldr': return [w iconForFileType:@"public.folder"];
    case 'APPL': return [w iconForFileType:@"app"];
    case 'docu': return [w iconForFileType:@"txt"];
    case 'caut': case 'stop': case 'note': case 'ques': break;
    default: return nil;
  }
  return [NSImage imageWithSize:NSMakeSize(SIDE, SIDE) flipped:NO drawingHandler:^BOOL(NSRect r) {
    CGContextRef c = [[NSGraphicsContext currentContext] CGContext];
    CGContextSaveGState(c);
    CGContextTranslateCTM(c, r.origin.x, r.origin.y);
    CGContextScaleCTM(c, r.size.width / SIDE, r.size.height / SIDE);
    draw(c, letters);
    CGContextRestoreGState(c);
    return YES;
  }];
}
