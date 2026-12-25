// Printing. A view draws its pages into a PDF file, which goes to the print
// service of anyOS or becomes a file. The dialog is that of libanyui.
#import "view.h"
#import <AppKit/NSPrinting.h>
#import "printsession.h"
#include <CoreGraphics/CGPDFContext.h>
#define KEY(k) NSString *const k = @#k;
KEY(NSPrintPaperName) KEY(NSPrintPaperSize) KEY(NSPrintOrientation) KEY(NSPrintScalingFactor) KEY(NSPrintLeftMargin) KEY(NSPrintRightMargin) KEY(NSPrintTopMargin) KEY(NSPrintBottomMargin) KEY(NSPrintHorizontallyCentered) KEY(NSPrintVerticallyCentered)
KEY(NSPrintHorizontalPagination) KEY(NSPrintVerticalPagination) KEY(NSPrintPrinter) KEY(NSPrintCopies) KEY(NSPrintAllPages) KEY(NSPrintFirstPage) KEY(NSPrintLastPage) KEY(NSPrintMustCollate) KEY(NSPrintReversePageOrder) KEY(NSPrintJobDisposition) KEY(NSPrintJobSavingURL) KEY(NSPrintJobSavingFileNameExtensionHidden)
KEY(NSPrintPagesAcross) KEY(NSPrintPagesDown) KEY(NSPrintTime) KEY(NSPrintDetailedErrorReporting) KEY(NSPrintFaxNumber) KEY(NSPrintPrinterName) KEY(NSPrintSelectionOnly) KEY(NSPrintHeaderAndFooter) KEY(NSPrintSpoolJob) KEY(NSPrintPreviewJob) KEY(NSPrintSaveJob) KEY(NSPrintCancelJob) KEY(NSPrintOperationExistsException)
#define NUMBER(type, get, set, key, how, make) - (type)get { return [[_all objectForKey:key] how]; } - (void)set:(type)v { [_all setObject:[NSNumber make:v] forKey:key]; }
enum { MOST_PAGES = 5000 };

static const struct { const char *name, *old; CGFloat w, h; } papers[] = {{"iso-a4", "A4", 595.28, 841.89}, {"iso-a3", "A3", 841.89, 1190.55}, {"iso-a5", "A5", 419.53, 595.28}, {"na-letter", "Letter", 612, 792}, {"na-legal", "Legal", 612, 1008}};
static int paper_named(NSString *n) { for (int i = 0; i < 5; i++) if (n && ([n caseInsensitiveCompare:@(papers[i].name)] == 0 || [n caseInsensitiveCompare:@(papers[i].old)] == 0)) return i; return -1; }
static int paper_sized(NSSize s) { for (int i = 0; i < 5; i++) if (fabs(MIN(s.width, s.height) - papers[i].w) < 2 && fabs(MAX(s.width, s.height) - papers[i].h) < 2) return i; return -1; }

@implementation NSPrinter
+ (NSArray *)printerNames { return [NSArray arrayWithObject:@"anyOS"]; } + (NSArray *)printerTypes { return [NSArray arrayWithObject:@"PDF"]; }
+ (NSPrinter *)printerWithName:(NSString *)n { return [n isEqualToString:@"anyOS"] ? [[[self alloc] init] autorelease] : nil; } + (NSPrinter *)printerWithType:(NSString *)t { return [t isEqualToString:@"PDF"] ? [[[self alloc] init] autorelease] : nil; }
- (NSString *)name { return @"anyOS"; } - (NSString *)type { return @"PDF"; } - (NSInteger)languageLevel { return 3; } - (NSDictionary *)deviceDescription { return [NSDictionary dictionary]; } - (id)copyWithZone:(NSZone *)z { return [self retain]; }
// The description that a PostScript printer would have, as far as programs ask: its papers.
- (NSInteger)statusForTable:(NSString *)t { return [t isEqualToString:@"PPD"] ? 0 : 1; }
- (NSArray *)stringListForKey:(NSString *)k inTable:(NSString *)t { if (![t isEqualToString:@"PPD"] || ![k isEqualToString:@"PageSize"]) return nil; NSMutableArray *a = [NSMutableArray array]; for (size_t i = 0; i < sizeof papers / sizeof *papers; i++) [a addObject:@(papers[i].old)]; return a; }
- (NSString *)stringForKey:(NSString *)k inTable:(NSString *)t { return [[self stringListForKey:k inTable:t] firstObject]; } - (BOOL)isKey:(NSString *)k inTable:(NSString *)t { return [self stringListForKey:k inTable:t] != nil; }
- (NSSize)pageSizeForPaper:(NSString *)n { int i = paper_named(n); return i < 0 ? NSZeroSize : NSMakeSize(papers[i].w, papers[i].h); }
@end

