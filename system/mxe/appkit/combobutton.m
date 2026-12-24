// A button for the usual action, and beside it one that opens a menu with more.
#import "kit.h"
#import <AppKit/NSComboButton.h>

enum { ARROW = 20 };

@implementation NSComboButton {
  NSButton *_main, *_arrow;
  NSMenu *_choices;
  NSComboButtonStyle _look;
}
@synthesize imageScaling;
+ (instancetype)comboButtonWithTitle:(NSString *)t image:(NSImage *)i menu:(NSMenu *)m target:(id)o action:(SEL)a {
  NSComboButton *b = [[[self alloc] initWithFrame:NSZeroRect] autorelease];
  b.title = t ?: @"";
  b.image = i;
  if (m) b.menu = m;
  b.target = o;
  b.action = a;
  [b sizeToFit];
  return b;
}
+ (instancetype)comboButtonWithTitle:(NSString *)t menu:(NSMenu *)m target:(id)o action:(SEL)a {
  return [self comboButtonWithTitle:t image:nil menu:m target:o action:a];
}
+ (instancetype)comboButtonWithImage:(NSImage *)i menu:(NSMenu *)m target:(id)o action:(SEL)a {
  return [self comboButtonWithTitle:@"" image:i menu:m target:o action:a];
}
- (id)initWithFrame:(NSRect)r {
  if (!(self = [super initWithFrame:r])) return nil;
  _choices = [[NSMenu alloc] init];
  _main = [[NSButton buttonWithTitle:@"" target:self action:@selector(_press:)] retain];
  _arrow = [[NSButton buttonWithTitle:@"\u25be" target:self action:@selector(_open:)] retain];
  [self addSubview:_main];
  [self addSubview:_arrow];
  [self _arrange];
  return self;
}
- (void)dealloc {
  [_main release];
  [_arrow release];
  [_choices release];
  [super dealloc];
}

- (void)_arrange {
  NSRect all = [self bounds], main, arrow;
  NSDivideRect(all, &arrow, &main, MIN(ARROW, all.size.width), NSMaxXEdge);
  _main.frame = main;
  _arrow.frame = arrow;
}
- (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; [self _arrange]; }
- (NSSize)intrinsicContentSize {
  NSSize s = [_main intrinsicContentSize];
  if (s.width == NSViewNoIntrinsicMetric) s = [_main fittingSize];
  return NSMakeSize(s.width + ARROW, s.height);
}
- (void)sizeToFit { [self setFrameSize:[self intrinsicContentSize]]; }

- (void)_press:(id)sender {
  if (_look == NSComboButtonStyleUnified && ![self action]) [self _open:sender];
  else [self sendAction:[self action] to:[self target]];
}
- (void)_open:(id)sender {
  NSPoint below = NSMakePoint(0, [self isFlipped] ? NSMaxY([self bounds]) : 0);
  [_choices popUpMenuPositioningItem:nil atLocation:below inView:self];
}

- (void)setEnabled:(BOOL)y { [super setEnabled:y]; _main.enabled = _arrow.enabled = y; }
- (NSString *)title { return _main.title; }
- (void)setTitle:(NSString *)t { _main.title = t; [self _changed]; }
- (NSImage *)image { return _main.image; }
- (void)setImage:(NSImage *)i { _main.image = i; [self _changed]; }
- (void)_changed {
  BOOL text = [_main.title length] > 0;
  _main.imagePosition = !_main.image ? NSNoImage : text ? NSImageLeft : NSImageOnly;
  [self invalidateIntrinsicContentSize];
}
- (NSMenu *)menu { return _choices; }
- (void)setMenu:(NSMenu *)m { [m retain]; [_choices release]; _choices = m; }
- (NSComboButtonStyle)style { return _look; }
- (void)setStyle:(NSComboButtonStyle)s { _look = s; }
@end
