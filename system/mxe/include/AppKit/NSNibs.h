/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSControls.h>
#ifndef IBOutlet
#define IBOutlet
#define IBAction void
#define IBInspectable
#define IB_DESIGNABLE
#endif
NS_ASSUME_NONNULL_BEGIN
typedef NSString *NSNibName;
@interface NSNib : NSObject <NSCoding>
- (nullable instancetype)initWithNibNamed:(NSNibName)n bundle:(nullable NSBundle *)b;
- (instancetype)initWithNibData:(NSData *)d bundle:(nullable NSBundle *)b;
- (BOOL)instantiateWithOwner:(nullable id)o topLevelObjects:(NSArray *_Nullable *_Nullable)t;
@end
@interface NSBundle (NSNibLoading)
- (BOOL)loadNibNamed:(NSNibName)n owner:(nullable id)o topLevelObjects:(NSArray *_Nullable *_Nullable)t;
+ (BOOL)loadNibNamed:(NSString *)n owner:(id)o;
@end
@interface NSObject (NSNibAwaking)
- (void)awakeFromNib;
@end

@interface NSWindowController : NSResponder
- (instancetype)initWithWindow:(nullable NSWindow *)w; - (instancetype)initWithWindowNibName:(NSNibName)n; - (instancetype)initWithWindowNibName:(NSNibName)n owner:(id)o;
@property (strong, nullable) NSWindow *window;
@property (assign, nullable) id document;
@property (readonly, copy, nullable) NSNibName windowNibName;
@property (readonly, getter=isWindowLoaded) BOOL windowLoaded;
- (void)showWindow:(nullable id)s; - (void)close; - (void)loadWindow; - (void)windowDidLoad; - (void)windowWillLoad;
@end
@interface NSWindow (NSWindowController)
@property (nullable, assign) NSWindowController *windowController;
@end
#import <AppKit/NSViewControllers.h>

/* A cell keeps the values of a control. Controls are drawn by the desktop, so
   a cell of a control passes changes on to it. */
