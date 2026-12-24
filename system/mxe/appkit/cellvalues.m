// Settings of cells. A cell in a control hands them to the control; one that
// a program made for itself keeps them.
#import "view.h"
#include <objc/runtime.h>

@interface NSCell (Owner)
- (NSControl *)_owner;
@end

#define BOTH(type, get, set, Set, box, unbox, first) \
    - (type)get { \
        id o = [self _owner]; \
        if ([o respondsToSelector:@selector(get)]) return [o get]; \
        NSNumber *n = objc_getAssociatedObject(self, @selector(get)); \
        return n ? (type)[n unbox] : first; \
    } \
    - (void)Set:(type)v { \
        objc_setAssociatedObject(self, @selector(get), [NSNumber box:v], OBJC_ASSOCIATION_RETAIN); \
        id o = [self _owner]; \
        if ([o respondsToSelector:@selector(Set:)]) [o Set:v]; \
    }
#define FLAG(get, Set, first) BOTH(BOOL, get, _, Set, numberWithBool, boolValue, first)
#define COUNT(type, get, Set, first) BOTH(type, get, _, Set, numberWithInteger, integerValue, first)

@implementation NSCell (NSSettings)
FLAG(sendsActionOnEndEditing, setSendsActionOnEndEditing, NO)
FLAG(isContinuous, setContinuous, NO)
FLAG(refusesFirstResponder, setRefusesFirstResponder, NO)
FLAG(allowsUndo, setAllowsUndo, YES)
FLAG(importsGraphics, setImportsGraphics, NO)
FLAG(allowsEditingTextAttributes, setAllowsEditingTextAttributes, NO)
FLAG(allowsMixedState, setAllowsMixedState, NO)
FLAG(showsFirstResponder, setShowsFirstResponder, NO)
COUNT(NSInteger, baseWritingDirection, setBaseWritingDirection, -1)
COUNT(NSUInteger, focusRingType, setFocusRingType, 0)
COUNT(NSUInteger, controlTint, setControlTint, 0)
+ (NSUInteger)defaultFocusRingType { return 0; }
+ (NSMenu *)defaultMenu { return nil; }
+ (BOOL)prefersTrackingUntilMouseUp { return NO; }
- (BOOL)isOpaque { return NO; }
- (BOOL)acceptsFirstResponder { return [self isEnabled] && ![self refusesFirstResponder]; }
- (BOOL)hasValidObjectValue { return [self objectValue] != nil; }
- (NSInteger)interiorBackgroundStyle { return [self isHighlighted] ? 1 : 0; }
- (NSUInteger)type { return [[self objectValue] isKindOfClass:[NSImage class]] ? 2 : 1; }
- (NSImage *)image { id v = [self objectValue]; return [v isKindOfClass:[NSImage class]] ? v : nil; }
- (void)setImage:(NSImage *)i { [self setObjectValue:i]; }

- (NSInteger)nextState {
    const NSControlStateValue s = [self state];
    if ([self allowsMixedState]) return s == NSControlStateValueOn ? NSControlStateValueOff : s == NSControlStateValueOff ? NSControlStateValueMixed : NSControlStateValueOn;
    return s == NSControlStateValueOff ? NSControlStateValueOn : NSControlStateValueOff;
}
- (void)setNextState { [self setState:[self nextState]]; }
- (void)performClick:(id)s {
    NSControl *o = [self _owner];
    if (o) { [(id)o performClick:s]; return; }
    if ([self isEnabled] && [self action]) [NSApp sendAction:[self action] to:[self target] from:self];
}

- (void)takeObjectValueFrom:(id)o { [self setObjectValue:[o objectValue]]; }
- (void)takeStringValueFrom:(id)o { [self setStringValue:[o stringValue]]; }
- (void)takeDoubleValueFrom:(id)o { [self setDoubleValue:[o doubleValue]]; }
- (void)takeFloatValueFrom:(id)o { [self setFloatValue:[o floatValue]]; }
- (void)takeIntValueFrom:(id)o { [self setIntValue:[o intValue]]; }
- (void)takeIntegerValueFrom:(id)o { [self setIntegerValue:[o integerValue]]; }
- (NSComparisonResult)compare:(NSCell *)c { return [[self stringValue] compare:[c stringValue]]; }
@end

@implementation NSTextFieldCell (NSSettings)
COUNT(NSUInteger, bezelStyle, setBezelStyle, 0)
- (NSAttributedString *)placeholderAttributedString { return objc_getAssociatedObject(self, @selector(placeholderAttributedString)); }
- (void)setPlaceholderAttributedString:(NSAttributedString *)s {
    objc_setAssociatedObject(self, @selector(placeholderAttributedString), s, OBJC_ASSOCIATION_COPY);
    [self setPlaceholderString:[s string]];
}
@end
