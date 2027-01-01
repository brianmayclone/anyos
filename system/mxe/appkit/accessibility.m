// What views and cells tell about themselves to screen readers. It is only
// kept: there is no reader of Mac programs yet.
#import "kit.h"

#define KEPT(type, get, set, policy) \
  - (type)get { return objc_getAssociatedObject(self, @selector(get)); } \
  - (void)set:(type)v { objc_setAssociatedObject(self, @selector(get), v, policy); }
#define FLAG(get, set, normal) \
  - (BOOL)get { NSNumber *n = objc_getAssociatedObject(self, @selector(get)); return n ? [n boolValue] : normal; } \
  - (void)set:(BOOL)v { objc_setAssociatedObject(self, @selector(get), [NSNumber numberWithBool:v], OBJC_ASSOCIATION_RETAIN); }
#define TOLD(parent) \
  FLAG(isAccessibilityElement, setAccessibilityElement, NO) FLAG(isAccessibilityEnabled, setAccessibilityEnabled, YES) \
  FLAG(isAccessibilityHidden, setAccessibilityHidden, NO) \
  KEPT(NSString *, accessibilityLabel, setAccessibilityLabel, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityTitle, setAccessibilityTitle, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityHelp, setAccessibilityHelp, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityIdentifier, setAccessibilityIdentifier, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityRole, setAccessibilityRole, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilitySubrole, setAccessibilitySubrole, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityRoleDescription, setAccessibilityRoleDescription, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityValueDescription, setAccessibilityValueDescription, OBJC_ASSOCIATION_COPY) \
  KEPT(NSString *, accessibilityPlaceholderValue, setAccessibilityPlaceholderValue, OBJC_ASSOCIATION_COPY) \
  KEPT(id, accessibilityValue, setAccessibilityValue, OBJC_ASSOCIATION_RETAIN) \
  KEPT(id, accessibilityTitleUIElement, setAccessibilityTitleUIElement, OBJC_ASSOCIATION_RETAIN) \
  KEPT(NSArray *, accessibilityChildren, setAccessibilityChildren, OBJC_ASSOCIATION_COPY) \
  KEPT(NSArray *, accessibilitySharedFocusElements, setAccessibilitySharedFocusElements, OBJC_ASSOCIATION_COPY) \
  KEPT(NSArray *, accessibilityLinkedUIElements, setAccessibilityLinkedUIElements, OBJC_ASSOCIATION_COPY) \
  KEPT(NSArray *, accessibilityCustomRotors, setAccessibilityCustomRotors, OBJC_ASSOCIATION_COPY) \
  KEPT(NSArray *, accessibilityCustomActions, setAccessibilityCustomActions, OBJC_ASSOCIATION_COPY) \
  - (id)accessibilityParent { return parent; } \
  - (void)setAccessibilityParent:(id)p {} \
  - (NSRect)accessibilityFrame { NSValue *v = objc_getAssociatedObject(self, @selector(accessibilityFrame)); return v ? [v rectValue] : [self _shownFrame]; } \
  - (void)setAccessibilityFrame:(NSRect)r { objc_setAssociatedObject(self, @selector(accessibilityFrame), [NSValue valueWithRect:r], OBJC_ASSOCIATION_RETAIN); }

@interface NSObject (MXEShownFrame)
- (NSRect)_shownFrame;
@end

@implementation NSResponder (NSAccessibility)
TOLD([self nextResponder])
- (NSRect)_shownFrame {
  if ([self isKindOfClass:[NSWindow class]]) return [(NSWindow *)self frame];
  return [self isKindOfClass:[NSView class]] ? NSAccessibilityFrameInView((NSView *)self, [(NSView *)self bounds]) : NSZeroRect;
}
@end
// For a view, the focus of a reader is that of the keyboard.
@implementation NSView (MXEAccessibilityFocus)
- (BOOL)isAccessibilityFocused { return [[self window] firstResponder] == self; }
- (void)setAccessibilityFocused:(BOOL)y {
  NSWindow *w = [self window];
  if (y && [self acceptsFirstResponder]) [w makeFirstResponder:self];
  if (!y && [self isAccessibilityFocused]) [w makeFirstResponder:nil];
}
@end
@implementation NSCell (NSAccessibility)
TOLD([self controlView])
- (NSRect)_shownFrame { return [[self controlView] _shownFrame]; }
@end

@implementation NSWorkspace (NSAccessibility)
- (BOOL)isVoiceOverEnabled { return NO; }
- (BOOL)isSwitchControlEnabled { return NO; }
@end

NSRect NSAccessibilityFrameInView(NSView *v, NSRect r) {
  NSWindow *w = [v window];
  return w ? [w convertRectToScreen:[v convertRect:r toView:nil]] : NSZeroRect;
}
NSPoint NSAccessibilityPointInView(NSView *v, NSPoint p) { return NSAccessibilityFrameInView(v, NSMakeRect(p.x, p.y, 0, 0)).origin; }

// "AXTextArea" is spoken as "text area".
NSString *NSAccessibilityRoleDescription(NSString *r, NSString *s) {
  NSString *n = [s length] ? s : r;
  if (![n hasPrefix:@"AX"]) return n;
  NSMutableString *out = [NSMutableString string];
  for (NSUInteger i = 2; i < [n length]; i++) {
    unichar c = [n characterAtIndex:i];
    if (c >= 'A' && c <= 'Z') { if (i > 2) [out appendString:@" "]; c += 32; }
    [out appendFormat:@"%C", c];
  }
  return out;
}
NSString *NSAccessibilityRoleDescriptionForUIElement(id o) {
  return [o respondsToSelector:@selector(accessibilityRole)] ? NSAccessibilityRoleDescription([o accessibilityRole], nil) : nil;
}

// An element for screen readers that is no view. Nobody reads them yet, so it only keeps what it is told.
@interface NSAccessibilityElement : NSObject { NSMutableDictionary *_told; id _above; } @end
@implementation NSAccessibilityElement
+ (id)accessibilityElementWithRole:(NSString *)r frame:(NSRect)f label:(NSString *)l parent:(id)p { NSAccessibilityElement *e = [[[self alloc] init] autorelease]; [e setAccessibilityRole:r]; [e setAccessibilityLabel:l]; [e setAccessibilityFrame:f]; [e setAccessibilityParent:p]; return e; }
- (void)dealloc { [_told release]; [super dealloc]; } - (void)_tell:(id)v for:(NSString *)k { if (!_told) _told = [[NSMutableDictionary alloc] init]; if (v) [_told setObject:v forKey:k]; else [_told removeObjectForKey:k]; }
- (NSString *)accessibilityRole { return [_told objectForKey:@"role"]; } - (void)setAccessibilityRole:(NSString *)r { [self _tell:r for:@"role"]; } - (NSString *)accessibilityLabel { return [_told objectForKey:@"label"]; } - (void)setAccessibilityLabel:(NSString *)l { [self _tell:l for:@"label"]; }
- (NSRect)accessibilityFrame { return [[_told objectForKey:@"frame"] rectValue]; } - (void)setAccessibilityFrame:(NSRect)f { [self _tell:[NSValue valueWithRect:f] for:@"frame"]; } - (id)accessibilityParent { return _above; } - (void)setAccessibilityParent:(id)p { _above = p; } - (NSArray *)accessibilityChildren { return nil; } - (BOOL)isAccessibilityElement { return YES; }
@end
