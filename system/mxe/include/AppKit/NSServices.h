/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSBars.h>
NS_ASSUME_NONNULL_BEGIN
@class UTType, NSRunningApplication, NSWorkspaceOpenConfiguration;
typedef NSString *NSAppearanceName;
APPKIT_EXTERN NSAppearanceName const NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSAppearanceNameVibrantLight, NSAppearanceNameVibrantDark;
@interface NSAppearance : NSObject
+ (nullable NSAppearance *)appearanceNamed:(NSAppearanceName)n;
@property (class, strong, null_unspecified) NSAppearance *currentAppearance;
@property (class, readonly, strong) NSAppearance *currentDrawingAppearance;
@property (readonly, copy) NSAppearanceName name;
- (nullable NSAppearanceName)bestMatchFromAppearancesWithNames:(NSArray<NSAppearanceName> *)a;
- (void)performAsCurrentDrawingAppearance:(void (NS_NOESCAPE ^)(void))b;
@end
typedef NS_OPTIONS(NSUInteger, NSTrackingAreaOptions) { NSTrackingMouseEnteredAndExited = 1, NSTrackingMouseMoved = 2, NSTrackingCursorUpdate = 4, NSTrackingActiveWhenFirstResponder = 0x10, NSTrackingActiveInKeyWindow = 0x20, NSTrackingActiveInActiveApp = 0x40, NSTrackingActiveAlways = 0x80, NSTrackingAssumeInside = 0x100, NSTrackingInVisibleRect = 0x200, NSTrackingEnabledDuringMouseDrag = 0x400 };
@interface NSTrackingArea : NSObject <NSCopying>
- (instancetype)initWithRect:(NSRect)r options:(NSTrackingAreaOptions)o owner:(nullable id)w userInfo:(nullable NSDictionary *)i;
@property (readonly) NSRect rect;
@property (readonly) NSTrackingAreaOptions options;
@property (readonly, assign, nullable) id owner;
@property (readonly, copy, nullable) NSDictionary *userInfo;
@end
@interface NSView (NSMenus)
@property (strong, nullable) NSMenu *menu;
- (nullable NSMenu *)menuForEvent:(NSEvent *)e;
@end
@interface NSView (NSTracking)
@property (readonly, copy) NSArray<NSTrackingArea *> *trackingAreas;
- (void)addTrackingArea:(NSTrackingArea *)a; - (void)removeTrackingArea:(NSTrackingArea *)a;
@property (readonly, strong) NSAppearance *effectiveAppearance;
@property (strong, nullable) NSAppearance *appearance;
- (instancetype)animator;
@end
@interface NSWindow (NSPlaces)
@property (readonly) BOOL worksWhenModal;
@property (readonly, copy) NSString *frameAutosaveName;
@property (readonly, copy) NSString *stringWithSavedFrame; - (void)setFrameFromString:(NSString *)s; - (BOOL)setFrameAutosaveName:(NSString *)n; - (BOOL)setFrameUsingName:(NSString *)n; - (void)saveFrameUsingName:(NSString *)n;
@property (strong, nullable) NSViewController *contentViewController;
@property NSUInteger collectionBehavior;
@property (getter=isMovableByWindowBackground) BOOL movableByWindowBackground;
@property (getter=isExcludedFromWindowsMenu) BOOL excludedFromWindowsMenu;
@property (getter=isRestorable) BOOL restorable;
@property BOOL ignoresMouseEvents;
@property (readonly, strong) NSAppearance *effectiveAppearance;
- (void)endEditingFor:(nullable id)o; - (nullable NSText *)fieldEditor:(BOOL)y forObject:(nullable id)o; - (void)miniaturize:(nullable id)s; - (void)deminiaturize:(nullable id)s; - (void)zoom:(nullable id)s; @property (readonly, getter=isZoomed) BOOL zoomed; - (void)toggleFullScreen:(nullable id)s;
- (void)setContentBorderThickness:(CGFloat)t forEdge:(NSRectEdge)e;
- (instancetype)animator;
@end
@interface NSPanel (NSFloating)
@property (getter=isFloatingPanel) BOOL floatingPanel;
@property BOOL becomesKeyOnlyIfNeeded, worksWhenModal;
@end
@interface NSDockTile : NSObject
@property (readonly) NSSize size;
@property (strong, nullable) NSView *contentView;
@property BOOL showsApplicationBadge;
@property (copy, nullable) NSString *badgeLabel;
@property (readonly, assign, nullable) id owner;
- (void)display;
@end
typedef struct _NSModalSession *NSModalSession;
@interface NSApplication (NSServices)
@property (readonly, strong) NSDockTile *dockTile;
@property (strong, null_unspecified) NSImage *applicationIconImage;
@property (strong, nullable) NSAppearance *appearance;
@property (readonly, strong) NSAppearance *effectiveAppearance;
@property (assign, nullable) id servicesProvider;
- (NSInteger)requestUserAttention:(NSInteger)t; - (void)cancelUserAttentionRequest:(NSInteger)t;
@end
APPKIT_EXTERN NSString *const NSApplicationLaunchUserNotificationKey, *const NSApplicationLaunchIsDefaultLaunchKey;

