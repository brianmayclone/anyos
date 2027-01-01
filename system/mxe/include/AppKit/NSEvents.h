/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSDrawing.h>
NS_ASSUME_NONNULL_BEGIN
@class NSWindow, NSView, NSMenu, NSMenuItem, NSScreen, NSAppearance;
typedef NS_ENUM(NSUInteger, NSEventType) { NSEventTypeLeftMouseDown = 1, NSEventTypeLeftMouseUp, NSEventTypeRightMouseDown, NSEventTypeRightMouseUp, NSEventTypeMouseMoved, NSEventTypeLeftMouseDragged, NSEventTypeRightMouseDragged, NSEventTypeMouseEntered, NSEventTypeMouseExited, NSEventTypeKeyDown, NSEventTypeKeyUp, NSEventTypeFlagsChanged, NSEventTypeAppKitDefined, NSEventTypeSystemDefined, NSEventTypeApplicationDefined, NSEventTypePeriodic, NSEventTypeCursorUpdate, NSEventTypeScrollWheel = 22, NSEventTypeOtherMouseDown = 25, NSEventTypeOtherMouseUp, NSEventTypeOtherMouseDragged };
typedef NS_OPTIONS(unsigned long long, NSEventMask) { NSEventMaskLeftMouseDown = 1 << 1, NSEventMaskLeftMouseUp = 1 << 2, NSEventMaskRightMouseDown = 1 << 3, NSEventMaskRightMouseUp = 1 << 4, NSEventMaskMouseMoved = 1 << 5, NSEventMaskLeftMouseDragged = 1 << 6, NSEventMaskKeyDown = 1 << 10, NSEventMaskKeyUp = 1 << 11, NSEventMaskScrollWheel = 1 << 22, NSEventMaskAny = ~0ull };
typedef NS_OPTIONS(NSUInteger, NSEventModifierFlags) { NSEventModifierFlagCapsLock = 1 << 16, NSEventModifierFlagShift = 1 << 17, NSEventModifierFlagControl = 1 << 18, NSEventModifierFlagOption = 1 << 19, NSEventModifierFlagCommand = 1 << 20, NSEventModifierFlagNumericPad = 1 << 21, NSEventModifierFlagHelp = 1 << 22, NSEventModifierFlagFunction = 1 << 23, NSEventModifierFlagDeviceIndependentFlagsMask = 0xffff0000 };
enum { NSUpArrowFunctionKey = 0xF700, NSDownArrowFunctionKey, NSLeftArrowFunctionKey, NSRightArrowFunctionKey, NSF1FunctionKey, NSDeleteFunctionKey = 0xF728, NSHomeFunctionKey, NSEndFunctionKey = 0xF72B, NSPageUpFunctionKey, NSPageDownFunctionKey };

@interface NSEvent : NSObject <NSCopying>
@property (readonly) NSEventType type;
@property (readonly) NSEventModifierFlags modifierFlags;
+ (NSEventModifierFlags)modifierFlags;
@property (readonly) NSTimeInterval timestamp;
@property (readonly, nullable) NSWindow *window;
@property (readonly) NSInteger windowNumber, clickCount, buttonNumber, data1, data2;
@property (readonly) NSPoint locationInWindow;
@property (readonly) CGFloat deltaX, deltaY, scrollingDeltaX, scrollingDeltaY;
@property (readonly) BOOL hasPreciseScrollingDeltas;
@property (readonly, copy, nullable) NSString *characters, *charactersIgnoringModifiers;
@property (readonly, getter=isARepeat) BOOL ARepeat;
@property (readonly) unsigned short keyCode;
- (nullable NSString *)charactersByApplyingModifiers:(NSEventModifierFlags)flags;
@property (readonly) short subtype;
@property (class, readonly) NSPoint mouseLocation;
@property (class, readonly) NSUInteger pressedMouseButtons;
+ (nullable NSEvent *)otherEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(nullable NSGraphicsContext *)c subtype:(short)u data1:(NSInteger)a data2:(NSInteger)b;
+ (nullable NSEvent *)mouseEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(nullable NSGraphicsContext *)c eventNumber:(NSInteger)n clickCount:(NSInteger)k pressure:(float)q;
+ (nullable NSEvent *)keyEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(nullable NSGraphicsContext *)c characters:(NSString *)k charactersIgnoringModifiers:(NSString *)i isARepeat:(BOOL)r keyCode:(unsigned short)n;
@end