static NSPrintInfo *shared_info;
@implementation NSPrintInfo { NSMutableDictionary *_all, *_settings; MXEPrintSession *_session; MXEPrintSettings *_choices; MXEPageFormat *_format; }
+ (NSPrintInfo *)sharedPrintInfo { if (!shared_info) shared_info = [[self alloc] init]; return shared_info; } + (void)setSharedPrintInfo:(NSPrintInfo *)i { [shared_info autorelease]; shared_info = [i retain]; } + (NSPrinter *)defaultPrinter { return [NSPrinter printerWithName:@"anyOS"]; }
- (id)initWithDictionary:(NSDictionary *)d {
  if (!(self = [super init])) return nil; NSString *land = [[NSLocale currentLocale] objectForKey:NSLocaleCountryCode]; int p = land && [[NSArray arrayWithObjects:@"US", @"CA", @"MX", nil] containsObject:land] ? 3 : 0; NSNumber *side = [NSNumber numberWithDouble:72], *top = [NSNumber numberWithDouble:90], *one = [NSNumber numberWithInt:1], *no = [NSNumber numberWithInt:0]; _settings = [[NSMutableDictionary alloc] init];
  _all = [[NSMutableDictionary alloc] initWithObjectsAndKeys:@(papers[p].name), NSPrintPaperName, [NSValue valueWithSize:NSMakeSize(papers[p].w, papers[p].h)], NSPrintPaperSize, no, NSPrintOrientation, one, NSPrintScalingFactor, side, NSPrintLeftMargin, side, NSPrintRightMargin, top, NSPrintTopMargin, top, NSPrintBottomMargin, one, NSPrintHorizontallyCentered, one, NSPrintVerticallyCentered,
    [NSNumber numberWithInt:NSPrintingPaginationModeClip], NSPrintHorizontalPagination, no, NSPrintVerticalPagination, [NSPrinter printerWithName:@"anyOS"], NSPrintPrinter, one, NSPrintCopies, one, NSPrintAllPages, one, NSPrintFirstPage, [NSNumber numberWithInt:INT_MAX], NSPrintLastPage, one, NSPrintMustCollate, NSPrintSpoolJob, NSPrintJobDisposition, nil];
  if (d) [_all addEntriesFromDictionary:d]; return self;
}
- (id)init { return [self initWithDictionary:nil]; } - (void)dealloc { [_all release]; [_settings release]; [_session release]; [_choices release]; [_format release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { NSPrintInfo *i = [[[self class] allocWithZone:z] initWithDictionary:_all]; [i->_settings addEntriesFromDictionary:_settings]; return i; }
// Archives of programs hold the values under the same names.
- (void)encodeWithCoder:(NSCoder *)c { NSMutableDictionary *d = [NSMutableDictionary dictionaryWithDictionary:_all]; [d removeObjectForKey:NSPrintPrinter]; if ([c allowsKeyedCoding]) [c encodeObject:d forKey:@"NSAttributes"]; else [c encodeObject:d]; }
- (id)initWithCoder:(NSCoder *)c { id d = [c allowsKeyedCoding] ? [c decodeObjectForKey:@"NSAttributes"] : [c decodeObject]; return [self initWithDictionary:[d isKindOfClass:[NSDictionary class]] ? d : nil]; }
- (NSMutableDictionary *)dictionary { return _all; } - (NSMutableDictionary *)printSettings { return _settings; }
- (NSString *)paperName { return [_all objectForKey:NSPrintPaperName]; } - (void)setPaperName:(NSString *)n { int i = paper_named(n); if (n) [_all setObject:n forKey:NSPrintPaperName]; else [_all removeObjectForKey:NSPrintPaperName]; if (i >= 0) [self _paper:NSMakeSize(papers[i].w, papers[i].h) wide:[self orientation] == NSPaperOrientationLandscape]; }
- (NSSize)paperSize { return [[_all objectForKey:NSPrintPaperSize] sizeValue]; } - (void)_paper:(NSSize)s wide:(BOOL)w { CGFloat a = MIN(s.width, s.height), b = MAX(s.width, s.height); [_all setObject:[NSValue valueWithSize:w ? NSMakeSize(b, a) : NSMakeSize(a, b)] forKey:NSPrintPaperSize]; [_all setObject:[NSNumber numberWithInt:w] forKey:NSPrintOrientation]; }
- (void)setPaperSize:(NSSize)s { if (!(s.width > 0 && s.height > 0)) return; [_all setObject:[NSValue valueWithSize:s] forKey:NSPrintPaperSize]; [_all setObject:[NSNumber numberWithInt:s.width > s.height] forKey:NSPrintOrientation]; int i = paper_sized(s); if (i >= 0) [_all setObject:@(papers[i].name) forKey:NSPrintPaperName]; else [_all removeObjectForKey:NSPrintPaperName]; }
- (NSPaperOrientation)orientation { return [[_all objectForKey:NSPrintOrientation] integerValue]; } - (void)setOrientation:(NSPaperOrientation)o { [self _paper:[self paperSize] wide:o == NSPaperOrientationLandscape]; }
NUMBER(CGFloat, scalingFactor, setScalingFactor, NSPrintScalingFactor, doubleValue, numberWithDouble) NUMBER(CGFloat, leftMargin, setLeftMargin, NSPrintLeftMargin, doubleValue, numberWithDouble) NUMBER(CGFloat, rightMargin, setRightMargin, NSPrintRightMargin, doubleValue, numberWithDouble)
NUMBER(CGFloat, topMargin, setTopMargin, NSPrintTopMargin, doubleValue, numberWithDouble) NUMBER(CGFloat, bottomMargin, setBottomMargin, NSPrintBottomMargin, doubleValue, numberWithDouble) NUMBER(BOOL, isHorizontallyCentered, setHorizontallyCentered, NSPrintHorizontallyCentered, boolValue, numberWithBool)
NUMBER(BOOL, isVerticallyCentered, setVerticallyCentered, NSPrintVerticallyCentered, boolValue, numberWithBool) NUMBER(BOOL, isSelectionOnly, setSelectionOnly, NSPrintSelectionOnly, boolValue, numberWithBool)
NUMBER(NSPrintingPaginationMode, horizontalPagination, setHorizontalPagination, NSPrintHorizontalPagination, unsignedIntegerValue, numberWithUnsignedInteger) NUMBER(NSPrintingPaginationMode, verticalPagination, setVerticalPagination, NSPrintVerticalPagination, unsignedIntegerValue, numberWithUnsignedInteger)
- (NSString *)jobDisposition { return [_all objectForKey:NSPrintJobDisposition]; } - (void)setJobDisposition:(NSString *)s { if (s) [_all setObject:s forKey:NSPrintJobDisposition]; } - (NSPrinter *)printer { return [_all objectForKey:NSPrintPrinter]; } - (void)setPrinter:(NSPrinter *)p { if (p) [_all setObject:p forKey:NSPrintPrinter]; }
- (NSRect)imageablePageBounds { NSSize s = [self paperSize]; return NSInsetRect(NSMakeRect(0, 0, s.width, s.height), 12, 12); } // what most printers can reach
- (NSString *)localizedPaperName { int i = paper_named([self paperName]); return i < 0 ? [self paperName] : @(papers[i].old); } - (void)setUpPrintOperationDefaultValues { }
- (void *)PMPrintSession { if (!_session) _session = [[MXEPrintSession alloc] init]; return _session; }
- (void *)PMPageFormat { if (!_format) _format = [[MXEPageFormat alloc] initWithValues:_all]; return _format; }
- (void *)PMPrintSettings { if (!_choices) _choices = [[MXEPrintSettings alloc] initWithValues:_all]; return _choices; }
- (void)updateFromPMPageFormat { } - (void)updateFromPMPrintSettings { } // they have the same dictionary
@end

// ---- The dialog

static int confirmed; // dialogs that ended with "Print" and whose job is still to come
@implementation MXEPrintDialog { NSPrintInfo *_info; NSString *_job; NSWindow *_owner; BOOL _setup, _open; void (^_then)(BOOL); }
- (id)initWithInfo:(NSPrintInfo *)i setup:(BOOL)y title:(NSString *)t { if ((self = [super initWithContentRect:NSMakeRect(0, 0, 460, 300) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES])) { [self setReleasedWhenClosed:NO]; _info = [i retain]; _setup = y; _job = [t copy]; } return self; }
- (void)dealloc { [_info release]; [_job release]; [_owner release]; [_then release]; [super dealloc]; }
- (BOOL)isVisible { return _open; } - (void)center { } - (BOOL)canBecomeKeyWindow { return NO; } - (void)makeKeyAndOrderFront:(id)s { [self orderFrontRegardless]; } - (void)orderFront:(id)s { [self orderFrontRegardless]; } - (void)orderOut:(id)s { }
- (void)orderFrontRegardless {
  if (_open) return; _open = YES; NSDictionary *d = [_info dictionary]; NSSize s = [_info paperSize]; BOOL all = [[d objectForKey:NSPrintAllPages] boolValue]; NSWindow *o = _owner ? _owner : [NSApp keyWindow]; long last = [[d objectForKey:NSPrintLastPage] longValue]; NSData *t = [_job ? _job : @"" dataUsingEncoding:NSUTF8StringEncoding];
  int32_t v[8] = {o && o != self ? (int32_t)[o windowNumber] : 0, _setup, MAX(1, [[d objectForKey:NSPrintCopies] intValue]), all ? 0 : MAX(1, [[d objectForKey:NSPrintFirstPage] intValue]), all ? 0 : (int32_t)MIN(last, 9999), [_info orientation] == NSPaperOrientationLandscape, (int32_t)lrint(MIN(s.width, s.height) * 100), (int32_t)lrint(MAX(s.width, s.height) * 100)};
  NSMutableData *m = [NSMutableData dataWithBytes:v length:sizeof v]; [m appendData:t]; display_send(MESSAGE_PRINT, (uint32_t)_number, [m bytes], [m length]);
}
- (void)_printed:(NSString *)text event:(const Event *)e {
  if (!_open) return; _open = NO; int target = e->v[0]; if (target) {
    NSArray *a = [text componentsSeparatedByString:@" "]; if ([a count] == 2) [_info _paper:NSMakeSize([[a objectAtIndex:0] doubleValue], [[a objectAtIndex:1] doubleValue]) wide:e->v[4] != 0]; int i = paper_sized([_info paperSize]); if (i >= 0) [[_info dictionary] setObject:@(papers[i].name) forKey:NSPrintPaperName]; else [[_info dictionary] removeObjectForKey:NSPrintPaperName];
    if (!_setup) { NSMutableDictionary *d = [_info dictionary]; BOOL all = e->v[2] == 0; [d setObject:[NSNumber numberWithInt:MAX(1, e->v[1])] forKey:NSPrintCopies]; [d setObject:[NSNumber numberWithBool:all] forKey:NSPrintAllPages]; [d setObject:[NSNumber numberWithInt:all ? 1 : e->v[2]] forKey:NSPrintFirstPage]; [d setObject:[NSNumber numberWithInt:all || e->v[3] >= 9999 ? INT_MAX : e->v[3]] forKey:NSPrintLastPage];
      if (target == 1) { confirmed++; [_info setJobDisposition:NSPrintSpoolJob]; } else if (!(target = [self _file])) { [self _end:NO]; return; } }
  } [self _end:target != 0];
}
- (int)_file {
  NSSavePanel *p = [NSSavePanel savePanel]; [p setAllowedFileTypes:[NSArray arrayWithObject:@"pdf"]]; NSString *n = [[_job lastPathComponent] stringByDeletingPathExtension]; [p setNameFieldStringValue:[([n length] ? n : @"Document") stringByAppendingPathExtension:@"pdf"]]; if ([p runModal] != NSModalResponseOK) return 0;
  [_info setJobDisposition:NSPrintSaveJob]; [[_info dictionary] setObject:[p URL] forKey:NSPrintJobSavingURL]; return 2;
}
- (void)_end:(BOOL)y { if (!_then) { if ([NSApp modalWindow] == self) [NSApp stopModalWithCode:y ? NSModalResponseOK : NSModalResponseCancel]; return; } void (^f)(BOOL) = _then; _then = nil; f(y); [f release]; [self release]; }
- (BOOL)_run { return display.online && [NSApp runModalForWindow:self] == NSModalResponseOK; }
- (void)_runFor:(NSWindow *)w then:(void (^)(BOOL))f { [self retain]; _then = [f copy]; _owner = [w retain]; if (display.online) [self orderFrontRegardless]; else [self _end:NO]; }
@end
static void tell(id d, SEL s, id from, NSInteger y, void *c) { if (d && s) ((void (*)(id, SEL, id, NSInteger, void *))[d methodForSelector:s])(d, s, from, y, c); }

#define PANEL_PARTS \
  - (NSArray *)accessoryControllers { return _more ? [NSArray arrayWithArray:_more] : [NSArray array]; } - (void)addAccessoryController:(NSViewController *)c { if (!_more) _more = [[NSMutableArray alloc] init]; [_more addObject:c]; } - (void)removeAccessoryController:(NSViewController *)c { [_more removeObject:c]; } - (NSPrintInfo *)printInfo { return _info ? _info : [NSPrintInfo sharedPrintInfo]; } \
  - (NSInteger)runModal { NSPrintOperation *o = [NSPrintOperation currentOperation]; return [self runModalWithPrintInfo:o ? [o printInfo] : [NSPrintInfo sharedPrintInfo]]; }
@implementation NSPrintPanel { NSMutableArray *_more; NSPrintInfo *_info; NSPrintPanelOptions _options; NSString *_help, *_hint, *_button; }
+ (NSPrintPanel *)printPanel { return [[[self alloc] init] autorelease]; } - (id)init { if ((self = [super init])) _options = NSPrintPanelShowsCopies | NSPrintPanelShowsPageRange | NSPrintPanelShowsPreview; return self; } - (void)dealloc { [_more release]; [_info release]; [_help release]; [_hint release]; [_button release]; [super dealloc]; }
PANEL_PARTS - (NSPrintPanelOptions)options { return _options; } - (void)setOptions:(NSPrintPanelOptions)o { _options = o; } - (NSString *)helpAnchor { return _help; } - (void)setHelpAnchor:(NSString *)s { [_help autorelease]; _help = [s copy]; } - (NSString *)jobStyleHint { return _hint; } - (void)setJobStyleHint:(NSString *)s { [_hint autorelease]; _hint = [s copy]; }
- (NSString *)defaultButtonTitle { return _button; } - (void)setDefaultButtonTitle:(NSString *)s { [_button autorelease]; _button = [s copy]; } - (void)updateFromPrintInfo { } - (void)finalWritePrintInfo { }
- (MXEPrintDialog *)_dialog:(NSPrintInfo *)i { [_info autorelease]; _info = [i retain]; return [[[MXEPrintDialog alloc] initWithInfo:i setup:NO title:[[NSPrintOperation currentOperation] jobTitle]] autorelease]; }
- (NSInteger)runModalWithPrintInfo:(NSPrintInfo *)i { return [[self _dialog:i] _run] ? NSModalResponseOK : NSModalResponseCancel; }
- (void)beginSheetWithPrintInfo:(NSPrintInfo *)i modalForWindow:(NSWindow *)w delegate:(id)d didEndSelector:(SEL)s contextInfo:(void *)c { [[self _dialog:i] _runFor:w then:^(BOOL y) { tell(d, s, self, y ? NSModalResponseOK : NSModalResponseCancel, c); }]; }
@end
@implementation NSPageLayout { NSMutableArray *_more; NSPrintInfo *_info; }
+ (NSPageLayout *)pageLayout { return [[[self alloc] init] autorelease]; } - (void)dealloc { [_more release]; [_info release]; [super dealloc]; }
PANEL_PARTS - (MXEPrintDialog *)_dialog:(NSPrintInfo *)i { [_info autorelease]; _info = [i retain]; return [[[MXEPrintDialog alloc] initWithInfo:i setup:YES title:nil] autorelease]; } - (NSInteger)runModalWithPrintInfo:(NSPrintInfo *)i { return [[self _dialog:i] _run] ? NSModalResponseOK : NSModalResponseCancel; }
- (void)beginSheetWithPrintInfo:(NSPrintInfo *)i modalForWindow:(NSWindow *)w delegate:(id)d didEndSelector:(SEL)s contextInfo:(void *)c { [[self _dialog:i] _runFor:w then:^(BOOL y) { tell(d, s, self, y ? NSModalResponseOK : NSModalResponseCancel, c); }]; }
@end

// ---- Text on pages: a text view shows its text with the desktop, here it is set in lines of its own.

@interface MXETextPages : NSView { NSAttributedString *_text; CTFramesetterRef _setter; NSMutableArray *_frames; NSSize _page; }
@end
@implementation MXETextPages
- (id)initWithText:(NSTextView *)v page:(NSSize)s {
  if (!(self = [super initWithFrame:NSMakeRect(0, 0, s.width, s.height)])) return nil; NSMutableAttributedString *t = [[[NSMutableAttributedString alloc] initWithAttributedString:[v textStorage]] autorelease]; NSRange all = NSMakeRange(0, [t length]); NSFont *f = [v font] ? [v font] : [NSFont userFontOfSize:0]; _page = s;
  [t enumerateAttribute:NSFontAttributeName inRange:all options:0 usingBlock:^(id a, NSRange r, BOOL *stop) { if (!a) [t addAttribute:NSFontAttributeName value:f range:r]; }]; _text = [t copy]; _setter = CTFramesetterCreateWithAttributedString((CFAttributedStringRef)_text); _frames = [[NSMutableArray alloc] init];
  CGPathRef p = CGPathCreateWithRect(CGRectMake(0, 0, s.width, s.height), NULL); for (CFIndex at = 0; at < (CFIndex)all.length && [_frames count] < MOST_PAGES;) { CTFrameRef frame = CTFramesetterCreateFrame(_setter, CFRangeMake(at, 0), p, NULL); CFRange r = CTFrameGetVisibleStringRange(frame); if (r.length > 0) [_frames addObject:(id)frame]; CFRelease(frame); if (r.length <= 0) break; at = r.location + r.length; } CGPathRelease(p);
  [self setFrame:NSMakeRect(0, 0, s.width, s.height * MAX(1, [_frames count]))]; return self;
}
- (void)dealloc { [_text release]; if (_setter) CFRelease(_setter); [_frames release]; [super dealloc]; } - (BOOL)knowsPageRange:(NSRangePointer)r { *r = NSMakeRange(1, MAX(1, [_frames count])); return YES; } - (NSRect)rectForPage:(NSInteger)n { return NSMakeRect(0, (n - 1) * _page.height, _page.width, _page.height); }
- (void)drawRect:(NSRect)r { CGContextRef c = [[NSGraphicsContext currentContext] CGContext]; NSUInteger n = (NSUInteger)lrint(r.origin.y / _page.height); if (n >= [_frames count]) return; CGContextSaveGState(c); CGContextTranslateCTM(c, 0, n * _page.height); CGContextSetTextMatrix(c, CGAffineTransformIdentity); CTFrameDraw((CTFrameRef)[_frames objectAtIndex:n], c); CGContextRestoreGState(c); }
@end

// ---- The operation

static NSPrintOperation *current;
@implementation NSPrintOperation { NSView *_view, *_shown; NSPrintInfo *_info; NSPrintPanel *_panel; NSString *_title, *_path; NSMutableData *_data; NSGraphicsContext *_context; NSRect _rect; BOOL _quiet, _hidden, _thread, _copying; NSRange _range; NSInteger _page; NSPrintingPageOrder _order; }
- (id)_view:(NSView *)v info:(NSPrintInfo *)i { if ((self = [super init])) { _view = [v retain]; _info = i ? [i copy] : [[NSPrintInfo sharedPrintInfo] copy]; _order = NSAscendingPageOrder; } return self; }
- (void)dealloc { [_view release]; [_shown release]; [_info release]; [_panel release]; [_title release]; [_path release]; [_data release]; [_context release]; [super dealloc]; }
+ (NSPrintOperation *)printOperationWithView:(NSView *)v { return [self printOperationWithView:v printInfo:[NSPrintInfo sharedPrintInfo]]; } + (NSPrintOperation *)printOperationWithView:(NSView *)v printInfo:(NSPrintInfo *)i { return [[[self alloc] _view:v info:i] autorelease]; }
+ (NSPrintOperation *)PDFOperationWithView:(NSView *)v insideRect:(NSRect)r toData:(NSMutableData *)d printInfo:(NSPrintInfo *)i { NSPrintOperation *o = [[[self alloc] _view:v info:i] autorelease]; o->_copying = o->_quiet = YES; o->_rect = r; o->_data = [d retain]; return o; }
+ (NSPrintOperation *)PDFOperationWithView:(NSView *)v insideRect:(NSRect)r toData:(NSMutableData *)d { return [self PDFOperationWithView:v insideRect:r toData:d printInfo:nil]; }
+ (NSPrintOperation *)PDFOperationWithView:(NSView *)v insideRect:(NSRect)r toPath:(NSString *)p printInfo:(NSPrintInfo *)i { NSPrintOperation *o = [self PDFOperationWithView:v insideRect:r toData:[NSMutableData data] printInfo:i]; o->_path = [p copy]; return o; }
+ (NSPrintOperation *)currentOperation { return current; } + (void)setCurrentOperation:(NSPrintOperation *)o { [current autorelease]; current = [o retain]; }
- (NSView *)view { return _view; } - (NSPrintInfo *)printInfo { return _info; } - (void)setPrintInfo:(NSPrintInfo *)i { if (i != _info) { [_info autorelease]; _info = [i copy]; } } - (NSPrintPanel *)printPanel { if (!_panel) _panel = [[NSPrintPanel alloc] init]; return _panel; } - (void)setPrintPanel:(NSPrintPanel *)p { [_panel autorelease]; _panel = [p retain]; }
- (NSString *)jobTitle { return [_title length] ? _title : [_view printJobTitle]; } - (void)setJobTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; } - (BOOL)showsPrintPanel { return !_quiet; } - (void)setShowsPrintPanel:(BOOL)y { _quiet = !y; } - (BOOL)showsProgressPanel { return !_hidden; } - (void)setShowsProgressPanel:(BOOL)y { _hidden = !y; }
- (BOOL)canSpawnSeparateThread { return _thread; } - (void)setCanSpawnSeparateThread:(BOOL)y { _thread = y; } - (NSPrintingPageOrder)pageOrder { return _order; } - (void)setPageOrder:(NSPrintingPageOrder)o { _order = o; } - (BOOL)isCopyingOperation { return _copying; } - (NSRange)pageRange { return _range; } - (NSInteger)currentPage { return _page; }
- (NSGraphicsContext *)context { return _context; } - (NSGraphicsContext *)createContext { return _context; } - (void)destroyContext { [_context release]; _context = nil; } - (BOOL)deliverResult { return YES; } - (void)cleanUpOperation { if (current == self) [NSPrintOperation setCurrentOperation:nil]; } - (NSPrintRenderingQuality)preferredRenderingQuality { return NSPrintRenderingQualityBest; }

- (void)_page:(NSRect)r in:(NSRect)paper at:(NSPoint)p scale:(CGFloat)k {
  CGContextRef c = [_context CGContext]; NSView *v = _shown; BOOL flip = [v isFlipped]; CGContextBeginPage(c, &paper); CGContextSaveGState(c); NSRect to = NSMakeRect(p.x, p.y, r.size.width * k, r.size.height * k);
  [NSGraphicsContext saveGraphicsState]; NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithCGContext:c flipped:flip]; [NSGraphicsContext setCurrentContext:g];
  @try {
    if (!_copying) { CGContextSaveGState(c); [v drawPageBorderWithSize:paper.size]; CGContextRestoreGState(c); }
    CGContextTranslateCTM(c, to.origin.x, to.origin.y); CGContextScaleCTM(c, k, k); if (flip) { CGContextTranslateCTM(c, 0, r.size.height); CGContextScaleCTM(c, 1, -1); } CGContextTranslateCTM(c, -r.origin.x, -r.origin.y); CGContextClipToRect(c, r); [v beginPageInRect:r atPlacement:p]; [v displayRectIgnoringOpacity:r inContext:g]; [v endPage];
  } @finally { [NSGraphicsContext restoreGraphicsState]; CGContextRestoreGState(c); CGContextEndPage(c); }
}
// Cuts [from, to) into pieces of at most `room`, where the view likes it.
static NSArray *cuts(NSView *v, CGFloat from, CGFloat to, CGFloat room, BOOL down, NSPrintingPaginationMode m) {
  NSMutableArray *a = [NSMutableArray array]; if (m != NSPrintingPaginationModeAutomatic || room <= 0) { [a addObject:[NSNumber numberWithDouble:from]]; [a addObject:[NSNumber numberWithDouble:m == NSPrintingPaginationModeClip && room > 0 ? MIN(to, from + room) : to]]; return a; }
  for (CGFloat at = from; [a addObject:[NSNumber numberWithDouble:at]], at < to - .01 && [a count] <= MOST_PAGES;) { CGFloat end = MIN(at + room, to), next = end; if (end < to) { CGFloat limit = at + room * (1 - (down ? [v heightAdjustLimit] : [v widthAdjustLimit])); if (down) [v adjustPageHeightNew:&next top:at bottom:end limit:limit]; else [v adjustPageWidthNew:&next left:at right:end limit:limit]; if (!(next >= limit && next > at && next <= end)) next = end; } at = next; } return a;
}
- (BOOL)_draw:(NSMutableData *)out {
  NSSize s = [_info paperSize]; NSRect paper = _copying ? NSMakeRect(0, 0, MAX(1, _rect.size.width), MAX(1, _rect.size.height)) : NSMakeRect(0, 0, s.width, s.height); CGFloat left = [_info leftMargin], low = [_info bottomMargin], k = [_info scalingFactor] > 0 ? [_info scalingFactor] : 1; NSSize room = NSMakeSize(MAX(1, s.width - left - [_info rightMargin]), MAX(1, s.height - low - [_info topMargin]));
  _shown = [_view retain]; if (!_copying && [_view isKindOfClass:[NSTextView class]] && ![(NSTextView *)_view _draws]) { [_shown release]; _shown = [[MXETextPages alloc] initWithText:(NSTextView *)_view page:NSMakeSize(room.width / k, room.height / k)]; } NSView *v = _shown;
  NSString *title = [self jobTitle]; CGDataConsumerRef to = CGDataConsumerCreateWithCFData((CFMutableDataRef)out); CGContextRef c = CGPDFContextCreate(to, &paper, title ? (CFDictionaryRef)[NSDictionary dictionaryWithObject:title forKey:(id)kCGPDFContextTitle] : NULL); CGDataConsumerRelease(to); if (!c) return NO; _context = [[NSGraphicsContext graphicsContextWithCGContext:c flipped:NO] retain];
  @try {
    [v beginDocument]; if (_copying) { _page = 1; _range = NSMakeRange(1, 1); [self _page:_rect in:paper at:NSZeroPoint scale:1]; }
    else {
      NSRange known = NSMakeRange(1, 0); BOOL own = [v knowsPageRange:&known]; NSArray *xs = nil, *ys = nil; NSUInteger across = 1, count; NSRect b = [v bounds]; BOOL flip = [v isFlipped];
      if (own) count = known.length > MOST_PAGES ? MOST_PAGES : known.length;
      else {
        NSPrintingPaginationMode h = [_info horizontalPagination], w = [_info verticalPagination]; CGFloat fit = 1; if (h == NSPrintingPaginationModeFit && b.size.width * k > room.width) fit = room.width / (b.size.width * k); if (w == NSPrintingPaginationModeFit && b.size.height * k * fit > room.height) fit *= room.height / (b.size.height * k * fit); k *= fit;
        xs = cuts(v, NSMinX(b), NSMaxX(b), room.width / k, NO, h); if (flip || w != NSPrintingPaginationModeAutomatic) ys = cuts(v, NSMinY(b), NSMaxY(b), room.height / k, YES, w); else { NSMutableArray *m = [NSMutableArray array]; for (CGFloat y = NSMaxY(b); [m addObject:[NSNumber numberWithDouble:y]], y > NSMinY(b) + .01 && [m count] <= MOST_PAGES; y = MAX(NSMinY(b), y - room.height / k)); ys = m; }
        across = [xs count] - 1; count = across * ([ys count] - 1); known = NSMakeRange(1, count);
      }
      NSDictionary *d = [_info dictionary]; BOOL all = [[d objectForKey:NSPrintAllPages] boolValue]; NSInteger first = (NSInteger)known.location, last = first + (NSInteger)count - 1; if (!all) { first = MAX(first, [[d objectForKey:NSPrintFirstPage] integerValue]); last = MIN(last, [[d objectForKey:NSPrintLastPage] integerValue]); } _range = NSMakeRange((NSUInteger)first, last < first ? 0 : (NSUInteger)(last - first + 1));
      for (NSInteger n = first; n <= last; n++) { @autoreleasepool {
        _page = n; NSRect r; if (own) r = [v rectForPage:n]; else { NSUInteger i = (NSUInteger)(n - 1), x = i % across, y = i / across; CGFloat x0 = [[xs objectAtIndex:x] doubleValue], x1 = [[xs objectAtIndex:x + 1] doubleValue], y0 = [[ys objectAtIndex:y] doubleValue], y1 = [[ys objectAtIndex:y + 1] doubleValue]; r = NSMakeRect(x0, MIN(y0, y1), x1 - x0, fabs(y1 - y0)); }
        if (NSIsEmptyRect(r)) break; NSPoint p = [v locationOfPrintRect:NSMakeRect(r.origin.x, r.origin.y, r.size.width * k, r.size.height * k)]; [self _page:r in:paper at:p scale:k];
      } }
    } [v endDocument];
  } @finally { CGPDFContextClose(c); CGContextRelease(c); [self destroyContext]; [_shown release]; _shown = nil; _page = 0; } return [out length] > 0 && _range.length > 0;
}
- (BOOL)_deliver {
  NSString *how = [_info jobDisposition]; if (_copying) { NSMutableData *d = [NSMutableData data]; if (![self _draw:d]) return NO; [_data setData:d]; return !_path || [d writeToFile:_path atomically:YES]; } if ([how isEqualToString:NSPrintCancelJob]) return NO; NSMutableData *d = [NSMutableData data];
  if ([how isEqualToString:NSPrintSaveJob] || [how isEqualToString:NSPrintPreviewJob]) {
    id to = [[_info dictionary] objectForKey:NSPrintJobSavingURL]; NSString *p = [to isKindOfClass:[NSURL class]] ? [to path] : nil; if (!p && [how isEqualToString:NSPrintPreviewJob]) p = [NSTemporaryDirectory() stringByAppendingPathComponent:@"Print.pdf"]; if (!p || ![self _draw:d] || ![d writeToFile:p atomically:YES]) return NO; if ([how isEqualToString:NSPrintPreviewJob]) [[NSWorkspace sharedWorkspace] openFile:p]; return YES;
  }
  if (!confirmed || ![self _draw:d]) return NO; confirmed--; return display_print([d bytes], [d length], MAX(1, [[[_info dictionary] objectForKey:NSPrintCopies] intValue]));
}
// To the printer only what the user has confirmed in the dialog, also if the program does not want to ask.
- (BOOL)_asks { return !_copying && (!_quiet || ([[_info jobDisposition] isEqualToString:NSPrintSpoolJob] && !confirmed)); }
- (BOOL)runOperation { [[self retain] autorelease]; [NSPrintOperation setCurrentOperation:self]; BOOL y = NO; @try { y = (![self _asks] || [[self printPanel] runModalWithPrintInfo:_info] == NSModalResponseOK) && [self _deliver]; } @finally { [self cleanUpOperation]; } return y; }
- (void)runOperationModalForWindow:(NSWindow *)w delegate:(id)d didRunSelector:(SEL)s contextInfo:(void *)c {
  [self retain]; [NSPrintOperation setCurrentOperation:self]; void (^end)(BOOL) = ^(BOOL y) { @try { y = y && [self _deliver]; } @finally { [self cleanUpOperation]; } if (d && s) ((void (*)(id, SEL, id, BOOL, void *))[d methodForSelector:s])(d, s, self, y, c); [self release]; };
  if ([self _asks]) [[[[MXEPrintDialog alloc] initWithInfo:_info setup:NO title:[self jobTitle]] autorelease] _runFor:w then:end]; else end(YES);
}
@end