@interface NSWorkspaceOpenConfiguration : NSObject <NSCopying>
+ (instancetype)configuration;
@property BOOL activates, hides, addsToRecentItems, promptsUserIfNeeded, createsNewApplicationInstance;
@property (copy) NSArray<NSString *> *arguments;
@end
@interface NSRunningApplication : NSObject
@property (class, readonly, strong) NSRunningApplication *currentApplication;
+ (NSArray<NSRunningApplication *> *)runningApplicationsWithBundleIdentifier:(NSString *)i; + (nullable instancetype)runningApplicationWithProcessIdentifier:(pid_t)p;
@property (readonly, copy, nullable) NSString *bundleIdentifier, *localizedName;
@property (readonly, copy, nullable) NSURL *bundleURL, *executableURL;
@property (readonly) pid_t processIdentifier;
@property (readonly, getter=isTerminated) BOOL terminated;
@property (readonly, getter=isActive) BOOL active;
@property (readonly, strong, nullable) NSImage *icon;
- (BOOL)activateWithOptions:(NSUInteger)o; - (BOOL)terminate;
@end
@interface NSWorkspace : NSObject
@property (class, readonly, strong) NSWorkspace *sharedWorkspace;
@property (readonly, strong) NSNotificationCenter *notificationCenter;
- (BOOL)openURL:(NSURL *)u; - (void)openURL:(NSURL *)u configuration:(NSWorkspaceOpenConfiguration *)c completionHandler:(void (^_Nullable)(NSRunningApplication *_Nullable a, NSError *_Nullable e))b; - (BOOL)openFile:(NSString *)p;
- (BOOL)selectFile:(nullable NSString *)p inFileViewerRootedAtPath:(NSString *)r; - (void)activateFileViewerSelectingURLs:(NSArray<NSURL *> *)a;
- (NSImage *)iconForFile:(NSString *)p; - (nullable NSImage *)iconForFiles:(NSArray<NSString *> *)a; - (NSImage *)iconForFileType:(NSString *)t; - (NSImage *)iconForContentType:(UTType *)t; - (BOOL)setIcon:(nullable NSImage *)i forFile:(NSString *)p options:(NSUInteger)o;
- (nullable NSURL *)URLForApplicationToOpenURL:(NSURL *)u; - (nullable NSURL *)URLForApplicationToOpenContentType:(UTType *)t; - (nullable NSURL *)URLForApplicationWithBundleIdentifier:(NSString *)i;
- (void)setDefaultApplicationAtURL:(NSURL *)u toOpenContentType:(UTType *)t completionHandler:(void (^_Nullable)(NSError *_Nullable e))b; - (void)setDefaultApplicationAtURL:(NSURL *)u toOpenURLsWithScheme:(NSString *)s completionHandler:(void (^_Nullable)(NSError *_Nullable e))b;
- (void)recycleURLs:(NSArray<NSURL *> *)a completionHandler:(void (^_Nullable)(NSDictionary<NSURL *, NSURL *> *n, NSError *_Nullable e))b;
- (nullable NSString *)typeOfFile:(NSString *)p error:(NSError **)e; - (BOOL)isFilePackageAtPath:(NSString *)p;
@property (readonly, copy) NSArray<NSRunningApplication *> *runningApplications;
@property (readonly, strong, nullable) NSRunningApplication *frontmostApplication;
@property (readonly) BOOL accessibilityDisplayShouldReduceMotion, accessibilityDisplayShouldIncreaseContrast, accessibilityDisplayShouldDifferentiateWithoutColor, accessibilityDisplayShouldReduceTransparency, accessibilityDisplayShouldInvertColors;
@end
APPKIT_EXTERN NSNotificationName const NSWorkspaceWillSleepNotification, NSWorkspaceDidWakeNotification, NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification, NSWorkspaceDidMountNotification, NSWorkspaceDidUnmountNotification;

