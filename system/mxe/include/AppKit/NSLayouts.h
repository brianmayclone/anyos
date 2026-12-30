/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSNibs.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSInteger, NSLayoutRelation) { NSLayoutRelationLessThanOrEqual = -1, NSLayoutRelationEqual, NSLayoutRelationGreaterThanOrEqual };
typedef NS_ENUM(NSInteger, NSLayoutAttribute) { NSLayoutAttributeNotAnAttribute, NSLayoutAttributeLeft, NSLayoutAttributeRight, NSLayoutAttributeTop, NSLayoutAttributeBottom, NSLayoutAttributeLeading, NSLayoutAttributeTrailing, NSLayoutAttributeWidth, NSLayoutAttributeHeight, NSLayoutAttributeCenterX, NSLayoutAttributeCenterY, NSLayoutAttributeLastBaseline, NSLayoutAttributeFirstBaseline };
typedef float NSLayoutPriority;
enum { NSLayoutPriorityRequired = 1000, NSLayoutPriorityDefaultHigh = 750, NSLayoutPriorityDragThatCanResizeWindow = 510, NSLayoutPriorityWindowSizeStayPut = 500, NSLayoutPriorityDragThatCannotResizeWindow = 490, NSLayoutPriorityDefaultLow = 250, NSLayoutPriorityFittingSizeCompression = 50 };
typedef NS_ENUM(NSInteger, NSLayoutConstraintOrientation) { NSLayoutConstraintOrientationHorizontal, NSLayoutConstraintOrientationVertical };
typedef NS_OPTIONS(NSUInteger, NSLayoutFormatOptions) { NSLayoutFormatAlignAllLeft = 1 << 1, NSLayoutFormatAlignAllRight = 1 << 2, NSLayoutFormatAlignAllTop = 1 << 3, NSLayoutFormatAlignAllBottom = 1 << 4, NSLayoutFormatAlignAllLeading = 1 << 5, NSLayoutFormatAlignAllTrailing = 1 << 6, NSLayoutFormatAlignAllCenterX = 1 << 9, NSLayoutFormatAlignAllCenterY = 1 << 10, NSLayoutFormatAlignAllLastBaseline = 1 << 11, NSLayoutFormatAlignAllFirstBaseline = 1 << 12, NSLayoutFormatDirectionLeftToRight = 1 << 16 };
APPKIT_EXTERN const CGFloat NSViewNoIntrinsicMetric;
APPKIT_EXTERN NSDictionary<NSString *, id> *_NSDictionaryOfVariableBindings(NSString *names, id _Nullable first, ...);
#define NSDictionaryOfVariableBindings(...) _NSDictionaryOfVariableBindings(@"" #__VA_ARGS__, __VA_ARGS__, nil)
@interface NSLayoutConstraint : NSObject <NSCoding>
+ (instancetype)constraintWithItem:(id)a attribute:(NSLayoutAttribute)b relatedBy:(NSLayoutRelation)r toItem:(nullable id)c attribute:(NSLayoutAttribute)d multiplier:(CGFloat)m constant:(CGFloat)k;
+ (NSArray<NSLayoutConstraint *> *)constraintsWithVisualFormat:(NSString *)f options:(NSLayoutFormatOptions)o metrics:(nullable NSDictionary<NSString *, id> *)m views:(NSDictionary<NSString *, id> *)v;
+ (void)activateConstraints:(NSArray<NSLayoutConstraint *> *)a; + (void)deactivateConstraints:(NSArray<NSLayoutConstraint *> *)a;
@property (readonly, assign, nullable) id firstItem, secondItem;
@property (readonly) NSLayoutAttribute firstAttribute, secondAttribute;
@property (readonly) NSLayoutRelation relation;
@property (readonly) CGFloat multiplier;
@property CGFloat constant;
@property NSLayoutPriority priority;
@property (getter=isActive) BOOL active;
@property (copy, nullable) NSString *identifier;
@end
@class NSLayoutXAxisAnchor, NSLayoutYAxisAnchor, NSLayoutDimension;
@interface NSLayoutAnchor<AnchorType> : NSObject <NSCopying>
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutAnchor<AnchorType> *)a; - (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutAnchor<AnchorType> *)a; - (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutAnchor<AnchorType> *)a;
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutAnchor<AnchorType> *)a constant:(CGFloat)k; - (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutAnchor<AnchorType> *)a constant:(CGFloat)k; - (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutAnchor<AnchorType> *)a constant:(CGFloat)k;
@property (readonly, assign, nullable) id item;
@end
@interface NSLayoutXAxisAnchor : NSLayoutAnchor<NSLayoutXAxisAnchor *>
- (NSLayoutConstraint *)constraintEqualToSystemSpacingAfterAnchor:(NSLayoutXAxisAnchor *)a multiplier:(CGFloat)m;
@end
@interface NSLayoutYAxisAnchor : NSLayoutAnchor<NSLayoutYAxisAnchor *>
- (NSLayoutConstraint *)constraintEqualToSystemSpacingBelowAnchor:(NSLayoutYAxisAnchor *)a multiplier:(CGFloat)m;
@end
@interface NSLayoutDimension : NSLayoutAnchor<NSLayoutDimension *>
- (NSLayoutConstraint *)constraintEqualToConstant:(CGFloat)k; - (NSLayoutConstraint *)constraintGreaterThanOrEqualToConstant:(CGFloat)k; - (NSLayoutConstraint *)constraintLessThanOrEqualToConstant:(CGFloat)k;
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m; - (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m; - (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m;
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m constant:(CGFloat)k; - (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m constant:(CGFloat)k; - (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m constant:(CGFloat)k;
@end
#define MXE_ANCHORS \
  @property (readonly, strong) NSLayoutXAxisAnchor *leadingAnchor, *trailingAnchor, *leftAnchor, *rightAnchor, *centerXAnchor; \
  @property (readonly, strong) NSLayoutYAxisAnchor *topAnchor, *bottomAnchor, *centerYAnchor; \
  @property (readonly, strong) NSLayoutDimension *widthAnchor, *heightAnchor;
@interface NSLayoutGuide : NSObject <NSCoding>
@property (assign, nullable) NSView *owningView;
@property (copy) NSString *identifier;
@property (readonly) NSRect frame;
MXE_ANCHORS
@end
@interface NSView (NSConstraintBasedLayout)
MXE_ANCHORS
@property (readonly, strong) NSLayoutYAxisAnchor *firstBaselineAnchor, *lastBaselineAnchor;
@property (readonly, copy) NSArray<NSLayoutConstraint *> *constraints;
- (void)addConstraint:(NSLayoutConstraint *)c; - (void)addConstraints:(NSArray<NSLayoutConstraint *> *)a; - (void)removeConstraint:(NSLayoutConstraint *)c; - (void)removeConstraints:(NSArray<NSLayoutConstraint *> *)a;
@property (class, readonly) BOOL requiresConstraintBasedLayout;
@property BOOL needsUpdateConstraints;
- (void)updateConstraints; - (void)updateConstraintsForSubtreeIfNeeded; - (void)invalidateIntrinsicContentSize;
- (NSLayoutPriority)contentHuggingPriorityForOrientation:(NSLayoutConstraintOrientation)o; - (void)setContentHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o;
- (NSLayoutPriority)contentCompressionResistancePriorityForOrientation:(NSLayoutConstraintOrientation)o; - (void)setContentCompressionResistancePriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o;
- (void)addLayoutGuide:(NSLayoutGuide *)g; - (void)removeLayoutGuide:(NSLayoutGuide *)g;
@property (readonly, copy) NSArray<NSLayoutGuide *> *layoutGuides;
@property (readonly, strong) NSLayoutGuide *safeAreaLayoutGuide, *layoutMarginsGuide;
@property (readonly) BOOL hasAmbiguousLayout;
@end
@interface NSWindow (NSConstraintBasedLayout)
- (void)layoutIfNeeded; - (void)updateConstraintsIfNeeded;
@end
typedef NS_ENUM(NSInteger, NSUserInterfaceLayoutOrientation) { NSUserInterfaceLayoutOrientationHorizontal, NSUserInterfaceLayoutOrientationVertical };
typedef NS_ENUM(NSInteger, NSStackViewDistribution) { NSStackViewDistributionGravityAreas = -1, NSStackViewDistributionFill, NSStackViewDistributionFillEqually, NSStackViewDistributionFillProportionally, NSStackViewDistributionEqualSpacing, NSStackViewDistributionEqualCentering };
typedef NS_ENUM(NSInteger, NSStackViewGravity) { NSStackViewGravityTop = 1, NSStackViewGravityLeading = 1, NSStackViewGravityCenter = 2, NSStackViewGravityBottom = 3, NSStackViewGravityTrailing = 3 };
@interface NSStackView : NSView
+ (instancetype)stackViewWithViews:(NSArray<NSView *> *)a;
@property (readonly, copy) NSArray<NSView *> *arrangedSubviews, *views;
@property NSUserInterfaceLayoutOrientation orientation;
@property NSLayoutAttribute alignment;
@property NSStackViewDistribution distribution;
@property CGFloat spacing;
@property NSEdgeInsets edgeInsets;
@property BOOL detachesHiddenViews;
@property (assign, nullable) id delegate;
- (void)addArrangedSubview:(NSView *)v; - (void)insertArrangedSubview:(NSView *)v atIndex:(NSInteger)i; - (void)removeArrangedSubview:(NSView *)v;
- (void)addView:(NSView *)v inGravity:(NSStackViewGravity)g; - (void)removeView:(NSView *)v; - (void)setViews:(NSArray<NSView *> *)a inGravity:(NSStackViewGravity)g;
- (void)setCustomSpacing:(CGFloat)s afterView:(NSView *)v; - (CGFloat)customSpacingAfterView:(NSView *)v;
- (void)setVisibilityPriority:(float)p forView:(NSView *)v; - (float)visibilityPriorityForView:(NSView *)v;
- (void)setHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o; - (NSLayoutPriority)huggingPriorityForOrientation:(NSLayoutConstraintOrientation)o;
- (void)setClippingResistancePriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o;
@end
typedef NS_ENUM(NSUInteger, NSControlSize) { NSControlSizeRegular, NSControlSizeSmall, NSControlSizeMini, NSControlSizeLarge };
typedef NS_ENUM(NSUInteger, NSScrollerPart) { NSScrollerNoPart, NSScrollerDecrementPage, NSScrollerKnob, NSScrollerIncrementPage, NSScrollerDecrementLine, NSScrollerIncrementLine, NSScrollerKnobSlot };
typedef NS_ENUM(NSInteger, NSScrollerStyle) { NSScrollerStyleLegacy, NSScrollerStyleOverlay };
@interface NSScroller : NSControl
+ (CGFloat)scrollerWidth;
@property (class, readonly) NSScrollerStyle preferredScrollerStyle;
+ (CGFloat)scrollerWidthForControlSize:(NSControlSize)s scrollerStyle:(NSScrollerStyle)t;
@property CGFloat knobProportion; @property (readonly) NSScrollerPart hitPart;
- (NSRect)rectForPart:(NSScrollerPart)p; - (void)drawKnobSlotInRect:(NSRect)r highlight:(BOOL)y; - (void)drawKnob;
@end
@interface NSClipView : NSView
@property (strong, nullable) NSView *documentView;
@property (readonly) NSRect documentVisibleRect;
- (void)scrollToPoint:(NSPoint)p;
@end
@class NSScrollView;
typedef NS_ENUM(NSUInteger, NSRulerOrientation) { NSHorizontalRuler, NSVerticalRuler };
@interface NSRulerView : NSView
- (instancetype)initWithScrollView:(nullable NSScrollView *)scroll orientation:(NSRulerOrientation)orientation;
@property (weak, nullable) NSScrollView *scrollView;
@property (weak, nullable) NSView *clientView;
@property (readonly) NSRulerOrientation orientation;
@property CGFloat ruleThickness, originOffset;
- (void)drawHashMarksAndLabelsInRect:(NSRect)dirty;
@end

@interface NSScrollView : NSView
@property (strong, nullable) NSRulerView *verticalRulerView, *horizontalRulerView;
@property BOOL hasVerticalRuler, hasHorizontalRuler, rulersVisible;
- (void)tile;
@property (strong) NSClipView *contentView;
@property (strong, nullable) NSView *documentView;
@property (strong, nullable) NSScroller *verticalScroller, *horizontalScroller;
@property (readonly) NSSize contentSize;
@property (readonly) NSRect documentVisibleRect;
@property BOOL hasVerticalScroller, hasHorizontalScroller, autohidesScrollers, drawsBackground;
@property NSUInteger borderType;
@end
@interface NSController : NSObject <NSCoding>
- (BOOL)commitEditing; - (void)discardEditing; @property (readonly, getter=isEditing) BOOL editing;
@end
@interface NSObjectController : NSController
- (instancetype)initWithContent:(nullable id)content;
@property (nullable, strong) id content; @property (readonly, strong) id selection; @property (readonly, copy) NSArray *selectedObjects;
@property (nullable, assign) Class objectClass; @property (getter=isEditable) BOOL editable; @property (readonly) BOOL canAdd, canRemove; @property BOOL automaticallyPreparesContent;
- (id)newObject; - (void)prepareContent; - (void)addObject:(id)object; - (void)removeObject:(id)object; - (IBAction)add:(nullable id)sender; - (IBAction)remove:(nullable id)sender;
@end
@interface NSArrayController : NSObjectController
@property (readonly, strong) id arrangedObjects; @property (copy) NSArray<NSSortDescriptor *> *sortDescriptors; @property (nullable, strong) NSPredicate *filterPredicate;
@property (copy, readonly) NSIndexSet *selectionIndexes; @property (readonly) NSUInteger selectionIndex; @property BOOL avoidsEmptySelection, selectsInsertedObjects, preservesSelection, clearsFilterPredicateOnInsertion;
@property (readonly) BOOL canSelectNext, canSelectPrevious;
- (void)rearrangeObjects; - (NSArray *)arrangeObjects:(NSArray *)objects; - (BOOL)setSelectionIndexes:(NSIndexSet *)indexes; - (BOOL)setSelectionIndex:(NSUInteger)index; - (BOOL)setSelectedObjects:(NSArray *)objects;
- (IBAction)selectNext:(nullable id)sender; - (IBAction)selectPrevious:(nullable id)sender; - (IBAction)insert:(nullable id)sender;
- (void)addObjects:(NSArray *)objects; - (void)removeObjects:(NSArray *)objects; - (void)insertObject:(id)object atArrangedObjectIndex:(NSUInteger)index; - (void)removeObjectAtArrangedObjectIndex:(NSUInteger)index; - (void)removeObjectsAtArrangedObjectIndexes:(NSIndexSet *)indexes;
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
