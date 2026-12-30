/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSEvents.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_OPTIONS(NSUInteger, NSAutoresizingMaskOptions) { NSViewNotSizable, NSViewMinXMargin = 1, NSViewWidthSizable = 2, NSViewMaxXMargin = 4, NSViewMinYMargin = 8, NSViewHeightSizable = 16, NSViewMaxYMargin = 32 };
@interface NSView : NSResponder
- (instancetype)initWithFrame:(NSRect)r;
@property (readonly, nullable) NSWindow *window;
@property (readonly, nullable) NSView *superview;
@property (copy) NSArray<NSView *> *subviews;
@property NSRect frame, bounds;
@property (readonly, getter=isFlipped) BOOL flipped;
@property (readonly, getter=isOpaque) BOOL opaque;
@property (getter=isHidden) BOOL hidden;
@property (readonly, getter=isHiddenOrHasHiddenAncestor) BOOL hiddenOrHasHiddenAncestor;
@property (readonly, getter=isInFullScreenMode) BOOL inFullScreenMode; - (BOOL)enterFullScreenMode:(NSScreen *)s withOptions:(nullable NSDictionary *)o; - (void)exitFullScreenModeWithOptions:(nullable NSDictionary *)o;
@property BOOL autoresizesSubviews, needsDisplay, needsLayout, wantsLayer, translatesAutoresizingMaskIntoConstraints, postsFrameChangedNotifications;
@property NSAutoresizingMaskOptions autoresizingMask;
@property (copy, nullable) NSString *toolTip, *identifier;
@property (readonly) NSInteger tag;
@property (readonly) NSRect visibleRect;
@property (readonly) NSSize intrinsicContentSize, fittingSize;
@property (assign, nullable) NSView *nextKeyView;
- (void)setFrameSize:(NSSize)s; - (void)setFrameOrigin:(NSPoint)p; - (void)setBoundsOrigin:(NSPoint)p; - (void)setBoundsSize:(NSSize)s;
- (void)addSubview:(NSView *)v; - (void)addSubview:(NSView *)v positioned:(NSInteger)p relativeTo:(nullable NSView *)o; - (void)replaceSubview:(NSView *)v with:(NSView *)w; - (void)removeFromSuperview; - (void)removeFromSuperviewWithoutNeedingDisplay;
- (BOOL)isDescendantOf:(NSView *)v; - (nullable NSView *)viewWithTag:(NSInteger)t; - (nullable NSView *)hitTest:(NSPoint)p; - (BOOL)mouse:(NSPoint)p inRect:(NSRect)r; - (BOOL)acceptsFirstMouse:(nullable NSEvent *)e;
- (NSPoint)convertPoint:(NSPoint)p fromView:(nullable NSView *)v; - (NSPoint)convertPoint:(NSPoint)p toView:(nullable NSView *)v; - (NSRect)convertRect:(NSRect)r fromView:(nullable NSView *)v; - (NSRect)convertRect:(NSRect)r toView:(nullable NSView *)v; - (NSSize)convertSize:(NSSize)s fromView:(nullable NSView *)v; - (NSSize)convertSize:(NSSize)s toView:(nullable NSView *)v;
- (void)resizeSubviewsWithOldSize:(NSSize)s; - (void)resizeWithOldSuperviewSize:(NSSize)s; - (void)layout; - (void)layoutSubtreeIfNeeded;
+ (nullable NSView *)focusView;
- (void)lockFocus;
- (BOOL)lockFocusIfCanDraw;
- (void)unlockFocus;
- (void)drawRect:(NSRect)r; - (void)display; - (void)displayIfNeeded; @property (strong, nullable) CALayer *layer; - (CALayer *)makeBackingLayer; @property (readonly) BOOL wantsUpdateLayer; - (void)updateLayer;
- (void)setNeedsDisplayInRect:(NSRect)r;
- (void)viewWillMoveToWindow:(nullable NSWindow *)w; - (void)viewDidMoveToWindow; - (void)viewDidChangeBackingProperties; - (void)viewDidChangeEffectiveAppearance; - (void)viewWillMoveToSuperview:(nullable NSView *)v; - (void)viewDidMoveToSuperview; - (void)didAddSubview:(NSView *)v; - (void)willRemoveSubview:(NSView *)v; - (void)viewDidHide; - (void)viewDidUnhide; - (void)viewWillStartLiveResize; - (void)viewDidEndLiveResize;
- (void)invalidateIntrinsicContentSize; - (void)updateTrackingAreas; - (void)resetCursorRects;
@end
APPKIT_EXTERN NSNotificationName const NSViewFrameDidChangeNotification, NSViewBoundsDidChangeNotification;