@protocol NSAnimatablePropertyContainer
@end
@class CAMediaTimingFunction;
@interface NSAnimationContext : NSObject
+ (void)runAnimationGroup:(void (NS_NOESCAPE ^)(NSAnimationContext *c))b completionHandler:(void (^_Nullable)(void))d; + (void)runAnimationGroup:(void (NS_NOESCAPE ^)(NSAnimationContext *c))b;
+ (void)beginGrouping; + (void)endGrouping;
@property (class, readonly, strong) NSAnimationContext *currentContext;
@property NSTimeInterval duration;
@property BOOL allowsImplicitAnimation;
@property (strong, nullable) CAMediaTimingFunction *timingFunction;
@property (copy, nullable) void (^completionHandler)(void);
@end
typedef float NSAnimationProgress;
typedef NS_ENUM(NSUInteger, NSAnimationCurve) { NSAnimationEaseInOut, NSAnimationEaseIn, NSAnimationEaseOut, NSAnimationLinear };
typedef NS_ENUM(NSUInteger, NSAnimationBlockingMode) { NSAnimationBlocking, NSAnimationNonblocking, NSAnimationNonblockingThreaded };
@class NSAnimation;
@protocol NSAnimationDelegate <NSObject>
@optional
- (BOOL)animationShouldStart:(NSAnimation *)a; - (void)animationDidStop:(NSAnimation *)a; - (void)animationDidEnd:(NSAnimation *)a; - (float)animation:(NSAnimation *)a valueForProgress:(NSAnimationProgress)p; - (void)animation:(NSAnimation *)a didReachProgressMark:(NSAnimationProgress)p;
@end
@interface NSAnimation : NSObject
- (instancetype)initWithDuration:(NSTimeInterval)d animationCurve:(NSAnimationCurve)c;
- (void)startAnimation; - (void)stopAnimation;
@property (readonly, getter=isAnimating) BOOL animating;
@property NSAnimationProgress currentProgress;
@property NSTimeInterval duration;
@property NSAnimationBlockingMode animationBlockingMode;
@property NSAnimationCurve animationCurve;
@property float frameRate;
@property (readonly) float currentValue;
@property (assign, nullable) id<NSAnimationDelegate> delegate;
@property (copy) NSArray<NSNumber *> *progressMarks;
@end
typedef NSString *NSViewAnimationKey; typedef NSString *NSViewAnimationEffectName;
APPKIT_EXTERN NSViewAnimationKey const NSViewAnimationTargetKey, NSViewAnimationStartFrameKey, NSViewAnimationEndFrameKey, NSViewAnimationEffectKey;
APPKIT_EXTERN NSViewAnimationEffectName const NSViewAnimationFadeInEffect, NSViewAnimationFadeOutEffect;
@interface NSViewAnimation : NSAnimation
- (instancetype)initWithViewAnimations:(NSArray<NSDictionary *> *)a;
@property (copy) NSArray<NSDictionary *> *viewAnimations;
@end

