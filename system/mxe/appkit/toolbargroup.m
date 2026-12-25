// Making a group of toolbar items from words or pictures.
#include "kit.h"

// Stands for the program at the items of a group, which report the group.
@interface MXEGroupChoice : NSObject { @public NSToolbarItemGroup *_group; __weak id _target; SEL _action; }
- (void)choose:(NSToolbarItem *)sender;
@end
@implementation MXEGroupChoice
- (void)choose:(NSToolbarItem *)sender {
    const NSUInteger i = [[_group subitems] indexOfObjectIdenticalTo:sender];
    if (i != NSNotFound) {
        const BOOL any = [_group selectionMode] == NSToolbarItemGroupSelectionModeSelectAny;
        if (any) [_group setSelected:![_group isSelectedAtIndex:(NSInteger)i] atIndex:(NSInteger)i];
        else [_group setSelectedIndex:(NSInteger)i];
    }
    [NSApp sendAction:_action to:_target from:_group];
}
@end

static char choice_key, mode_key, chosen_key, look_key;
@implementation NSToolbarItemGroup (NSMaking)
+ (id)_group:(NSString *)name parts:(NSUInteger)n mode:(NSToolbarItemGroupSelectionMode)mode labels:(NSArray *)labels target:(id)target action:(SEL)action each:(void (^)(NSToolbarItem *, NSUInteger))fill {
    NSToolbarItemGroup *g = [[[self alloc] initWithItemIdentifier:name] autorelease];
    MXEGroupChoice *choice = [[[MXEGroupChoice alloc] init] autorelease];
    choice->_group = g;
    choice->_target = target;
    choice->_action = action;
    objc_setAssociatedObject(g, &choice_key, choice, OBJC_ASSOCIATION_RETAIN);
    [g setSelectionMode:mode];
    NSMutableArray *parts = [NSMutableArray array];
    for (NSUInteger i = 0; i < n; i++) {
        NSToolbarItem *part = [[[NSToolbarItem alloc] initWithItemIdentifier:[NSString stringWithFormat:@"%@.%lu", name, (unsigned long)i]] autorelease];
        [part setTag:(NSInteger)i];
        if (i < [labels count]) [part setLabel:[labels objectAtIndex:i]];
        fill(part, i);
        [part setTarget:choice];
        [part setAction:@selector(choose:)];
        [parts addObject:part];
    }
    [g setSubitems:parts];
    return g;
}
+ (id)groupWithItemIdentifier:(NSString *)name titles:(NSArray *)titles selectionMode:(NSToolbarItemGroupSelectionMode)mode labels:(NSArray *)labels target:(id)target action:(SEL)action {
    return [self _group:name parts:[titles count] mode:mode labels:labels target:target action:action each:^(NSToolbarItem *part, NSUInteger i) {
        [part setTitle:[titles objectAtIndex:i]];
    }];
}
+ (id)groupWithItemIdentifier:(NSString *)name images:(NSArray *)images selectionMode:(NSToolbarItemGroupSelectionMode)mode labels:(NSArray *)labels target:(id)target action:(SEL)action {
    return [self _group:name parts:[images count] mode:mode labels:labels target:target action:action each:^(NSToolbarItem *part, NSUInteger i) {
        [part setImage:[images objectAtIndex:i]];
    }];
}
- (NSToolbarItemGroupSelectionMode)selectionMode { return [objc_getAssociatedObject(self, &mode_key) integerValue]; }
- (void)setSelectionMode:(NSToolbarItemGroupSelectionMode)m {
    objc_setAssociatedObject(self, &mode_key, [NSNumber numberWithInteger:m], OBJC_ASSOCIATION_RETAIN);
}
// Kept only: a group is always shown in full, never folded into a menu.
- (NSInteger)controlRepresentation { return [objc_getAssociatedObject(self, &look_key) integerValue]; }
- (void)setControlRepresentation:(NSInteger)r { objc_setAssociatedObject(self, &look_key, [NSNumber numberWithInteger:r], OBJC_ASSOCIATION_RETAIN); }
- (BOOL)isSelectedAtIndex:(NSInteger)i {
    if ([self selectionMode] != NSToolbarItemGroupSelectionModeSelectAny) return i >= 0 && [self selectedIndex] == i;
    return i >= 0 && [(NSIndexSet *)objc_getAssociatedObject(self, &chosen_key) containsIndex:(NSUInteger)i];
}
- (void)setSelected:(BOOL)on atIndex:(NSInteger)i {
    if (i < 0 || (NSUInteger)i >= [[self subitems] count]) return;
    NSIndexSet *old = objc_getAssociatedObject(self, &chosen_key);
    NSMutableIndexSet *s = old ? [[old mutableCopy] autorelease] : [NSMutableIndexSet indexSet];
    if (on) [s addIndex:(NSUInteger)i]; else [s removeIndex:(NSUInteger)i];
    objc_setAssociatedObject(self, &chosen_key, s, OBJC_ASSOCIATION_RETAIN);
    if (on) [self setSelectedIndex:i];
    else if ([self selectedIndex] == i) [self setSelectedIndex:-1];
}
@end
