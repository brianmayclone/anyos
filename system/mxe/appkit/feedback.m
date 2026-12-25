// Small classes for hardware and system windows that anyOS lacks: a trackpad
// that taps back, badges of menu items, actions for screen readers.
#import "view.h"
#import <objc/runtime.h>

@interface NSHapticFeedbackManager : NSObject
@end
@implementation NSHapticFeedbackManager
+ (id)defaultPerformer {
  static id only;
  if (!only) only = [[self alloc] init];
  return only;
}
- (void)performFeedbackPattern:(NSInteger)p performanceTime:(NSUInteger)t { }
@end

@interface NSMenuItemBadge : NSObject <NSCopying> { NSString *_text; NSInteger _count; }
@end
@implementation NSMenuItemBadge
- (id)initWithString:(NSString *)s {
  if ((self = [super init])) _text = [s copy];
  return self;
}
- (id)initWithCount:(NSInteger)n {
  if ((self = [self initWithString:[NSString stringWithFormat:@"%ld", (long)n]])) _count = n;
  return self;
}
+ (id)newItemsWithCount:(NSInteger)n { return [[[self alloc] initWithCount:n] autorelease]; }
+ (id)alertsWithCount:(NSInteger)n { return [self newItemsWithCount:n]; }
+ (id)updatesWithCount:(NSInteger)n { return [self newItemsWithCount:n]; }
- (NSString *)stringValue { return _text; }
- (NSInteger)itemCount { return _count; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)dealloc {
  [_text release];
  [super dealloc];
}
@end

@interface NSAccessibilityCustomAction : NSObject {
  NSString *_name;
  BOOL (^_handler)(void);
  __weak id _target; // not retained
  SEL _selector;
}
@end
@implementation NSAccessibilityCustomAction
- (id)initWithName:(NSString *)n handler:(BOOL (^)(void))b {
  if ((self = [super init])) {
    _name = [n copy];
    _handler = [b copy];
  }
  return self;
}
- (id)initWithName:(NSString *)n target:(id)t selector:(SEL)s {
  if ((self = [self initWithName:n handler:nil])) {
    _target = t;
    _selector = s;
  }
  return self;
}
- (NSString *)name { return _name; }
- (void)setName:(NSString *)n {
  [_name autorelease];
  _name = [n copy];
}
- (BOOL (^)(void))handler { return _handler; }
- (void)setHandler:(BOOL (^)(void))b {
  [_handler autorelease];
  _handler = [b copy];
}
- (id)target { return _target; }
- (void)setTarget:(id)t { _target = t; }
- (SEL)selector { return _selector; }
- (void)setSelector:(SEL)s { _selector = s; }
- (void)dealloc {
  [_name release];
  [_handler release];
  [super dealloc];
}
@end

// What a menu for sharing shows above its entries.
@interface NSPreviewRepresentingActivityItem : NSObject { id _item; NSString *_title; NSImage *_image, *_icon; }
@end
@implementation NSPreviewRepresentingActivityItem
- (id)initWithItem:(id)o title:(NSString *)t image:(NSImage *)i icon:(NSImage *)c {
  if ((self = [super init])) {
    _item = [o retain];
    _title = [t copy];
    _image = [i retain];
    _icon = [c retain];
  }
  return self;
}
- (id)item { return _item; }
- (NSString *)title { return _title; }
- (NSImage *)image { return _image; }
- (NSImage *)icon { return _icon; }
- (void)dealloc {
  [_item release];
  [_title release];
  [_image release];
  [_icon release];
  [super dealloc];
}
@end

// The menus of the desktop have no room for badges; they are kept for their owner.
#define KEPT(type, get, set, how) - (type)get { return objc_getAssociatedObject(self, @selector(get)); } - (void)set:(type)v { objc_setAssociatedObject(self, @selector(get), v, how); }
@implementation NSMenuItem (NSBadges)
KEPT(NSMenuItemBadge *, badge, setBadge, OBJC_ASSOCIATION_COPY)
KEPT(NSString *, identifier, setIdentifier, OBJC_ASSOCIATION_COPY)
@end
