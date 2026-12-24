/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSTables.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_OPTIONS(NSUInteger, NSDragOperation) { NSDragOperationNone, NSDragOperationCopy = 1, NSDragOperationLink = 2, NSDragOperationGeneric = 4, NSDragOperationPrivate = 8, NSDragOperationMove = 16, NSDragOperationDelete = 32, NSDragOperationEvery = NSUIntegerMax };
typedef NS_ENUM(NSInteger, NSDraggingContext) { NSDraggingContextOutsideApplication, NSDraggingContextWithinApplication };
enum { NSOutlineViewDropOnItemIndex = -1 };
@interface NSDraggingImageComponent : NSObject
- (instancetype)initWithKey:(NSString *)k; + (instancetype)draggingImageComponentWithKey:(NSString *)k;
@property (copy) NSString *key; @property (nullable, retain) id contents; @property NSRect frame;
@end
@interface NSDraggingItem : NSObject
- (instancetype)initWithPasteboardWriter:(id)w;
@property (retain) id item; @property NSRect draggingFrame; @property (nullable, retain) id contents;
@property (nullable, copy) NSArray<NSDraggingImageComponent *> *_Nonnull (^imageComponentsProvider)(void);
- (void)setDraggingFrame:(NSRect)r contents:(nullable id)c;
@end
@interface NSDraggingSession : NSObject
@property (readonly) NSPasteboard *draggingPasteboard; @property (readonly) NSInteger draggingSequenceNumber; @property (readonly) NSPoint draggingLocation;
@property NSInteger draggingFormation, draggingLeaderIndex; @property BOOL animatesToStartingPositionsOnCancelOrFail;
- (void)enumerateDraggingItemsWithOptions:(NSUInteger)o forView:(nullable NSView *)v classes:(NSArray<Class> *)c searchOptions:(NSDictionary *)d usingBlock:(void (^)(NSDraggingItem *i, NSInteger n, BOOL *stop))b;
@end
@protocol NSDraggingInfo <NSObject>
@property (nullable, readonly) NSWindow *draggingDestinationWindow; @property (readonly) NSDragOperation draggingSourceOperationMask; @property (readonly) NSPoint draggingLocation, draggedImageLocation;
@property (nullable, readonly) NSImage *draggedImage; @property (readonly) NSPasteboard *draggingPasteboard; @property (nullable, readonly) id draggingSource; @property (readonly) NSInteger draggingSequenceNumber;
@property NSInteger draggingFormation, numberOfValidItemsForDrop; @property BOOL animatesToDestination;
@end
// Asked of views and windows, and of the delegate of a window.
@protocol NSDraggingDestination <NSObject>
@optional
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)i; - (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)i; - (void)draggingExited:(nullable id<NSDraggingInfo>)i;
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)i; - (BOOL)performDragOperation:(id<NSDraggingInfo>)i; - (void)concludeDragOperation:(nullable id<NSDraggingInfo>)i; - (void)draggingEnded:(id<NSDraggingInfo>)i;
- (BOOL)wantsPeriodicDraggingUpdates;
@end
@protocol NSDraggingSource <NSObject>
- (NSDragOperation)draggingSession:(NSDraggingSession *)s sourceOperationMaskForDraggingContext:(NSDraggingContext)c;
@optional
- (void)draggingSession:(NSDraggingSession *)s willBeginAtPoint:(NSPoint)p; - (void)draggingSession:(NSDraggingSession *)s movedToPoint:(NSPoint)p; - (void)draggingSession:(NSDraggingSession *)s endedAtPoint:(NSPoint)p operation:(NSDragOperation)o;
- (BOOL)ignoreModifierKeysForDraggingSession:(NSDraggingSession *)s;
@end
@interface NSObject (NSDraggingSourceDeprecated)
- (NSDragOperation)draggingSourceOperationMaskForLocal:(BOOL)y; - (void)draggedImage:(nullable NSImage *)i beganAt:(NSPoint)p; - (void)draggedImage:(nullable NSImage *)i endedAt:(NSPoint)p operation:(NSDragOperation)o;
@end
@interface NSView (NSDragging) <NSDraggingDestination>
@property (readonly, copy) NSArray<NSString *> *registeredDraggedTypes;
- (void)registerForDraggedTypes:(NSArray<NSString *> *)a; - (void)unregisterDraggedTypes;
@property (readonly, nullable) NSScrollView *enclosingScrollView;
@end
@interface NSView (NSDraggingSource)
- (nullable NSDraggingSession *)beginDraggingSessionWithItems:(NSArray<NSDraggingItem *> *)a event:(NSEvent *)e source:(id<NSDraggingSource>)s;
- (void)dragImage:(nullable NSImage *)i at:(NSPoint)p offset:(NSSize)o event:(NSEvent *)e pasteboard:(NSPasteboard *)b source:(id)s slideBack:(BOOL)y;
- (BOOL)dragFile:(NSString *)f fromRect:(NSRect)r slideBack:(BOOL)y event:(NSEvent *)e;
@end
@interface NSWindow (NSDragging)
- (void)registerForDraggedTypes:(NSArray<NSString *> *)a; - (void)unregisterDraggedTypes;
@end
@interface NSTableView (NSDragging)
- (void)setDropRow:(NSInteger)r dropOperation:(NSTableViewDropOperation)o; - (void)setDraggingSourceOperationMask:(NSDragOperation)m forLocal:(BOOL)y;
@end
@interface NSOutlineView (NSDragging)
- (void)setDropItem:(nullable id)i dropChildIndex:(NSInteger)n;
@end
// The part of the data sources that has to do with dragging.
@interface NSObject (NSTableViewDragging)
- (nullable id)tableView:(NSTableView *)t pasteboardWriterForRow:(NSInteger)r; - (BOOL)tableView:(NSTableView *)t writeRowsWithIndexes:(NSIndexSet *)r toPasteboard:(NSPasteboard *)p;
- (NSDragOperation)tableView:(NSTableView *)t validateDrop:(id<NSDraggingInfo>)i proposedRow:(NSInteger)r proposedDropOperation:(NSTableViewDropOperation)o; - (BOOL)tableView:(NSTableView *)t acceptDrop:(id<NSDraggingInfo>)i row:(NSInteger)r dropOperation:(NSTableViewDropOperation)o;
- (nullable id)outlineView:(NSOutlineView *)t pasteboardWriterForItem:(id)i; - (BOOL)outlineView:(NSOutlineView *)t writeItems:(NSArray *)a toPasteboard:(NSPasteboard *)p;
- (NSDragOperation)outlineView:(NSOutlineView *)t validateDrop:(id<NSDraggingInfo>)i proposedItem:(nullable id)x proposedChildIndex:(NSInteger)n; - (BOOL)outlineView:(NSOutlineView *)t acceptDrop:(id<NSDraggingInfo>)i item:(nullable id)x childIndex:(NSInteger)n;
@end
NS_ASSUME_NONNULL_END