@interface NSCell : NSObject <NSCoding, NSCopying>
@property (assign, nullable) NSView *controlView;
@property (strong, nullable) id objectValue, representedObject;
@property double doubleValue;
@property float floatValue;
@property NSInteger integerValue;
@property int intValue;
@property (copy, nullable) NSString *title, *stringValue;
@property (strong, nullable) NSFont *font;
@property (strong, nullable) NSMenu *menu;
@property (strong, nullable) id formatter;
@property NSControlStateValue state;
@property NSTextAlignment alignment;
@property NSInteger tag;
@property (assign, nullable) id target;
@property (nullable) SEL action;
@property (getter=isEnabled) BOOL enabled;
@property (getter=isEditable) BOOL editable;
@property (getter=isSelectable) BOOL selectable;
@property (getter=isBordered) BOOL bordered;
@property (getter=isBezeled) BOOL bezeled;
@property (getter=isHighlighted) BOOL highlighted;
- (instancetype)initTextCell:(NSString *)s;
@end
@interface NSMatrix : NSControl
@property (readonly) NSInteger numberOfRows, numberOfColumns, selectedRow, selectedColumn;
@property (readonly, nullable) NSCell *selectedCell;
@property (readonly, copy) NSArray *cells;
- (nullable NSCell *)cellAtRow:(NSInteger)row column:(NSInteger)col;
- (void)selectCellAtRow:(NSInteger)row column:(NSInteger)col;
- (BOOL)selectCellWithTag:(NSInteger)tag;
- (NSRect)cellFrameAtRow:(NSInteger)row column:(NSInteger)col;
@end
@class NSText, NSEvent;
@interface NSCell (NSLines)
@property NSLineBreakMode lineBreakMode;
@property BOOL wraps, usesSingleLineMode, truncatesLastVisibleLine;
@property (getter=isScrollable) BOOL scrollable;
@end
typedef NS_OPTIONS(NSUInteger, NSCellHitResult) { NSCellHitNone, NSCellHitContentArea = 1, NSCellHitEditableTextArea = 2, NSCellHitTrackableArea = 4 };
@interface NSCell (NSEditing)
- (void)editWithFrame:(NSRect)r inView:(NSView *)v editor:(NSText *)t delegate:(nullable id)d event:(nullable NSEvent *)e;
- (void)selectWithFrame:(NSRect)r inView:(NSView *)v editor:(NSText *)t delegate:(nullable id)d start:(NSInteger)s length:(NSInteger)n;
- (void)endEditing:(NSText *)t;
- (NSText *)setUpFieldEditorAttributes:(NSText *)t;
- (NSCellHitResult)hitTestForEvent:(NSEvent *)e inRect:(NSRect)r ofView:(NSView *)v;
@end
@interface NSActionCell : NSCell
@end
@interface NSTextFieldCell : NSActionCell
@property (copy, nullable) NSColor *textColor, *backgroundColor;
@property (copy, nullable) NSString *placeholderString;
@property BOOL drawsBackground;
@end
@interface NSButtonCell : NSActionCell
@property NSCellImagePosition imagePosition;
@property NSUInteger bezelStyle;
@property (nullable, strong) NSImage *alternateImage;
- (void)setButtonType:(NSButtonType)t;
@property (copy, nullable) NSString *keyEquivalent;
@end
@interface NSPopUpButtonCell : NSButtonCell
@property (nullable, strong) NSMenuItem *menuItem;
@property BOOL usesItemFromMenu;
@property NSRectEdge preferredEdge;
@end
@interface NSPopUpButtonCell (NSChoosing)
@property BOOL autoenablesItems;
@property BOOL pullsDown;
- (instancetype)initTextCell:(NSString *)s pullsDown:(BOOL)y;
- (void)addItemWithTitle:(NSString *)t; - (void)addItemsWithTitles:(NSArray *)a;
- (void)insertItemWithTitle:(NSString *)t atIndex:(NSInteger)i;
- (void)removeItemAtIndex:(NSInteger)i; - (void)removeItemWithTitle:(NSString *)t; - (void)removeAllItems;
@property (readonly) NSInteger numberOfItems, indexOfSelectedItem;
@property (readonly, copy) NSArray *itemArray, *itemTitles;
@property (nullable, readonly, strong) NSMenuItem *selectedItem, *lastItem;
@property (nullable, readonly, copy) NSString *titleOfSelectedItem;
- (nullable NSMenuItem *)itemAtIndex:(NSInteger)i; - (nullable NSString *)itemTitleAtIndex:(NSInteger)i; - (nullable NSMenuItem *)itemWithTitle:(NSString *)t;
- (NSInteger)indexOfItem:(NSMenuItem *)i; - (NSInteger)indexOfItemWithTitle:(NSString *)t; - (NSInteger)indexOfItemWithTag:(NSInteger)t; - (NSInteger)indexOfItemWithRepresentedObject:(nullable id)o;
- (void)selectItem:(nullable NSMenuItem *)i; - (void)selectItemAtIndex:(NSInteger)i; - (void)selectItemWithTitle:(NSString *)t; - (BOOL)selectItemWithTag:(NSInteger)t;
- (void)synchronizeTitleAndSelectedItem;
- (void)attachPopUpWithFrame:(NSRect)r inView:(NSView *)v; - (void)dismissPopUp;
- (void)performClickWithFrame:(NSRect)r inView:(NSView *)v;
@end
@interface NSSliderCell : NSActionCell
@property double minValue, maxValue;
@property (getter=isVertical) BOOL vertical;
- (NSRect)barRectFlipped:(BOOL)f; - (NSRect)knobRectFlipped:(BOOL)f;
- (void)drawBarInside:(NSRect)r flipped:(BOOL)f; - (void)drawKnob:(NSRect)r; - (void)drawKnob;
- (NSInteger)numberOfTickMarks; - (NSRect)rectOfTickMarkAtIndex:(NSInteger)i; - (void)drawTickMarks;
@end
@interface NSCell (Drawing)
@property (getter=isHighlighted) BOOL highlighted;
@property (readonly) NSSize cellSize;
- (NSSize)cellSizeForBounds:(NSRect)r;
- (NSRect)drawingRectForBounds:(NSRect)r; - (NSRect)titleRectForBounds:(NSRect)r; - (NSRect)imageRectForBounds:(NSRect)r;
- (void)drawWithFrame:(NSRect)r inView:(nullable NSView *)v; - (void)drawInteriorWithFrame:(NSRect)r inView:(nullable NSView *)v;
- (void)highlight:(BOOL)y withFrame:(NSRect)r inView:(nullable NSView *)v;
- (BOOL)startTrackingAt:(NSPoint)p inView:(nullable NSView *)v; - (BOOL)continueTracking:(NSPoint)p at:(NSPoint)q inView:(nullable NSView *)v;
- (void)stopTracking:(NSPoint)p at:(NSPoint)q inView:(nullable NSView *)v mouseIsUp:(BOOL)y;
@end
@interface NSButtonCell (Drawing)
- (void)drawBezelWithFrame:(NSRect)r inView:(nullable NSView *)v;
@end
@interface NSControl (NSCells)
@property (strong, nullable) NSFormatter *formatter;
@property (strong, nullable) NSCell *cell;
+ (nullable Class)cellClass; + (void)setCellClass:(nullable Class)c;
@end