@interface NSResponder : NSObject <NSCoding>
@property (assign, nullable) NSResponder *nextResponder;
@property (readonly) BOOL acceptsFirstResponder;
- (BOOL)becomeFirstResponder;
- (BOOL)resignFirstResponder;
- (BOOL)tryToPerform:(SEL)s with:(nullable id)o;
- (void)noResponderFor:(SEL)s;
- (void)interpretKeyEvents:(NSArray<NSEvent *> *)e;
- (void)doCommandBySelector:(SEL)s;
- (void)insertText:(id)s;
- (BOOL)performKeyEquivalent:(NSEvent *)e;
- (void)mouseDown:(NSEvent *)e; - (void)mouseUp:(NSEvent *)e; - (void)mouseDragged:(NSEvent *)e; - (void)mouseMoved:(NSEvent *)e;
- (void)mouseEntered:(NSEvent *)e; - (void)mouseExited:(NSEvent *)e; - (void)scrollWheel:(NSEvent *)e;
- (void)rightMouseDown:(NSEvent *)e; - (void)rightMouseUp:(NSEvent *)e; - (void)rightMouseDragged:(NSEvent *)e;
- (void)otherMouseDown:(NSEvent *)e; - (void)otherMouseUp:(NSEvent *)e; - (void)otherMouseDragged:(NSEvent *)e;
- (void)keyDown:(NSEvent *)e; - (void)keyUp:(NSEvent *)e; - (void)flagsChanged:(NSEvent *)e;
@end

@protocol NSApplicationDelegate <NSObject>
@optional
- (void)applicationWillFinishLaunching:(NSNotification *)n;
- (void)applicationDidFinishLaunching:(NSNotification *)n;
- (void)applicationWillTerminate:(NSNotification *)n;
- (NSUInteger)applicationShouldTerminate:(id)a;
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)a;
- (BOOL)application:(id)a openFile:(NSString *)f;
- (void)application:(id)a openFiles:(NSArray<NSString *> *)f;
- (void)application:(id)a openURLs:(NSArray<NSURL *> *)u;
- (void)applicationDidBecomeActive:(NSNotification *)n;
- (void)applicationDidResignActive:(NSNotification *)n;
@end
typedef NS_ENUM(NSInteger, NSApplicationActivationPolicy) { NSApplicationActivationPolicyRegular, NSApplicationActivationPolicyAccessory, NSApplicationActivationPolicyProhibited };
typedef NSInteger NSModalResponse;
enum { NSTerminateCancel, NSTerminateNow, NSTerminateLater };
enum { NSModalResponseStop = -1000, NSModalResponseAbort = -1001, NSModalResponseContinue = -1002, NSModalResponseOK = 1, NSModalResponseCancel = 0 };
typedef struct _NSModalSession *NSModalSession;
@interface NSApplication : NSResponder
@property (class, readonly, strong) NSApplication *sharedApplication;
@property (assign, nullable) id<NSApplicationDelegate> delegate;
@property (strong, nullable) NSMenu *mainMenu, *windowsMenu, *servicesMenu, *helpMenu;
@property (readonly, nullable) NSWindow *keyWindow, *mainWindow, *modalWindow;
@property (readonly, copy) NSArray<NSWindow *> *windows, *orderedWindows;
@property (readonly, getter=isRunning) BOOL running;
@property (readonly, getter=isActive) BOOL active;
@property (readonly, getter=isHidden) BOOL hidden;
@property (readonly, nullable) NSEvent *currentEvent;
- (void)finishLaunching; - (void)run; - (void)stop:(nullable id)s; - (void)terminate:(nullable id)s; - (void)replyToApplicationShouldTerminate:(BOOL)y;
- (void)activateIgnoringOtherApps:(BOOL)y; - (BOOL)setActivationPolicy:(NSApplicationActivationPolicy)p; - (NSApplicationActivationPolicy)activationPolicy;
- (nullable NSEvent *)nextEventMatchingMask:(NSEventMask)m untilDate:(nullable NSDate *)d inMode:(NSRunLoopMode)mode dequeue:(BOOL)y;
- (void)sendEvent:(NSEvent *)e; - (void)postEvent:(NSEvent *)e atStart:(BOOL)y;
- (BOOL)sendAction:(SEL)a to:(nullable id)t from:(nullable id)s; - (nullable id)targetForAction:(SEL)a;
- (NSModalSession)beginModalSessionForWindow:(NSWindow *)w; - (NSModalResponse)runModalSession:(NSModalSession)m; - (void)endModalSession:(NSModalSession)m;
- (NSModalResponse)runModalForWindow:(NSWindow *)w; - (void)stopModalWithCode:(NSModalResponse)c; - (void)stopModal; - (void)abortModal;
- (nullable NSWindow *)windowWithWindowNumber:(NSInteger)n; - (void)updateWindows;
- (void)hide:(nullable id)s; - (void)unhide:(nullable id)s; - (void)orderFrontStandardAboutPanel:(nullable id)s;
@end
APPKIT_EXTERN NSApplication *_Null_unspecified NSApp;
APPKIT_EXTERN int NSApplicationMain(int argc, const char *_Nonnull argv[_Nonnull]);
APPKIT_EXTERN void NSBeep(void);
APPKIT_EXTERN NSRunLoopMode const NSModalPanelRunLoopMode, NSEventTrackingRunLoopMode;
APPKIT_EXTERN NSNotificationName const NSApplicationWillFinishLaunchingNotification, NSApplicationDidFinishLaunchingNotification, NSApplicationWillTerminateNotification, NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification;

