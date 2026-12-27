// Questions and messages in a window of their own or as a sheet.
#import "view.h"

#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }

// The lines of a text in this width
static NSArray *wrapped(NSString *s, NSFont *f, CGFloat w) {
  NSMutableArray *a = [NSMutableArray array]; if (![s length]) return a; CTTypesetterRef t = CTTypesetterCreateWithAttributedString((CFAttributedStringRef)[[[NSAttributedString alloc] initWithString:s attributes:[NSDictionary dictionaryWithObject:f forKey:NSFontAttributeName]] autorelease]); NSUInteger i = 0; while (i < [s length]) { CFIndex n = CTTypesetterSuggestLineBreak(t, (CFIndex)i, w); if (n < 1) break; [a addObject:[[s substringWithRange:NSMakeRange(i, (NSUInteger)n)] stringByTrimmingCharactersInSet:[NSCharacterSet newlineCharacterSet]]]; i += (NSUInteger)n; } CFRelease(t); return a; }
@implementation NSAlert { NSString *_message, *_more; NSAlertStyle _style; NSView *_extra; NSMutableArray *_buttons; NSPanel *_panel; NSButton *_quiet; id _watcher; BOOL _asks, _helps; void (^_then)(NSModalResponse); }
// "Do not show this again"
- (BOOL)showsSuppressionButton { return _asks; } - (void)setShowsSuppressionButton:(BOOL)y { _asks = y; } - (NSButton *)suppressionButton { if (!_quiet) { _quiet = [[NSButton checkboxWithTitle:@"Don\u2019t show this message again" target:nil action:NULL] retain]; [_quiet sizeToFit]; } return _quiet; }
- (id)init { if ((self = [super init])) { _message = @"Alert"; _more = @""; _buttons = [[NSMutableArray alloc] init]; } return self; } - (void)dealloc { [_message release]; [_more release]; [_extra release]; [_quiet release]; [_buttons release]; [_panel release]; [_then release]; [super dealloc]; }
+ (NSAlert *)alertWithError:(NSError *)e { NSAlert *a = [[[self alloc] init] autorelease]; a.messageText = [e localizedDescription]; NSString *r = [e localizedRecoverySuggestion]; if (r) a.informativeText = r; return a; }
- (NSString *)messageText { return _message; } - (void)setMessageText:(NSString *)t { [_message autorelease]; _message = [t copy]; } - (NSString *)informativeText { return _more; } - (void)setInformativeText:(NSString *)t { [_more autorelease]; _more = [t copy]; } VALUE(NSAlertStyle, alertStyle, setAlertStyle, _style) VALUE(BOOL, showsHelp, setShowsHelp, _helps) VALUE(id, delegate, setDelegate, _watcher) - (NSView *)accessoryView { return _extra; } - (void)setAccessoryView:(NSView *)v { [_extra autorelease]; _extra = [v retain]; } - (NSArray *)buttons { return [NSArray arrayWithArray:_buttons]; } - (void)setIcon:(id)i { }
- (NSButton *)addButtonWithTitle:(NSString *)t { NSButton *b = [NSButton buttonWithTitle:t target:nil action:NULL]; NSInteger n = (NSInteger)[_buttons count]; [b setTag:NSAlertFirstButtonReturn + n]; if (!n) [b setKeyEquivalent:@"\r"]; else if ([t isEqual:@"Cancel"]) [b setKeyEquivalent:@"\033"]; [_buttons addObject:b]; return b; }
// The window exists as soon as somebody asks for it, Qt gives it a title before the alert has
// its text. What is in it is arranged when the alert appears.
- (NSWindow *)window { if (!_panel) { _panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 420, 120) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES]; [_panel setReleasedWhenClosed:NO]; } return _panel; }
- (void)layout {
  if (![_buttons count]) [self addButtonWithTitle:@"OK"];
  CGFloat w = 420, y = 20, wide = 0; for (NSButton *b in _buttons) { [b sizeToFit]; wide += [b frame].size.width + 10; }
  w = fmax(w, wide + 30); if (_extra) w = fmax(w, [_extra frame].size.width + 48);
  NSFont *bold = [NSFont boldSystemFontOfSize:15], *plain = [NSFont systemFontOfSize:13]; NSArray *one = wrapped(_message, bold, w - 56), *two = wrapped(_more, plain, w - 56);
  CGFloat h = 20 + 30 + 20 + 22 * [one count] + ([two count] ? 8 + 19 * [two count] : 0) + (_extra ? [_extra frame].size.height + 14 : 0) + (_asks ? 36 : 0) + 20;
  [[self window] setContentSize:NSMakeSize(w, h)]; NSView *v = [_panel contentView]; for (NSView *old in [NSArray arrayWithArray:[v subviews]]) [old removeFromSuperview];
  CGFloat x = w - 24; for (NSButton *b in _buttons) { NSSize s = [b frame].size; x -= s.width; [b setFrameOrigin:NSMakePoint(x, y)]; x -= 10; if (![b target]) { [b setTarget:self]; [b setAction:@selector(_pressed:)]; } [v addSubview:b]; }
  y += 30 + 20; if (_asks) { [[self suppressionButton] sizeToFit]; [_quiet setFrameOrigin:NSMakePoint(24, y)]; [v addSubview:_quiet]; y += 36; }
  if (_extra) { [_extra setFrameOrigin:NSMakePoint(24, y)]; [v addSubview:_extra]; y += [_extra frame].size.height + 14; }
  y = h - 20; for (int k = 0; k < 2; k++) { if (k && [two count]) y -= 8; for (NSString *t in k ? two : one) { NSTextField *l = [NSTextField labelWithString:t]; [l setFont:k ? plain : bold]; y -= k ? 19 : 22; [l setFrame:NSMakeRect(24, y, w - 48, k ? 19 : 22)]; [v addSubview:l]; } }
}
- (void)_pressed:(NSButton *)b { NSModalResponse r = [b tag]; if (!_then) { [NSApp stopModalWithCode:r]; return; } void (^f)(NSModalResponse) = _then; _then = nil; if ([_panel sheetParent]) [[_panel sheetParent] endSheet:_panel returnCode:r]; [_panel orderOut:nil]; f(r); [f release]; [self release]; }
- (NSModalResponse)runModal { [self layout]; NSModalResponse r = [NSApp runModalForWindow:[self window]]; [_panel close]; return r; }
- (void)beginSheetModalForWindow:(NSWindow *)w completionHandler:(void (^)(NSModalResponse))h { [self retain]; [_then release]; _then = h ? [h copy] : [^(NSModalResponse r) { } copy]; [self layout]; if (w) [w beginSheet:_panel completionHandler:nil]; else { [_panel center]; [_panel makeKeyAndOrderFront:nil]; } }
@end
