// The look of a program, dark or light. It follows the desktop until the
// program wants one of its own.
#import "view.h"

static NSAppearance *wanted;
static void tell(NSView *v) {
  [v viewDidChangeEffectiveAppearance]; [v setNeedsDisplay:YES];
  for (NSView *s in [[[v subviews] copy] autorelease]) tell(s);
}
// Programs also read the setting of the desktop, which is only there when it is dark.
void tell_desktop_look(void) {
  if (display.dark) [[NSUserDefaults standardUserDefaults] registerDefaults:[NSDictionary dictionaryWithObject:@"Dark" forKey:@"AppleInterfaceStyle"]];
}
@implementation NSView (NSAppearances)
- (void)viewDidChangeEffectiveAppearance { }
@end
@implementation NSApplication (NSAppearances)
- (NSAppearance *)appearance { return wanted; }
- (NSAppearance *)effectiveAppearance { return [NSAppearance currentDrawingAppearance]; }
- (void)setAppearance:(NSAppearance *)a {
  if (a == wanted || [a isEqual:wanted]) return;
  const BOOL before = display.dark;
  [self willChangeValueForKey:@"effectiveAppearance"];
  [wanted autorelease]; wanted = [a retain];
  display_look(!a ? 0 : [[a name] rangeOfString:@"Dark"].length ? 1 : 2);
  [self didChangeValueForKey:@"effectiveAppearance"];
  if (before != display.dark) for (NSWindow *w in [self windows]) tell([w contentView]);
}
@end
