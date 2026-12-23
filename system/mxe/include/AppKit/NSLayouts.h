/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSNibs.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSInteger, NSLayoutRelation) { NSLayoutRelationLessThanOrEqual = -1, NSLayoutRelationEqual, NSLayoutRelationGreaterThanOrEqual };
typedef NS_ENUM(NSInteger, NSLayoutAttribute) { NSLayoutAttributeNotAnAttribute, NSLayoutAttributeLeft, NSLayoutAttributeRight, NSLayoutAttributeTop, NSLayoutAttributeBottom, NSLayoutAttributeLeading, NSLayoutAttributeTrailing, NSLayoutAttributeWidth, NSLayoutAttributeHeight, NSLayoutAttributeCenterX, NSLayoutAttributeCenterY, NSLayoutAttributeLastBaseline, NSLayoutAttributeFirstBaseline };
typedef float NSLayoutPriority;
@interface NSLayoutConstraint : NSObject <NSCoding>
+ (instancetype)constraintWithItem:(id)a attribute:(NSLayoutAttribute)b relatedBy:(NSLayoutRelation)r toItem:(nullable id)c attribute:(NSLayoutAttribute)d multiplier:(CGFloat)m constant:(CGFloat)k;
@property (readonly, assign, nullable) id firstItem, secondItem;
@property (readonly) NSLayoutAttribute firstAttribute, secondAttribute;
@property (readonly) NSLayoutRelation relation;
@property (readonly) CGFloat multiplier;
@property CGFloat constant;
@property NSLayoutPriority priority;
@property (getter=isActive) BOOL active;
@property (copy, nullable) NSString *identifier;
@end
@interface NSStackView : NSView
@property (copy) NSArray<NSView *> *arrangedSubviews;
@end
@interface NSScroller : NSControl
@end
@interface NSClipView : NSView
@property (strong, nullable) NSView *documentView;
@property (readonly) NSRect documentVisibleRect;
- (void)scrollToPoint:(NSPoint)p;
@end
@interface NSScrollView : NSView
@property (strong) NSClipView *contentView;
@property (strong, nullable) NSView *documentView;
@property (readonly) NSSize contentSize;
@property (readonly) NSRect documentVisibleRect;
@property BOOL hasVerticalScroller, hasHorizontalScroller, autohidesScrollers, drawsBackground;
@property NSUInteger borderType;
@end
@interface NSUserDefaultsController : NSObject <NSCoding>
@property (class, readonly, strong) NSUserDefaultsController *sharedUserDefaultsController;
@property (readonly, strong) NSUserDefaults *defaults;
@property (readonly, strong) id values;
@end
typedef NSString *NSBindingName, *NSBindingOption;
APPKIT_EXTERN NSBindingName const NSValueBinding, NSEnabledBinding, NSHiddenBinding, NSSelectedTagBinding, NSSelectedIndexBinding, NSTitleBinding;
APPKIT_EXTERN NSBindingOption const NSValueTransformerNameBindingOption;
@interface NSObject (NSKeyValueBindingCreation)
- (void)bind:(NSBindingName)b toObject:(id)o withKeyPath:(NSString *)k options:(nullable NSDictionary<NSBindingOption, id> *)d;
- (void)unbind:(NSBindingName)b;
- (nullable NSDictionary *)infoForBinding:(NSBindingName)b;
@end
NS_ASSUME_NONNULL_END
