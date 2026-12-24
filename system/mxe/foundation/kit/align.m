// Rectangles on whole numbers.
#import <Foundation/Foundation.h>

enum { LOW = 1, HIGH = 4, LENGTH = 16 };

// How one of the options for this direction rounds a number. The first group is
// inward, the second outward, the third to the nearest number.
static BOOL rounded(double *v, unsigned long long how, unsigned part, BOOL up) {
  if (how & part) *v = up ? ceil(*v) : floor(*v);
  else if (how & (unsigned long long)part << 8) *v = up ? floor(*v) : ceil(*v);
  else if (how & (unsigned long long)part << 16) *v = floor(*v + 0.5);
  else return NO;
  return YES;
}
// Two of the three are given: where it begins, where it ends, how long it is.
static void side(double *from, double *length, unsigned long long how) {
  double low = *from, high = *from + *length, size = *length;
  BOOL has_low = rounded(&low, how, LOW, YES), has_high = rounded(&high, how, HIGH, NO), has_size = rounded(&size, how, LENGTH, NO);
  if (has_low + has_high + has_size != 2) [NSException raise:NSInvalidArgumentException format:@"NSIntegralRectWithOptions: two of three options are needed"];
  *from = has_low ? low : high - size;
  *length = fmax(has_size ? size : high - low, 0);
}

NSRect NSIntegralRectWithOptions(NSRect r, NSAlignmentOptions how) {
  double x = r.origin.x, y = r.origin.y, w = r.size.width, h = r.size.height;
  if (how & NSAlignRectFlipped && how & (NSAlignMinYNearest | NSAlignMaxYNearest | NSAlignHeightNearest)) y = -(y + h);
  side(&x, &w, how & ~NSAlignRectFlipped);
  side(&y, &h, (how & ~NSAlignRectFlipped) >> 1);
  if (how & NSAlignRectFlipped && how & (NSAlignMinYNearest | NSAlignMaxYNearest | NSAlignHeightNearest)) y = -(y + h);
  return NSMakeRect(x, y, w, h);
}
