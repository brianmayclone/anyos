// Papers, settings, page formats and sessions for the functions PM....
#import "view.h"
#include <CoreGraphics/CGPDFContext.h>
#import "printsession.h"

@implementation MXEPrintPaper
+ (NSArray *)all {
  static NSArray *papers;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    NSMutableArray *a = [NSMutableArray array];
    NSPrinter *p = [NSPrintInfo defaultPrinter];
    for (NSString *n in [p stringListForKey:@"PageSize" inTable:@"PPD"]) {
      MXEPrintPaper *x = [[[self alloc] init] autorelease];
      NSSize s = [p pageSizeForPaper:n];
      x->_id = [n copy]; x->_title = [n copy]; x->_width = s.width; x->_height = s.height;
      for (int i = 0; i < 4; i++) x->_margins[i] = 12; // what most printers can reach
      [a addObject:x];
    }
    papers = [a copy];
  });
  return papers;
}
+ (MXEPrintPaper *)paperWithSize:(NSSize)s {
  CGFloat w = MIN(s.width, s.height), h = MAX(s.width, s.height);
  for (MXEPrintPaper *p in [self all]) if (fabs(p->_width - w) < 2 && fabs(p->_height - h) < 2) return p;
  MXEPrintPaper *x = [[[self alloc] init] autorelease];
  x->_id = [[NSString alloc] initWithFormat:@"%gx%g", w, h]; x->_title = [x->_id copy];
  x->_width = w; x->_height = h; x->_custom = YES;
  return x;
}
- (void)dealloc { [_id release]; [_title release]; [super dealloc]; }
@end

@implementation MXEPrintSettings
- (id)initWithValues:(NSMutableDictionary *)d { if ((self = [super init])) _values = [d retain]; return self; }
- (void)dealloc { [_values release]; [super dealloc]; }
@end

@implementation MXEPageFormat {
  MXEPrintPaper *_paper; // the last answer, which callers do not own
}
- (void)dealloc { [_paper release]; [super dealloc]; }
- (NSSize)_size { return [[_values objectForKey:NSPrintPaperSize] sizeValue]; }
- (BOOL)wide { return [[_values objectForKey:NSPrintOrientation] integerValue] == NSPaperOrientationLandscape; }
- (MXEPrintPaper *)paper {
  NSSize s = [self _size];
  CGFloat w = MIN(s.width, s.height), h = MAX(s.width, s.height);
  if (!_paper || fabs(_paper->_width - w) > .01 || fabs(_paper->_height - h) > .01) {
    [_paper release];
    _paper = [[MXEPrintPaper paperWithSize:s] retain];
  }
  return _paper;
}
- (void)setPaper:(MXEPrintPaper *)p wide:(BOOL)y {
  if (p != _paper) { [_paper release]; _paper = [p retain]; }
  [_values setObject:[NSValue valueWithSize:y ? NSMakeSize(p->_height, p->_width) : NSMakeSize(p->_width, p->_height)] forKey:NSPrintPaperSize];
  [_values setObject:[NSNumber numberWithInteger:y ? NSPaperOrientationLandscape : NSPaperOrientationPortrait] forKey:NSPrintOrientation];
  [_values setObject:p->_id forKey:NSPrintPaperName];
}
@end

@implementation MXEPrintSession
- (id)init { if ((self = [super init])) _printer = [[NSPrintInfo defaultPrinter] retain]; return self; }
- (void)dealloc {
  if (_context) { if (_page) CGContextEndPage(_context); CGPDFContextClose(_context); CGContextRelease(_context); }
  [_printer release]; [_job release]; [_data release]; [super dealloc];
}
@end