typedef NSInteger NSControlStateValue;
enum { NSControlStateValueMixed = -1, NSControlStateValueOff, NSControlStateValueOn };
@interface NSMenu : NSObject <NSCoding, NSCopying>
@property (nonatomic, strong, nullable) NSAppearance *appearance;
@property (nonatomic, readonly) NSAppearance *effectiveAppearance;
- (instancetype)initWithTitle:(NSString *)t;
@property (copy) NSString *title;
@property (readonly, copy) NSArray<NSMenuItem *> *itemArray;
@property (readonly) NSInteger numberOfItems;
@property (readonly) NSSize size;
@property CGFloat minimumWidth;
@property (assign, nullable) NSMenu *supermenu;
@property (assign, nullable) id delegate;
@property BOOL autoenablesItems;
@property (null_resettable, strong) NSFont *font;
- (void)addItem:(NSMenuItem *)i; - (void)insertItem:(NSMenuItem *)i atIndex:(NSInteger)n; - (void)removeItem:(NSMenuItem *)i; - (void)removeItemAtIndex:(NSInteger)n; - (void)removeAllItems;
- (NSMenuItem *)addItemWithTitle:(NSString *)t action:(nullable SEL)a keyEquivalent:(NSString *)k;
- (nullable NSMenuItem *)itemAtIndex:(NSInteger)n; - (nullable NSMenuItem *)itemWithTag:(NSInteger)t; - (nullable NSMenuItem *)itemWithTitle:(NSString *)t; - (NSInteger)indexOfItem:(NSMenuItem *)i;
- (void)setSubmenu:(nullable NSMenu *)m forItem:(NSMenuItem *)i;
- (void)update; - (BOOL)performKeyEquivalent:(NSEvent *)e; - (void)performActionForItemAtIndex:(NSInteger)n;
+ (void)popUpContextMenu:(NSMenu *)m withEvent:(NSEvent *)e forView:(NSView *)v; + (void)popUpContextMenu:(NSMenu *)m withEvent:(NSEvent *)e forView:(NSView *)v withFont:(nullable NSFont *)f;
- (BOOL)popUpMenuPositioningItem:(nullable NSMenuItem *)i atLocation:(NSPoint)p inView:(nullable NSView *)v;
@end
typedef NS_ENUM(NSInteger, NSMenuItemImageVisibility) {
    NSMenuItemImageVisibilityAutomatic = 0,
    NSMenuItemImageVisibilityVisible = 1,
    NSMenuItemImageVisibilityHidden = 2,
};
@interface NSMenuItem : NSObject <NSCoding, NSCopying>
+ (NSMenuItem *)separatorItem;
- (instancetype)initWithTitle:(NSString *)t action:(nullable SEL)a keyEquivalent:(NSString *)k;
@property (copy) NSString *title, *keyEquivalent;
@property NSEventModifierFlags keyEquivalentModifierMask;
@property (nullable) SEL action;
@property (assign, nullable) id target;
@property (strong, nullable) id representedObject;
@property (strong, nullable) NSMenu *submenu;
@property (assign, nullable) NSMenu *menu;
@property NSInteger tag;
@property NSControlStateValue state;
@property NSMenuItemImageVisibility preferredImageVisibility;
@property (getter=isEnabled) BOOL enabled;
@property (getter=isHidden) BOOL hidden;
@property (readonly, getter=isSeparatorItem) BOOL separatorItem;
@end