BOOL MXEPrintDeliver(NSDictionary *d, NSData *pdf) {
  NSString *how = [d objectForKey:NSPrintJobDisposition];
  if ([how isEqualToString:NSPrintSaveJob]) { id to = [d objectForKey:NSPrintJobSavingURL]; return [to isKindOfClass:[NSURL class]] && [pdf writeToURL:to atomically:YES]; }
  if (![how isEqualToString:NSPrintSpoolJob] || !confirmed) return NO;
  confirmed--;
  return display_print([pdf bytes], [pdf length], MAX(1, [[d objectForKey:NSPrintCopies] intValue]));
}

@implementation NSView (NSPrinting)
- (void)print:(id)s { [[NSPrintOperation printOperationWithView:self] runOperation]; } - (BOOL)knowsPageRange:(NSRangePointer)r { return NO; } - (NSRect)rectForPage:(NSInteger)n { return NSZeroRect; } - (CGFloat)heightAdjustLimit { return .2; } - (CGFloat)widthAdjustLimit { return .2; }
- (NSString *)printJobTitle { NSString *t = [[self window] title]; return [t length] ? t : [[NSProcessInfo processInfo] processName]; } - (NSAttributedString *)pageHeader { return [[[NSAttributedString alloc] initWithString:[self printJobTitle]] autorelease]; } - (NSAttributedString *)pageFooter { return [[[NSAttributedString alloc] initWithString:@""] autorelease]; }
- (NSPoint)locationOfPrintRect:(NSRect)r {
  NSPrintInfo *i = [[NSPrintOperation currentOperation] printInfo]; NSSize s = [i paperSize]; CGFloat w = s.width - [i leftMargin] - [i rightMargin], h = s.height - [i topMargin] - [i bottomMargin]; if (!i) return NSZeroPoint;
  return NSMakePoint([i leftMargin] + ([i isHorizontallyCentered] ? MAX(0, w - r.size.width) / 2 : 0), [i isVerticallyCentered] ? [i bottomMargin] + (h - r.size.height) / 2 : s.height - [i topMargin] - r.size.height);
}
- (void)adjustPageWidthNew:(CGFloat *)n left:(CGFloat)a right:(CGFloat)b limit:(CGFloat)l { *n = b; for (NSView *v in [self subviews]) { NSRect f = [v frame]; if (NSMinX(f) < *n && NSMaxX(f) > *n && NSMinX(f) >= l) *n = NSMinX(f); } }
- (void)adjustPageHeightNew:(CGFloat *)n top:(CGFloat)a bottom:(CGFloat)b limit:(CGFloat)l { *n = b; for (NSView *v in [self subviews]) { NSRect f = [v frame]; if (NSMinY(f) < *n && NSMaxY(f) > *n && NSMinY(f) >= l) *n = NSMinY(f); } }
- (void)drawPageBorderWithSize:(NSSize)s { } - (void)beginDocument { } - (void)endDocument { } - (void)beginPageInRect:(NSRect)r atPlacement:(NSPoint)p { } - (void)endPage { }
- (NSData *)dataWithPDFInsideRect:(NSRect)r { NSMutableData *d = [NSMutableData data]; NSPrintOperation *old = [[current retain] autorelease]; [[NSPrintOperation PDFOperationWithView:self insideRect:r toData:d] runOperation]; if (old) [NSPrintOperation setCurrentOperation:old]; return d; }
- (void)writePDFInsideRect:(NSRect)r toPasteboard:(NSPasteboard *)p { [p setData:[self dataWithPDFInsideRect:r] forType:NSPasteboardTypePDF]; }
@end
@implementation NSWindow (NSPrinting)
- (void)print:(id)s { [[self contentView] print:s]; } - (NSData *)dataWithPDFInsideRect:(NSRect)r { return [[self contentView] dataWithPDFInsideRect:r]; }
@end
@implementation NSGraphicsContext (NSPrinting)
+ (BOOL)currentContextDrawingToScreen { return [[self currentContext] isDrawingToScreen]; } - (BOOL)isDrawingToScreen { return CGBitmapContextGetData([self CGContext]) != NULL; }
@end