@interface NSStepper : NSControl
@property double minValue, maxValue, increment;
@property BOOL valueWraps, autorepeat;
@end
@interface NSSegmentedControl : NSControl
@property NSInteger segmentCount, selectedSegment;
- (void)setImage:(nullable NSImage *)m forSegment:(NSInteger)i; - (nullable NSImage *)imageForSegment:(NSInteger)i;
- (void)setLabel:(NSString *)l forSegment:(NSInteger)i; - (nullable NSString *)labelForSegment:(NSInteger)i; - (void)setSelected:(BOOL)y forSegment:(NSInteger)i; - (BOOL)isSelectedForSegment:(NSInteger)i;
@end
@interface NSTabViewItem : NSObject <NSCoding>
- (instancetype)initWithIdentifier:(nullable id)i;
@property (strong, nullable) id identifier;
@property (copy) NSString *label;
@property (strong, nullable) NSView *view;
@end
@class NSTabView;
@interface NSTabViewItem (NSTabs)
@property (readonly, nullable, assign) NSTabView *tabView;
@end
typedef NS_ENUM(NSUInteger, NSTabViewType) { NSTopTabsBezelBorder, NSLeftTabsBezelBorder, NSBottomTabsBezelBorder, NSRightTabsBezelBorder, NSNoTabsBezelBorder, NSNoTabsLineBorder, NSNoTabsNoBorder };
@interface NSTabView : NSView
@property NSTabViewType tabViewType;
@property (readonly) NSRect contentRect;
- (NSInteger)indexOfTabViewItem:(NSTabViewItem *)i; - (NSInteger)indexOfTabViewItemWithIdentifier:(id)k; - (NSTabViewItem *)tabViewItemAtIndex:(NSInteger)n;
- (void)removeTabViewItem:(NSTabViewItem *)i; - (void)insertTabViewItem:(NSTabViewItem *)i atIndex:(NSInteger)n;
@property (copy) NSArray<NSTabViewItem *> *tabViewItems;
@property (readonly, nullable) NSTabViewItem *selectedTabViewItem;
@property (assign, nullable) id delegate;
- (void)addTabViewItem:(NSTabViewItem *)i; - (void)selectTabViewItem:(nullable NSTabViewItem *)i; - (void)selectTabViewItemAtIndex:(NSInteger)n;
@end
NS_ASSUME_NONNULL_END
