// Colours that a program keeps by name in its asset catalog.
#import "view.h"

extern int mxe_catalog_color(const void *data, size_t n, const char *name, int dark, double *out);

@implementation NSColor (NSNamedColors)
// The look at the time of the question counts. A program that keeps the colour
// has to ask again when the desktop turns dark, as with its own pictures.
+ (NSColor *)colorNamed:(NSString *)n bundle:(NSBundle *)b {
  NSData *d = asset_catalog(b ? b : [NSBundle mainBundle]);
  double v[4];
  if (![n length] || ![d length] || !mxe_catalog_color([d bytes], [d length], [n UTF8String], display.dark, v)) return nil;
  return [self colorWithSRGBRed:v[0] green:v[1] blue:v[2] alpha:v[3]];
}
+ (NSColor *)colorNamed:(NSString *)n { return [self colorNamed:n bundle:nil]; }
@end