@interface NSSound : NSObject
+ (nullable NSSound *)soundNamed:(NSString *)n; - (nullable instancetype)initWithContentsOfFile:(NSString *)p byReference:(BOOL)y; - (nullable instancetype)initWithContentsOfURL:(NSURL *)u byReference:(BOOL)y;
- (BOOL)play; - (BOOL)stop;
@property (readonly, copy, nullable) NSString *name;
@property float volume;
@property (readonly, getter=isPlaying) BOOL playing;
@end
@interface NSSharingService : NSObject
+ (NSArray<NSSharingService *> *)sharingServicesForItems:(NSArray *)a; + (nullable NSSharingService *)sharingServiceNamed:(NSString *)n;
@property (readonly, copy) NSString *title;
@property (readonly, strong) NSImage *image;
- (void)performWithItems:(NSArray *)a; - (BOOL)canPerformWithItems:(nullable NSArray *)a;
@end
@interface NSSharingServicePicker : NSObject
- (instancetype)initWithItems:(NSArray *)a;
@property (assign, nullable) id delegate;
- (void)showRelativeToRect:(NSRect)r ofView:(NSView *)v preferredEdge:(NSRectEdge)e;
@end
@class NSWindowController;
typedef NS_ENUM(NSUInteger, NSDocumentChangeType) {
  NSChangeDone = 0, NSChangeUndone = 1, NSChangeCleared = 2,
  NSChangeReadOtherContents = 3, NSChangeAutosaved = 4, NSChangeRedone = 5
};

@interface NSDocument : NSObject
@property (copy, nullable) NSURL *fileURL;
@property (copy, nullable) NSString *fileType;
@property (copy) NSString *displayName;
@property (readonly, getter=isDocumentEdited) BOOL documentEdited;
@property (readonly, copy) NSArray<NSWindowController *> *windowControllers;
@property (readonly, copy, nullable) NSString *windowNibName;
- (void)updateChangeCount:(NSDocumentChangeType)change;
- (void)addWindowController:(NSWindowController *)controller;
- (void)removeWindowController:(NSWindowController *)controller;
- (void)makeWindowControllers;
- (void)showWindows;
- (void)close;
@end