@interface NSScreen : NSObject
@property (readonly, copy) NSDictionary<NSString *, id> *deviceDescription;
@property (class, readonly, copy) NSArray<NSScreen *> *screens;
@property (class, readonly, nullable) NSScreen *mainScreen;
@property (readonly) NSRect frame, visibleFrame;
@property (readonly) CGFloat backingScaleFactor;
@end
typedef NSString *NSPasteboardType;
APPKIT_EXTERN NSPasteboardType const NSPasteboardNameGeneral, NSPasteboardNameDrag, NSPasteboardTypeString, NSStringPboardType, NSPasteboardTypeURL, NSPasteboardTypePDF, NSPasteboardTypeFileURL;
APPKIT_EXTERN NSString *const NSPasteboardURLReadingFileURLsOnlyKey, *const NSPasteboardURLReadingContentsConformToTypesKey;
@class NSPasteboard;
// One of the things on a pasteboard, in several forms.
@interface NSPasteboardItem : NSObject
@property (readonly, copy) NSArray<NSPasteboardType> *types;
- (BOOL)setData:(NSData *)d forType:(NSPasteboardType)t; - (BOOL)setString:(NSString *)s forType:(NSPasteboardType)t; - (BOOL)setPropertyList:(id)o forType:(NSPasteboardType)t;
- (nullable NSData *)dataForType:(NSPasteboardType)t; - (nullable NSString *)stringForType:(NSPasteboardType)t; - (nullable id)propertyListForType:(NSPasteboardType)t;
- (nullable NSPasteboardType)availableTypeFromArray:(NSArray<NSPasteboardType> *)t; - (BOOL)setDataProvider:(id)p forTypes:(NSArray<NSPasteboardType> *)t;
@end
// Who promises data gives it when asked.
@interface NSObject (NSPasteboardOwner)
- (void)pasteboard:(NSPasteboard *)p provideDataForType:(NSPasteboardType)t; - (void)pasteboard:(nullable NSPasteboard *)p item:(NSPasteboardItem *)i provideDataForType:(NSPasteboardType)t;
@end
@protocol NSPasteboardWriting <NSObject>
- (NSArray<NSPasteboardType> *)writableTypesForPasteboard:(NSPasteboard *)p; - (nullable id)pasteboardPropertyListForType:(NSPasteboardType)t;
@end
@protocol NSPasteboardReading <NSObject>
+ (NSArray<NSPasteboardType> *)readableTypesForPasteboard:(NSPasteboard *)p;
@optional
+ (NSUInteger)readingOptionsForType:(NSPasteboardType)t pasteboard:(NSPasteboard *)p; - (nullable id)initWithPasteboardPropertyList:(id)o ofType:(NSPasteboardType)t;
@end
APPKIT_EXTERN NSPasteboardType const NSFilenamesPboardType;
@interface NSPasteboard : NSObject
@property (readonly, copy) NSString *name; + (NSPasteboard *)pasteboardWithUniqueName;
@property (nullable, readonly, copy) NSArray<NSPasteboardItem *> *pasteboardItems;
- (NSInteger)addTypes:(NSArray<NSPasteboardType> *)t owner:(nullable id)o; - (BOOL)canReadItemWithDataConformingToTypes:(NSArray<NSString *> *)t;
- (nullable id)propertyListForType:(NSPasteboardType)t; - (BOOL)setPropertyList:(id)o forType:(NSPasteboardType)t;
@property (class, readonly) NSPasteboard *generalPasteboard;
+ (NSPasteboard *)pasteboardWithName:(NSString *)n;
@property (readonly) NSInteger changeCount;
@property (readonly, copy, nullable) NSArray<NSPasteboardType> *types;
- (NSInteger)clearContents;
- (NSInteger)declareTypes:(NSArray<NSPasteboardType> *)t owner:(nullable id)o;
- (nullable NSArray *)readObjectsForClasses:(NSArray<Class> *)c options:(nullable NSDictionary *)o; - (BOOL)canReadObjectForClasses:(NSArray<Class> *)c options:(nullable NSDictionary *)o; - (BOOL)writeObjects:(NSArray *)a;
- (BOOL)setString:(NSString *)s forType:(NSPasteboardType)t; - (nullable NSString *)stringForType:(NSPasteboardType)t;
- (BOOL)setData:(nullable NSData *)d forType:(NSPasteboardType)t; - (nullable NSData *)dataForType:(NSPasteboardType)t;
- (nullable NSPasteboardType)availableTypeFromArray:(NSArray<NSPasteboardType> *)t;
@end
@interface NSEvent (NSCoreGraphics)
@property (readonly, nullable) struct __CGEvent *CGEvent;
+ (nullable NSEvent *)eventWithCGEvent:(struct __CGEvent *)e;
@end
NS_ASSUME_NONNULL_END
