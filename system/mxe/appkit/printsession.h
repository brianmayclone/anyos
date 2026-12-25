// What the functions PM... work with, see small/HIServices/printing.m. The
// settings and the page format of an NSPrintInfo share its dictionary, so both
// ways to print see the same values.
#pragma once
#import <AppKit/NSPrinting.h>

@interface MXEPrintPaper : NSObject {
@public
  NSString *_id, *_title;
  CGFloat _width, _height; // upright
  CGFloat _margins[4];     // top, left, bottom, right
  BOOL _custom;
}
+ (NSArray *)all; // those that anyOS knows
+ (MXEPrintPaper *)paperWithSize:(NSSize)s; // in either direction; a custom one if no other fits
@end

@interface MXEPrintSettings : NSObject {
@public
  NSMutableDictionary *_values; // under the names of NSPrintInfo
}
- (id)initWithValues:(NSMutableDictionary *)d;
@end

@interface MXEPageFormat : MXEPrintSettings
- (MXEPrintPaper *)paper;
- (BOOL)wide;
- (void)setPaper:(MXEPrintPaper *)p wide:(BOOL)y;
@end

@interface MXEPrintSession : NSObject {
@public
  NSPrinter *_printer;
  MXEPrintSettings *_job; // while a document is open
  NSMutableData *_data;
  CGContextRef _context;
  BOOL _page;
  int _error;
}
@end

// Sends a finished document where the settings say: into a file, or to the
// printer if the user has confirmed that in the dialog.
BOOL MXEPrintDeliver(NSDictionary *values, NSData *pdf);
