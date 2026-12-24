// Items of the Touch Bar, which no computer with anyOS has. Programs only build them.
#import "kit.h"

@implementation NSGroupTouchBarItem
@synthesize groupTouchBar;
+ (NSGroupTouchBarItem *)groupItemWithIdentifier:(NSString *)i items:(NSArray *)all {
  NSGroupTouchBarItem *g = [[[self alloc] initWithIdentifier:i] autorelease];
  g.groupTouchBar.templateItems = [NSSet setWithArray:all];
  g.groupTouchBar.defaultItemIdentifiers = [all valueForKey:@"identifier"];
  return g;
}
- (id)initWithIdentifier:(NSString *)i {
  if ((self = [super initWithIdentifier:i])) groupTouchBar = [[NSTouchBar alloc] init];
  return self;
}
- (void)dealloc { [groupTouchBar release]; [super dealloc]; }
@end

@implementation NSSliderTouchBarItem
@synthesize slider, label;
- (id)initWithIdentifier:(NSString *)i {
  if ((self = [super initWithIdentifier:i])) slider = [[NSSlider alloc] init];
  return self;
}
- (void)dealloc { [slider release]; [label release]; [super dealloc]; }
- (NSView *)view { return slider; }
- (id)target { return slider.target; }
- (void)setTarget:(id)t { slider.target = t; }
- (SEL)action { return slider.action; }
- (void)setAction:(SEL)a { slider.action = a; }
- (double)doubleValue { return slider.doubleValue; }
- (void)setDoubleValue:(double)v { slider.doubleValue = v; }
@end

// There is no such bar here, so nobody can arrange it.
@implementation NSApplication (NSTouchBarCustomization)
- (BOOL)isAutomaticCustomizeTouchBarMenuItemEnabled { return NO; }
- (void)setAutomaticCustomizeTouchBarMenuItemEnabled:(BOOL)y { }
- (void)toggleTouchBarCustomizationPalette:(id)sender { }
@end

@interface NSSharingServicePickerTouchBarItem : NSTouchBarItem
@property (assign) id delegate;
@property (getter=isEnabled) BOOL enabled;
@property (copy) NSString *buttonTitle;
@property (retain) NSImage *buttonImage;
@end
@implementation NSSharingServicePickerTouchBarItem
@synthesize delegate = _delegate, enabled = _enabled, buttonTitle = _buttonTitle, buttonImage = _buttonImage;
- (void)dealloc { [_buttonTitle release]; [_buttonImage release]; [super dealloc]; }
@end