@interface NSDocumentController : NSObject
// Per-controller interval in seconds. No document persistence is implied.
@property NSTimeInterval autosavingDelay;
@property (class, readonly, strong) NSDocumentController *sharedDocumentController;
@property (readonly, copy) NSArray<NSURL *> *recentDocumentURLs;
@property (readonly, copy) NSArray<NSDocument *> *documents;
- (void)addDocument:(NSDocument *)document;
- (void)removeDocument:(NSDocument *)document;
- (nullable NSDocument *)documentForURL:(NSURL *)url;
- (void)noteNewRecentDocumentURL:(NSURL *)u; - (void)clearRecentDocuments:(nullable id)s;
@end
@interface NSHelpManager : NSObject
@property (class, readonly, strong) NSHelpManager *sharedHelpManager;
- (void)openHelpAnchor:(NSString *)a inBook:(nullable NSString *)b; - (void)findString:(NSString *)q inBook:(nullable NSString *)b;
@end
@interface NSColorPanel : NSPanel
@property (class, readonly, strong) NSColorPanel *sharedColorPanel;
@property (class, readonly) BOOL sharedColorPanelExists;
@property (strong) NSColor *color;
@property BOOL showsAlpha, continuous;
- (void)setTarget:(nullable id)t; - (void)setAction:(nullable SEL)a;
@end
APPKIT_EXTERN NSNotificationName const NSColorPanelColorDidChangeNotification;
@interface NSColorWell : NSControl
@property (copy) NSColor *color;
@property (getter=isBordered) BOOL bordered;
@property (readonly) BOOL isActive;
@property NSInteger colorWellStyle;
- (void)activate:(BOOL)exclusive; - (void)deactivate; - (void)takeColorFrom:(nullable id)o;
@end
typedef NS_OPTIONS(NSUInteger, NSDatePickerElementFlags) { NSDatePickerElementFlagHourMinute = 0x0c, NSDatePickerElementFlagHourMinuteSecond = 0x0e, NSDatePickerElementFlagTimeZone = 0x10, NSDatePickerElementFlagYearMonth = 0xc0, NSDatePickerElementFlagYearMonthDay = 0xe0, NSDatePickerElementFlagEra = 0x100 };
@interface NSDatePickerCell : NSActionCell
@end
@interface NSDatePicker : NSControl
@property (copy) NSDate *dateValue;
@property (copy, nullable) NSDate *minDate, *maxDate;
@property (copy, nullable) NSCalendar *calendar;
@property (copy, nullable) NSTimeZone *timeZone;
@property NSDatePickerElementFlags datePickerElements;
@property NSUInteger datePickerStyle, datePickerMode;
@property (assign, nullable) id delegate;
@end
typedef NS_ENUM(NSUInteger, NSLevelIndicatorStyle) { NSLevelIndicatorStyleRelevancy, NSLevelIndicatorStyleContinuousCapacity, NSLevelIndicatorStyleDiscreteCapacity, NSLevelIndicatorStyleRating };
@interface NSLevelIndicatorCell : NSActionCell
- (instancetype)initWithLevelIndicatorStyle:(NSLevelIndicatorStyle)s;
@property NSLevelIndicatorStyle levelIndicatorStyle;
@property double minValue, maxValue, warningValue, criticalValue;
@property NSInteger numberOfTickMarks;
@end
@interface NSPredicateEditorRowTemplate : NSObject <NSCopying>
- (instancetype)initWithCompoundTypes:(NSArray<NSNumber *> *)a; - (instancetype)initWithLeftExpressions:(NSArray *)a rightExpressions:(NSArray *)b modifier:(NSUInteger)m operators:(NSArray<NSNumber *> *)o options:(NSUInteger)p;
@property (readonly, copy) NSArray<NSView *> *templateViews;
- (double)matchForPredicate:(NSPredicate *)p; - (void)setPredicate:(NSPredicate *)p; - (NSPredicate *)predicateWithSubpredicates:(nullable NSArray *)a;
@end
APPKIT_EXTERN NSString *const NSDocumentTypeDocumentAttribute, *const NSPlainTextDocumentType, *const NSRTFTextDocumentType, *const NSHTMLTextDocumentType;
@interface NSAttributedString (NSAttributedStringDocumentFormats)
- (nullable instancetype)initWithData:(NSData *)d options:(nullable NSDictionary *)o documentAttributes:(NSDictionary *_Nullable *_Nullable)a error:(NSError **)e; - (nullable instancetype)initWithURL:(NSURL *)u options:(nullable NSDictionary *)o documentAttributes:(NSDictionary *_Nullable *_Nullable)a error:(NSError **)e; - (nullable instancetype)initWithRTF:(NSData *)d documentAttributes:(NSDictionary *_Nullable *_Nullable)a;
@end
NS_ASSUME_NONNULL_END
NS_ASSUME_NONNULL_BEGIN
typedef NS_OPTIONS(NSUInteger, NSFontTraitMask) { NSItalicFontMask = 1, NSBoldFontMask = 2, NSUnboldFontMask = 4, NSNonStandardCharacterSetFontMask = 8, NSNarrowFontMask = 16, NSExpandedFontMask = 32, NSCondensedFontMask = 64, NSSmallCapsFontMask = 128, NSPosterFontMask = 256, NSCompressedFontMask = 512, NSFixedPitchFontMask = 1024, NSUnitalicFontMask = 1 << 24 };
@interface NSFontManager : NSObject
@property (class, readonly, strong) NSFontManager *sharedFontManager;
@property (readonly, copy) NSArray<NSString *> *availableFontFamilies, *availableFonts;
@property (assign, nullable) id target, delegate;
@property (nullable) SEL action;
@property (readonly, strong, nullable) NSFont *selectedFont;
- (void)setSelectedFont:(NSFont *)f isMultiple:(BOOL)y;
- (nullable NSArray<NSArray *> *)availableMembersOfFontFamily:(NSString *)family;
- (NSFont *)convertFont:(NSFont *)f; - (NSFont *)convertFont:(NSFont *)f toSize:(CGFloat)s; - (NSFont *)convertFont:(NSFont *)f toHaveTrait:(NSFontTraitMask)t; - (NSFont *)convertFont:(NSFont *)f toNotHaveTrait:(NSFontTraitMask)t; - (NSFontTraitMask)traitsOfFont:(NSFont *)f;
- (nullable NSFont *)fontWithFamily:(NSString *)n traits:(NSFontTraitMask)t weight:(NSInteger)w size:(CGFloat)s;
@end
NS_ASSUME_NONNULL_END