typedef NS_OPTIONS(NSUInteger, NSWindowStyleMask) { NSWindowStyleMaskBorderless, NSWindowStyleMaskTitled = 1, NSWindowStyleMaskClosable = 2, NSWindowStyleMaskMiniaturizable = 4, NSWindowStyleMaskResizable = 8, NSWindowStyleMaskUtilityWindow = 16, NSWindowStyleMaskFullSizeContentView = 1 << 15 };
typedef NS_ENUM(NSUInteger, NSBackingStoreType) { NSBackingStoreRetained, NSBackingStoreNonretained, NSBackingStoreBuffered };
@protocol NSWindowDelegate <NSObject>
@optional
- (BOOL)windowShouldClose:(NSWindow *)w; - (BOOL)windowShouldZoom:(NSWindow *)w toFrame:(NSRect)r; - (NSRect)windowWillUseStandardFrame:(NSWindow *)w defaultFrame:(NSRect)r; - (void)windowWillClose:(NSNotification *)n; - (void)windowDidResize:(NSNotification *)n; - (NSSize)windowWillResize:(NSWindow *)w toSize:(NSSize)s;
- (void)windowDidBecomeKey:(NSNotification *)n; - (void)windowDidResignKey:(NSNotification *)n; - (void)windowDidBecomeMain:(NSNotification *)n; - (void)windowDidResignMain:(NSNotification *)n; - (void)windowDidMove:(NSNotification *)n;
@end
typedef NS_ENUM(NSInteger, NSWindowOrderingMode) { NSWindowAbove = 1, NSWindowBelow = -1, NSWindowOut = 0 };
typedef NS_OPTIONS(NSUInteger, NSWindowOcclusionState) { NSWindowOcclusionStateVisible = 1u << 1 };
@interface NSWindow : NSResponder
- (instancetype)initWithContentRect:(NSRect)r styleMask:(NSWindowStyleMask)m backing:(NSBackingStoreType)b defer:(BOOL)d;
+ (NSRect)frameRectForContentRect:(NSRect)r styleMask:(NSWindowStyleMask)m; + (NSRect)contentRectForFrameRect:(NSRect)r styleMask:(NSWindowStyleMask)m;
- (NSRect)frameRectForContentRect:(NSRect)r; - (NSRect)contentRectForFrameRect:(NSRect)r;
@property (copy) NSString *title;
@property (strong, nullable) NSView *contentView;
@property (assign, nullable) id<NSWindowDelegate> delegate;
@property (readonly) NSRect frame;
@property (readonly) NSInteger windowNumber;
@property NSWindowStyleMask styleMask;
@property NSInteger level;
@property NSSize minSize, maxSize, contentMinSize, contentMaxSize;
@property NSSize minFullScreenContentSize, maxFullScreenContentSize;
@property (copy, nullable) NSColor *backgroundColor;
@property CGFloat alphaValue;
@property BOOL releasedWhenClosed, hasShadow, acceptsMouseMovedEvents, documentEdited, canHide, hidesOnDeactivate, opaque;
@property (readonly, getter=isVisible) BOOL visible;
@property (readonly, getter=isKeyWindow) BOOL keyWindow;
@property (readonly, getter=isMainWindow) BOOL mainWindow;
@property (readonly) BOOL canBecomeKeyWindow, canBecomeMainWindow;
@property (readonly, nullable) NSResponder *firstResponder;
@property (assign, nullable) NSView *initialFirstResponder;
@property (readonly, nullable) NSScreen *screen;
@property (readonly) CGFloat backingScaleFactor;
- (BOOL)makeFirstResponder:(nullable NSResponder *)r;
- (void)makeKeyAndOrderFront:(nullable id)s; - (void)orderFront:(nullable id)s; - (void)orderFrontRegardless; - (void)orderBack:(nullable id)s; - (void)orderOut:(nullable id)s; - (void)makeKeyWindow; - (void)makeMainWindow;
- (void)close; - (void)performClose:(nullable id)s; - (void)center; - (void)setFrame:(NSRect)r display:(BOOL)d; - (void)setFrame:(NSRect)r display:(BOOL)d animate:(BOOL)a; - (void)setContentSize:(NSSize)s; - (void)setFrameOrigin:(NSPoint)p; - (void)setFrameTopLeftPoint:(NSPoint)p;
- (void)sendEvent:(NSEvent *)e; - (void)display; - (void)displayIfNeeded; - (NSPoint)mouseLocationOutsideOfEventStream; - (NSRect)convertRectToScreen:(NSRect)r; - (NSRect)convertRectFromScreen:(NSRect)r; - (NSPoint)convertPointToScreen:(NSPoint)p; - (NSPoint)convertPointFromScreen:(NSPoint)p;
@property (readonly) NSWindowOcclusionState occlusionState;
- (void)orderWindow:(NSWindowOrderingMode)m relativeTo:(NSInteger)other;
@end
@interface NSPanel : NSWindow
@end
APPKIT_EXTERN NSNotificationName const NSWindowWillCloseNotification, NSWindowDidResizeNotification, NSWindowDidMoveNotification, NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification, NSWindowDidBecomeMainNotification, NSWindowDidResignMainNotification;
NS_ASSUME_NONNULL_END
