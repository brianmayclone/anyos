// What a program wants from the desktop around it: opening things, icons,
// the Dock, colours, sounds. Also animations, which end at once.
#import "view.h"
#include <unistd.h>
#import "signs.h"
#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }
#define HELD(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { if (v != field) { [field autorelease]; field = [v retain]; } }
#define COPY(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { if (v != field) { [field autorelease]; field = [v copy]; } }
#define SHARED(name, type) + (type *)name { static type *o; if (!o) o = [[self alloc] init]; return o; }

NAMED(NSAppearanceNameAqua, "NSAppearanceNameAqua") NAMED(NSAppearanceNameDarkAqua, "NSAppearanceNameDarkAqua") NAMED(NSAppearanceNameVibrantLight, "NSAppearanceNameVibrantLight") NAMED(NSAppearanceNameVibrantDark, "NSAppearanceNameVibrantDark") NAMED(NSAppearanceNameAccessibilityHighContrastAqua, "NSAppearanceNameAccessibilityAqua") NAMED(NSAppearanceNameAccessibilityHighContrastDarkAqua, "NSAppearanceNameAccessibilityDarkAqua") NAMED(NSAppearanceNameAccessibilityHighContrastVibrantLight, "NSAppearanceNameAccessibilityVibrantLight") NAMED(NSAppearanceNameAccessibilityHighContrastVibrantDark, "NSAppearanceNameAccessibilityVibrantDark")
@implementation NSAppearance { NSString *_name; }
+ (NSAppearance *)appearanceNamed:(NSString *)n { if (!n) return nil; NSAppearance *a = [[[self alloc] init] autorelease]; a->_name = [n copy]; return a; }
+ (NSAppearance *)currentDrawingAppearance { return [self appearanceNamed:display.dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua]; } + (NSAppearance *)currentAppearance { return [self currentDrawingAppearance]; } + (void)setCurrentAppearance:(NSAppearance *)a { }
- (void)dealloc { [_name release]; [super dealloc]; } - (NSString *)name { return _name; } - (BOOL)isEqual:(id)o { return [o isKindOfClass:[NSAppearance class]] && [_name isEqual:[o name]]; } - (NSUInteger)hash { return [_name hash]; }
- (NSString *)bestMatchFromAppearancesWithNames:(NSArray *)a { if ([a containsObject:_name]) return _name; BOOL dark = [_name rangeOfString:@"Dark"].location != NSNotFound; NSString *n = dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua; return [a containsObject:n] ? n : [a containsObject:NSAppearanceNameAqua] ? NSAppearanceNameAqua : [a firstObject]; }
- (void)performAsCurrentDrawingAppearance:(void (^)(void))b { b(); }
@end

@implementation NSTrackingArea { NSRect _rect; NSTrackingAreaOptions _options; id _owner; NSDictionary *_info; }
- (id)initWithRect:(NSRect)r options:(NSTrackingAreaOptions)o owner:(id)w userInfo:(NSDictionary *)i { if ((self = [super init])) { _rect = r; _options = o; _owner = w; _info = [i copy]; } return self; }
- (void)dealloc { [_info release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { return [self retain]; } - (NSRect)rect { return _rect; } - (NSTrackingAreaOptions)options { return _options; } - (id)owner { return _owner; } - (NSDictionary *)userInfo { return _info; }
@end
static char areas_key;
@implementation NSView (NSTracking)
- (NSArray *)trackingAreas { NSArray *a = objc_getAssociatedObject(self, &areas_key); return a ? [[a copy] autorelease] : [NSArray array]; }
- (void)addTrackingArea:(NSTrackingArea *)a { NSMutableArray *all = objc_getAssociatedObject(self, &areas_key); if (!all) { all = [NSMutableArray array]; objc_setAssociatedObject(self, &areas_key, all, OBJC_ASSOCIATION_RETAIN_NONATOMIC); } [all addObject:a]; }
- (void)removeTrackingArea:(NSTrackingArea *)a { [(NSMutableArray *)objc_getAssociatedObject(self, &areas_key) removeObjectIdenticalTo:a]; }
- (NSAppearance *)effectiveAppearance { return [NSAppearance currentDrawingAppearance]; } - (NSAppearance *)appearance { return nil; } - (void)setAppearance:(NSAppearance *)a { }
- (id)animator { return self; }
@end
@implementation NSWindow (NSAnimator)
- (id)animator { return self; }
@end

// ---- The desktop
NAMED(NSApplicationLaunchUserNotificationKey, "NSApplicationLaunchUserNotificationKey") NAMED(NSApplicationLaunchIsDefaultLaunchKey, "NSApplicationLaunchIsDefaultLaunchKey")
@implementation NSDockTile { NSView *_view; NSString *_badge; BOOL _shows; }
- (NSSize)size { return NSMakeSize(128, 128); } HELD(NSView *, contentView, setContentView, _view) VALUE(BOOL, showsApplicationBadge, setShowsApplicationBadge, _shows) COPY(NSString *, badgeLabel, setBadgeLabel, _badge) - (id)owner { return NSApp; } - (void)display { }
- (void)dealloc { [_view release]; [_badge release]; [super dealloc]; }
@end
static NSImage *app_icon; static id services_provider;
@implementation NSApplication (NSServices)
- (NSDockTile *)dockTile { static NSDockTile *t; if (!t) t = [[NSDockTile alloc] init]; return t; }
- (NSImage *)applicationIconImage { if (!app_icon) { NSString *n = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleIconFile"]; app_icon = [(n ? [NSImage imageNamed:[n stringByDeletingPathExtension]] : nil) retain]; if (!app_icon) app_icon = [[[NSWorkspace sharedWorkspace] iconForFileType:@"app"] retain]; } return app_icon; } - (void)setApplicationIconImage:(NSImage *)i { [i retain]; [app_icon release]; app_icon = i; }
- (id)servicesProvider { return services_provider; } - (void)setServicesProvider:(id)o { services_provider = o; } - (NSInteger)requestUserAttention:(NSInteger)t { return 0; } - (void)cancelUserAttentionRequest:(NSInteger)t { }
@end
@implementation NSWorkspaceOpenConfiguration { BOOL _hides, _quiet, _asks, _more, _recent; NSArray *_arguments; }
+ (id)configuration { return [[[self alloc] init] autorelease]; } - (id)copyWithZone:(NSZone *)z { NSWorkspaceOpenConfiguration *c = [[[self class] alloc] init]; c->_hides = _hides; c->_quiet = _quiet; c->_asks = _asks; c->_more = _more; c->_recent = _recent; c->_arguments = [_arguments copy]; return c; } - (void)dealloc { [_arguments release]; [super dealloc]; }
- (BOOL)activates { return !_quiet; } - (void)setActivates:(BOOL)y { _quiet = !y; } VALUE(BOOL, hides, setHides, _hides) VALUE(BOOL, addsToRecentItems, setAddsToRecentItems, _recent) VALUE(BOOL, promptsUserIfNeeded, setPromptsUserIfNeeded, _asks) VALUE(BOOL, createsNewApplicationInstance, setCreatesNewApplicationInstance, _more)
- (NSArray *)arguments { return _arguments ? _arguments : [NSArray array]; } - (void)setArguments:(NSArray *)a { [_arguments autorelease]; _arguments = [a copy]; }
@end
@implementation NSRunningApplication
SHARED(currentApplication, NSRunningApplication)
+ (NSArray *)runningApplicationsWithBundleIdentifier:(NSString *)i { return [i isEqual:[[NSBundle mainBundle] bundleIdentifier]] ? [NSArray arrayWithObject:[self currentApplication]] : [NSArray array]; } + (id)runningApplicationWithProcessIdentifier:(pid_t)p { return p == getpid() ? [self currentApplication] : nil; }
- (NSString *)bundleIdentifier { return [[NSBundle mainBundle] bundleIdentifier]; } - (NSString *)localizedName { NSString *n = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleName"]; return n ? n : [[NSProcessInfo processInfo] processName]; } - (NSURL *)bundleURL { return [[NSBundle mainBundle] bundleURL]; } - (NSURL *)executableURL { return [[NSBundle mainBundle] executableURL]; }
- (pid_t)processIdentifier { return getpid(); } - (BOOL)isTerminated { return NO; } - (BOOL)isActive { return [NSApp isActive]; } - (NSImage *)icon { return [NSApp applicationIconImage]; } - (BOOL)activateWithOptions:(NSUInteger)o { return YES; } - (BOOL)terminate { [NSApp terminate:nil]; return YES; }
@end

NAMED(NSWorkspaceActiveSpaceDidChangeNotification, "NSWorkspaceActiveSpaceDidChangeNotification") NAMED(NSWorkspaceWillUnmountNotification, "NSWorkspaceWillUnmountNotification") NAMED(NSTextContentTypeUsername, "NSTextContentTypeUsername") NAMED(NSTextContentTypePassword, "NSTextContentTypePassword")
NAMED(NSWorkspaceWillSleepNotification, "NSWorkspaceWillSleepNotification") NAMED(NSWorkspaceDidWakeNotification, "NSWorkspaceDidWakeNotification") NAMED(NSWorkspaceDidLaunchApplicationNotification, "NSWorkspaceDidLaunchApplicationNotification") NAMED(NSWorkspaceDidTerminateApplicationNotification, "NSWorkspaceDidTerminateApplicationNotification") NAMED(NSWorkspaceDidMountNotification, "NSWorkspaceDidMountNotification") NAMED(NSWorkspaceDidUnmountNotification, "NSWorkspaceDidUnmountNotification")
@interface NSObject (MXETypes)
- (NSString *)preferredFilenameExtension;
@end
@implementation NSWorkspace
SHARED(sharedWorkspace, NSWorkspace)
- (NSNotificationCenter *)notificationCenter { static NSNotificationCenter *c; if (!c) c = [[NSNotificationCenter alloc] init]; return c; }
// The other side decides which application it is, and refuses what is neither a page nor a file.
static BOOL open_there(uint32_t how, NSString *s) { if (!display.online || ![s length]) return NO; const char *t = [s UTF8String]; size_t n = t ? strlen(t) : 0; if (!n || n > 4096) return NO; NSMutableData *d = [NSMutableData dataWithBytes:&how length:4]; [d appendBytes:t length:n]; display_send(MESSAGE_OPEN, 0, [d bytes], [d length]); return YES; }
- (BOOL)openURL:(NSURL *)u { if ([u isFileURL]) return [self openFile:[u path]]; NSString *s = [[u scheme] lowercaseString]; return ([s isEqual:@"http"] || [s isEqual:@"https"]) && open_there(OPEN_PAGE, [u absoluteString]); }
- (void)openURL:(NSURL *)u configuration:(NSWorkspaceOpenConfiguration *)c completionHandler:(void (^)(NSRunningApplication *, NSError *))b { BOOL y = [self openURL:u]; if (!b) return; b = [[b copy] autorelease]; NSError *e = y ? nil : [NSError errorWithDomain:NSCocoaErrorDomain code:256 userInfo:nil]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ b(nil, e); }); }
- (BOOL)openFile:(NSString *)p { return [[NSFileManager defaultManager] fileExistsAtPath:p] && open_there(OPEN_FILE, p); }
- (BOOL)selectFile:(NSString *)p inFileViewerRootedAtPath:(NSString *)r { return open_there(OPEN_FOLDER, p ? p : r); } - (void)activateFileViewerSelectingURLs:(NSArray *)a { if ([[a firstObject] isFileURL]) open_there(OPEN_FOLDER, [[a firstObject] path]); }
// Plain drawings of a folder, a program and a sheet of paper.
- (NSImage *)_icon:(int)kind {
  static NSImage *ready[3]; if (ready[kind]) return ready[kind]; NSImage *i = [NSImage imageWithSize:NSMakeSize(32, 32) flipped:NO drawingHandler:^BOOL(NSRect r) {
    [NSGraphicsContext saveGraphicsState]; CGContextScaleCTM([[NSGraphicsContext currentContext] CGContext], r.size.width / 32, r.size.height / 32);
    if (kind == 0) { [[NSColor colorWithSRGBRed:.25 green:.55 blue:.88 alpha:1] set]; [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(3, 14, 13, 13) xRadius:2.5 yRadius:2.5] fill]; [[NSColor colorWithSRGBRed:.38 green:.68 blue:.97 alpha:1] set]; [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(3, 5, 26, 18) xRadius:3 yRadius:3] fill]; }
    else if (kind == 1) { [[NSColor colorWithSRGBRed:.45 green:.5 blue:.58 alpha:1] set]; [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(3, 3, 26, 26) xRadius:7 yRadius:7] fill]; [[NSColor whiteColor] set]; [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(10, 10, 12, 12) xRadius:3 yRadius:3] fill]; }
    else { [[NSColor colorWithSRGBRed:.93 green:.94 blue:.96 alpha:1] set]; [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(6, 3, 20, 26) xRadius:2.5 yRadius:2.5] fill]; [[NSColor colorWithSRGBRed:.68 green:.72 blue:.78 alpha:1] set]; for (int k = 0; k < 4; k++) NSRectFill(NSMakeRect(10, 9 + 4 * k, k == 0 ? 8 : 12, 1.5)); }
    [NSGraphicsContext restoreGraphicsState]; return YES; }]; return ready[kind] = [i retain];
}
- (NSImage *)iconForFile:(NSString *)p { BOOL folder = NO; [[NSFileManager defaultManager] fileExistsAtPath:p isDirectory:&folder]; return [[p pathExtension] isEqual:@"app"] ? [self _icon:1] : [self _icon:folder ? 0 : 2]; } - (NSImage *)iconForFiles:(NSArray *)a { return [a count] == 1 ? [self iconForFile:[a firstObject]] : [self _icon:2]; }
- (NSImage *)iconForFileType:(NSString *)t { if ([t length] == 6 && [t hasPrefix:@"'"] && [t hasSuffix:@"'"]) { uint32_t four = 0; for (NSUInteger k = 1; k < 5; k++) four = four << 8 | (uint8_t)[t characterAtIndex:k]; NSImage *i = MXESign(four); if (i) return i; } return [self _icon:[t isEqual:@"app"] || [t isEqual:@"com.apple.application-bundle"] ? 1 : [t isEqual:@"public.folder"] || [t isEqual:@"public.directory"] || [t isEqual:@"'fldr'"] || [t isEqual:NSFileTypeDirectory] ? 0 : 2]; }
- (NSImage *)iconForContentType:(id)t { return [self iconForFileType:[t respondsToSelector:@selector(identifier)] ? [t identifier] : @""]; } - (BOOL)setIcon:(NSImage *)i forFile:(NSString *)p options:(NSUInteger)o { return NO; }
- (NSURL *)URLForApplicationToOpenURL:(NSURL *)u { return nil; } - (NSURL *)URLForApplicationToOpenContentType:(id)t { return nil; } - (NSURL *)URLForApplicationWithBundleIdentifier:(NSString *)i { return [i isEqual:[[NSBundle mainBundle] bundleIdentifier]] ? [[NSBundle mainBundle] bundleURL] : nil; }
// A program cannot take over file types or addresses by itself.
static void refuse(void (^b)(NSError *)) { if (!b) return; b = [[b copy] autorelease]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ b([NSError errorWithDomain:NSCocoaErrorDomain code:3328 userInfo:nil]); }); }
- (void)setDefaultApplicationAtURL:(NSURL *)u toOpenContentType:(id)t completionHandler:(void (^)(NSError *))b { refuse(b); } - (void)setDefaultApplicationAtURL:(NSURL *)u toOpenURLsWithScheme:(NSString *)s completionHandler:(void (^)(NSError *))b { refuse(b); }
- (void)recycleURLs:(NSArray *)a completionHandler:(void (^)(NSDictionary *, NSError *))b {
  NSMutableDictionary *moved = [NSMutableDictionary dictionary]; NSError *e = nil; for (NSURL *u in a) { NSURL *to = nil; if ([[NSFileManager defaultManager] trashItemAtURL:u resultingItemURL:&to error:&e]) [moved setObject:to ? to : u forKey:u]; } if (!b) return; b = [[b copy] autorelease]; dispatch_async(dispatch_get_main_queue(), ^{ b(moved, e); });
}
- (NSString *)typeOfFile:(NSString *)p error:(NSError **)e { BOOL folder = NO; if (![[NSFileManager defaultManager] fileExistsAtPath:p isDirectory:&folder]) { if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:260 userInfo:[NSDictionary dictionaryWithObject:p ? p : @"" forKey:NSFilePathErrorKey]]; return nil; } NSString *x = [[p pathExtension] lowercaseString]; return folder ? ([x isEqual:@"app"] ? @"com.apple.application-bundle" : @"public.folder") : [x isEqual:@"torrent"] ? @"org.bittorrent.torrent" : [x isEqual:@"txt"] ? @"public.plain-text" : @"public.data"; }
- (BOOL)isFilePackageAtPath:(NSString *)p { BOOL folder = NO; return [[NSFileManager defaultManager] fileExistsAtPath:p isDirectory:&folder] && folder && [[NSArray arrayWithObjects:@"app", @"bundle", @"framework", @"plugin", @"rtfd", nil] containsObject:[[p pathExtension] lowercaseString]]; }
// Programs of the desktop have no bundles that a Mac program could look into.
- (NSArray *)URLsForApplicationsToOpenURL:(NSURL *)u { return [NSArray array]; } - (NSArray *)URLsForApplicationsWithBundleIdentifier:(NSString *)i { NSURL *u = [self URLForApplicationWithBundleIdentifier:i]; return u ? [NSArray arrayWithObject:u] : [NSArray array]; }
- (NSString *)absolutePathForAppBundleWithIdentifier:(NSString *)i { return [[self URLForApplicationWithBundleIdentifier:i] path]; } - (NSString *)fullPathForApplication:(NSString *)n { return nil; } - (BOOL)launchApplication:(NSString *)n { return NO; } - (void)noteFileSystemChanged:(NSString *)p { }
- (BOOL)openFile:(NSString *)p withApplication:(NSString *)a { return [self openFile:p]; } - (BOOL)openFile:(NSString *)p withApplication:(NSString *)a andDeactivate:(BOOL)y { return [self openFile:p]; }
- (BOOL)performFileOperation:(NSString *)o source:(NSString *)s destination:(NSString *)d files:(NSArray *)a tag:(NSInteger *)t {
  NSFileManager *m = [NSFileManager defaultManager]; BOOL good = YES; if (t) *t = 0; for (NSString *n in a) { NSString *p = [s stringByAppendingPathComponent:n], *q = [d stringByAppendingPathComponent:n];
    good &= [o isEqual:@"recycle"] ? [m trashItemAtURL:[NSURL fileURLWithPath:p] resultingItemURL:NULL error:NULL] : [o isEqual:@"destroy"] ? [m removeItemAtPath:p error:NULL] : [o isEqual:@"move"] ? [m moveItemAtPath:p toPath:q error:NULL] : [o isEqual:@"copy"] ? [m copyItemAtPath:p toPath:q error:NULL] : NO; } return good;
}
- (NSArray *)runningApplications { return [NSArray arrayWithObject:[NSRunningApplication currentApplication]]; } - (NSRunningApplication *)frontmostApplication { return [NSApp isActive] ? [NSRunningApplication currentApplication] : nil; } - (BOOL)accessibilityDisplayShouldReduceMotion { return YES; } - (BOOL)accessibilityDisplayShouldIncreaseContrast { return NO; } - (BOOL)accessibilityDisplayShouldDifferentiateWithoutColor { return NO; } - (BOOL)accessibilityDisplayShouldReduceTransparency { return NO; } - (BOOL)accessibilityDisplayShouldInvertColors { return NO; }
@end

// ---- Animations
@implementation NSAnimationContext { NSTimeInterval _time; BOOL _implicit; id _curve; void (^_done)(void); }
static NSMutableArray *contexts(void) { static NSMutableArray *a; if (!a) a = [[NSMutableArray alloc] initWithObjects:[[[NSAnimationContext alloc] init] autorelease], nil]; return a; }
+ (NSAnimationContext *)currentContext { return [contexts() lastObject]; } + (void)beginGrouping { NSAnimationContext *c = [[self alloc] init]; [contexts() addObject:c]; [c release]; }
+ (void)endGrouping { NSMutableArray *a = contexts(); if ([a count] < 2) return; NSAnimationContext *c = [[a lastObject] retain]; [a removeLastObject]; void (^b)(void) = c->_done; c->_done = nil; [c release]; if (b) { dispatch_async(dispatch_get_main_queue(), b); [b release]; } }
+ (void)runAnimationGroup:(void (^)(NSAnimationContext *))b completionHandler:(void (^)(void))d { [self beginGrouping]; NSAnimationContext *c = [self currentContext]; [c setCompletionHandler:d]; if (b) b(c); [self endGrouping]; } + (void)runAnimationGroup:(void (^)(NSAnimationContext *))b { [self runAnimationGroup:b completionHandler:nil]; }
- (id)init { if ((self = [super init])) _time = .25; return self; } - (void)dealloc { [_curve release]; [_done release]; [super dealloc]; } VALUE(NSTimeInterval, duration, setDuration, _time) VALUE(BOOL, allowsImplicitAnimation, setAllowsImplicitAnimation, _implicit) HELD(id, timingFunction, setTimingFunction, _curve) COPY(id, completionHandler, setCompletionHandler, _done)
@end
@implementation NSAnimation { NSTimeInterval _time, _began; NSAnimationCurve _curve; NSAnimationBlockingMode _mode; float _rate, _now, _from; __weak id _delegate; NSArray *_marks; NSTimer *_timer; }
- (id)init { return [self initWithDuration:.25 animationCurve:NSAnimationEaseInOut]; } - (id)initWithDuration:(NSTimeInterval)d animationCurve:(NSAnimationCurve)c { if ((self = [super init])) { _time = d; _curve = c; _rate = 30; _marks = [[NSArray alloc] init]; } return self; } - (void)dealloc { [_timer invalidate]; [_marks release]; [super dealloc]; }
VALUE(NSTimeInterval, duration, setDuration, _time) VALUE(NSAnimationBlockingMode, animationBlockingMode, setAnimationBlockingMode, _mode) VALUE(NSAnimationCurve, animationCurve, setAnimationCurve, _curve) VALUE(float, frameRate, setFrameRate, _rate) VALUE(id, delegate, setDelegate, _delegate) - (NSAnimationProgress)currentProgress { return _now; } - (void)setCurrentProgress:(NSAnimationProgress)p { _now = fmaxf(0, fminf(1, p)); }
- (float)currentValue { if ([_delegate respondsToSelector:@selector(animation:valueForProgress:)]) return [_delegate animation:self valueForProgress:_now]; float p = _now; switch (_curve) { case NSAnimationEaseIn: return p * p; case NSAnimationEaseOut: return p * (2 - p); case NSAnimationLinear: return p; default: return p * p * (3 - 2 * p); } }
- (NSArray *)progressMarks { return _marks; } - (void)setProgressMarks:(NSArray *)a { [_marks autorelease]; _marks = a ? [a copy] : [[NSArray alloc] init]; } - (void)addProgressMark:(NSAnimationProgress)p { [self setProgressMarks:[_marks arrayByAddingObject:[NSNumber numberWithFloat:p]]]; } - (BOOL)isAnimating { return _timer != nil; }
- (void)_step:(NSTimer *)t {
  float before = _now, p = _time > 0 ? (float)(([NSDate timeIntervalSinceReferenceDate] - _began) / _time) + _from : 1; [self setCurrentProgress:p]; for (NSNumber *m in [[_marks retain] autorelease]) if ([m floatValue] > before && [m floatValue] <= _now && [_delegate respondsToSelector:@selector(animation:didReachProgressMark:)]) [_delegate animation:self didReachProgressMark:[m floatValue]];
  if (_now < 1 || !_timer) return; [self retain]; [_timer invalidate]; _timer = nil; if ([_delegate respondsToSelector:@selector(animationDidEnd:)]) [_delegate animationDidEnd:self]; [self release];
}
- (void)startAnimation {
  if (_timer) return; if ([_delegate respondsToSelector:@selector(animationShouldStart:)] && ![_delegate animationShouldStart:self]) return; if (_now >= 1) _now = 0; _from = _now; _began = [NSDate timeIntervalSinceReferenceDate]; _timer = [NSTimer timerWithTimeInterval:1 / fmax(1, fmin(60, _rate > 0 ? _rate : 60)) target:self selector:@selector(_step:) userInfo:nil repeats:YES];
  [[NSRunLoop currentRunLoop] addTimer:_timer forMode:NSRunLoopCommonModes]; [[NSRunLoop currentRunLoop] addTimer:_timer forMode:NSModalPanelRunLoopMode]; if (_mode == NSAnimationBlocking) while (_timer) [[NSRunLoop currentRunLoop] runMode:NSModalPanelRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:.1]];
}
- (void)stopAnimation { if (!_timer) return; [self retain]; [_timer invalidate]; _timer = nil; if ([_delegate respondsToSelector:@selector(animationDidStop:)]) [_delegate animationDidStop:self]; [self release]; }
@end
NAMED(NSViewAnimationTargetKey, "NSViewAnimationTargetKey") NAMED(NSViewAnimationStartFrameKey, "NSViewAnimationStartFrameKey") NAMED(NSViewAnimationEndFrameKey, "NSViewAnimationEndFrameKey") NAMED(NSViewAnimationEffectKey, "NSViewAnimationEffectKey") NAMED(NSViewAnimationFadeInEffect, "NSViewAnimationFadeInEffect") NAMED(NSViewAnimationFadeOutEffect, "NSViewAnimationFadeOutEffect")
@implementation NSViewAnimation { NSArray *_what; }
- (id)initWithViewAnimations:(NSArray *)a { if ((self = [super init])) _what = [a copy]; return self; } - (void)dealloc { [_what release]; [super dealloc]; } COPY(NSArray *, viewAnimations, setViewAnimations, _what)
- (void)startAnimation {
  for (NSDictionary *d in _what) { id v = [d objectForKey:NSViewAnimationTargetKey], e = [d objectForKey:NSViewAnimationEffectKey]; NSValue *f = [d objectForKey:NSViewAnimationEndFrameKey]; BOOL in = [e isEqual:NSViewAnimationFadeInEffect], out = [e isEqual:NSViewAnimationFadeOutEffect]; if ([v isKindOfClass:[NSWindow class]]) { if (f) [v setFrame:[f rectValue] display:YES]; if (in) [v orderFront:nil]; if (out) [v orderOut:nil]; } else { if (f) [v setFrame:[f rectValue]]; if (in || out) [v setHidden:out]; } }
  [self setCurrentProgress:1]; id t = [self delegate]; if ([t respondsToSelector:@selector(animationDidEnd:)]) [t performSelector:@selector(animationDidEnd:) withObject:self afterDelay:0];
}
@end

// ---- Not there yet, or there is nothing to do
// Sounds are found but stay silent.
@implementation NSSound { NSString *_name, *_path; float _volume; }
+ (NSSound *)soundNamed:(NSString *)n { for (NSString *x in [NSArray arrayWithObjects:@"", @"aiff", @"wav", @"mp3", @"m4a", nil]) { NSString *p = [[NSBundle mainBundle] pathForResource:n ofType:[x length] ? x : nil]; if (p) { NSSound *s = [[[self alloc] initWithContentsOfFile:p byReference:YES] autorelease]; s->_name = [n copy]; return s; } } return nil; }
- (id)initWithContentsOfFile:(NSString *)p byReference:(BOOL)y { if (![[NSFileManager defaultManager] fileExistsAtPath:p]) { [self release]; return nil; } if ((self = [super init])) { _path = [p copy]; _volume = 1; } return self; } - (id)initWithContentsOfURL:(NSURL *)u byReference:(BOOL)y { return [self initWithContentsOfFile:[u path] byReference:y]; }
- (void)dealloc { [_name release]; [_path release]; [super dealloc]; } - (BOOL)play { return NO; } - (BOOL)stop { return NO; } - (NSString *)name { return _name; } VALUE(float, volume, setVolume, _volume) - (BOOL)isPlaying { return NO; }
@end
@implementation NSSharingService
+ (NSArray *)sharingServicesForItems:(NSArray *)a { return [NSArray array]; } + (NSSharingService *)sharingServiceNamed:(NSString *)n { return nil; } - (NSString *)title { return @""; } - (NSImage *)image { return nil; } - (void)performWithItems:(NSArray *)a { } - (BOOL)canPerformWithItems:(NSArray *)a { return NO; }
@end
@implementation NSSharingServicePicker { __weak id _delegate; }
- (id)initWithItems:(NSArray *)a { return [super init]; } VALUE(id, delegate, setDelegate, _delegate) - (void)showRelativeToRect:(NSRect)r ofView:(NSView *)v preferredEdge:(NSRectEdge)e { }
@end
@implementation NSHelpManager
SHARED(sharedHelpManager, NSHelpManager) - (void)openHelpAnchor:(NSString *)a inBook:(NSString *)b { } - (void)findString:(NSString *)q inBook:(NSString *)b { }
@end
// The shared colour panel and individual colour wells.
NAMED(NSColorPanelColorDidChangeNotification, "NSColorPanelColorDidChangeNotification")
static NSColorPanel *the_panel;
@interface MXEColour : NSControl
@end
@implementation NSColorWell { NSColor *_colour; BOOL _bordered; }
+ (Class)cellClass { return Nil; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _colour = [[NSColor blackColor] retain]; _bordered = YES; } return self; } - (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { NSColor *k = [c decodeObjectForKey:@"NSColor"]; [_colour release]; _colour = [k ? k : [NSColor blackColor] retain]; _bordered = YES; } return self; } - (void)dealloc { [_colour release]; [super dealloc]; }
- (NSColor *)color { return _colour; } - (void)setColor:(NSColor *)c { if (!c) return; [_colour autorelease]; _colour = [c copy]; [self _show]; } - (id)objectValue { return _colour; } - (void)setObjectValue:(id)v { if ([v isKindOfClass:[NSColor class]]) [self setColor:v]; } VALUE(BOOL, isBordered, setBordered, _bordered) - (NSInteger)colorWellStyle { return 0; } - (void)setColorWellStyle:(NSInteger)s { } - (BOOL)isActive { return NO; } - (void)activate:(BOOL)y { } - (void)deactivate { } - (void)takeColorFrom:(id)o { [self setColor:[o color]]; }
- (int)_part { return KIND_COLOR; } - (void)_show { control_set(self, SET_STATE, argb(_colour)); } - (NSSize)intrinsicContentSize { return NSMakeSize(44, 28); }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] != ACTION_CHANGE) return; uint32_t c = (uint32_t)e->v[1]; [_colour autorelease]; _colour = [[NSColor colorWithSRGBRed:(c >> 16 & 255) / 255. green:(c >> 8 & 255) / 255. blue:(c & 255) / 255. alpha:1] retain]; [self _store]; [self sendAction:_action to:_target]; }
@end
@interface NSColorPanel (MXESelection)
- (void)_took:(NSColor *)color;
@end

// Keep the full desktop picker below a grid of immediately selectable colours.
enum { Columns = 12, Rows = 6, Step = 24 };
static NSColor *swatch(int x, int y) {
    if (y == Rows - 1) return [NSColor colorWithCalibratedWhite:x / (Columns - 1.) alpha:1];
    CGFloat saturation[] = {1, 1, 1, .65, .35};
    CGFloat brightness[] = {1, .72, .45, 1, 1};
    return [NSColor colorWithCalibratedHue:(CGFloat)x / Columns saturation:saturation[y]
                               brightness:brightness[y] alpha:1];
}

@interface MXESwatches : NSView
@end
@implementation MXESwatches
- (void)drawRect:(NSRect)dirty {
    for (int y = 0; y < Rows; ++y) {
        for (int x = 0; x < Columns; ++x) {
            NSRect tile = NSMakeRect(x * Step, y * Step, Step, Step);
            if (!NSIntersectsRect(tile, dirty)) continue;
            [swatch(x, y) setFill];
            NSRectFill(NSInsetRect(tile, 1, 1));
        }
    }
}
- (void)mouseDown:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    if (!(p.x >= 0 && p.x < Columns * Step && p.y >= 0 && p.y < Rows * Step)) return;
    NSColor *color = swatch((int)(p.x / Step), (int)(p.y / Step));
    if (the_panel.showsAlpha) color = [color colorWithAlphaComponent:the_panel.color.alphaComponent];
    [the_panel _took:color];
}
@end

@implementation MXEColour
- (int)_part { return KIND_COLOR; } - (void)_show { control_set(self, SET_STATE, argb([the_panel color])); }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] != ACTION_CHANGE) return; uint32_t c = (uint32_t)e->v[1]; [the_panel _took:[NSColor colorWithSRGBRed:(c >> 16 & 255) / 255. green:(c >> 8 & 255) / 255. blue:(c & 255) / 255. alpha:1]]; }
@end
@implementation NSColorPanel { NSColor *_colour; id _to; SEL _do; BOOL _alphaToo, _always; MXEColour *_well; }
+ (NSColorPanel *)sharedColorPanel {
    if (!the_panel) {
        // Toolkits may wrap the content view and reserve the bottom for buttons.
        the_panel = [[self alloc] initWithContentRect:NSMakeRect(200, 300, 320, 256)
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:YES];
        [the_panel setReleasedWhenClosed:NO];
        [the_panel setTitle:@"Colors"];
        the_panel->_colour = [[NSColor whiteColor] retain];
        MXESwatches *grid = [[[MXESwatches alloc] initWithFrame:NSMakeRect(16, 96, Columns * Step, Rows * Step)] autorelease];
        the_panel->_well = [[MXEColour alloc] initWithFrame:NSMakeRect(16, 52, Columns * Step, 32)];
        for (NSView *view in @[grid, the_panel->_well]) {
            view.autoresizingMask = NSViewMinYMargin | NSViewMinXMargin | NSViewMaxXMargin;
            [the_panel.contentView addSubview:view];
        }
    }
    return the_panel;
}
- (void)dealloc { [_well release]; [_colour release]; [super dealloc]; }
+ (BOOL)sharedColorPanelExists { return the_panel != nil; }
- (NSColor *)color { return _colour; } - (void)setColor:(NSColor *)c { if (!c) return; [_colour autorelease]; _colour = [c copy]; [_well _show]; } VALUE(BOOL, showsAlpha, setShowsAlpha, _alphaToo) - (BOOL)continuous { return _always; } - (void)setContinuous:(BOOL)y { _always = y; } - (void)setTarget:(id)t { _to = t; } - (void)setAction:(SEL)a { _do = a; }
- (void)_took:(NSColor *)c { [self setColor:c]; if (_do) [NSApp sendAction:_do to:_to from:self]; else [NSApp sendAction:@selector(changeColor:) to:nil from:self]; [[NSNotificationCenter defaultCenter] postNotificationName:NSColorPanelColorDidChangeNotification object:self]; }
@end
@implementation NSLevelIndicatorCell { NSLevelIndicatorStyle _style; double _least, _most, _warn, _bad; NSInteger _ticks; }
- (id)initWithLevelIndicatorStyle:(NSLevelIndicatorStyle)s { if ((self = [super init])) { _style = s; _most = 5; } return self; } - (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _least = [c decodeDoubleForKey:@"NSMinValue"]; _most = [c containsValueForKey:@"NSMaxValue"] ? [c decodeDoubleForKey:@"NSMaxValue"] : 5; } return self; }
VALUE(NSLevelIndicatorStyle, levelIndicatorStyle, setLevelIndicatorStyle, _style) VALUE(double, minValue, setMinValue, _least) VALUE(double, maxValue, setMaxValue, _most) VALUE(double, warningValue, setWarningValue, _warn) VALUE(double, criticalValue, setCriticalValue, _bad) VALUE(NSInteger, numberOfTickMarks, setNumberOfTickMarks, _ticks)
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v { r = NSInsetRect(r, 1, fmax(1, r.size.height / 2 - 4)); double k = _most > _least ? fmax(0, fmin(1, ([[self objectValue] doubleValue] - _least) / (_most - _least))) : 0; [[NSColor separatorColor] set]; [[NSBezierPath bezierPathWithRoundedRect:r xRadius:3 yRadius:3] fill]; r.size.width *= k; [[NSColor controlAccentColor] set]; if (r.size.width >= 1) [[NSBezierPath bezierPathWithRoundedRect:r xRadius:fmin(3, r.size.width / 2) yRadius:3] fill]; }
@end
// Rules are not shown by an editor yet; the classes of a program can build on it.
@implementation NSPredicateEditorRowTemplate { NSArray *_left, *_right, *_ways; NSUInteger _modifier, _options; NSPredicate *_now; }
- (id)initWithCompoundTypes:(NSArray *)a { return [self initWithLeftExpressions:nil rightExpressions:nil modifier:0 operators:a options:0]; } - (id)initWithLeftExpressions:(NSArray *)a rightExpressions:(NSArray *)b modifier:(NSUInteger)m operators:(NSArray *)o options:(NSUInteger)p { if ((self = [super init])) { _left = [a copy]; _right = [b copy]; _ways = [o copy]; _modifier = m; _options = p; } return self; }
- (id)initWithCoder:(NSCoder *)c { return [super init]; } - (id)copyWithZone:(NSZone *)z { return [[[self class] alloc] initWithLeftExpressions:_left rightExpressions:_right modifier:_modifier operators:_ways options:_options]; } - (void)dealloc { [_left release]; [_right release]; [_ways release]; [_now release]; [super dealloc]; }
- (NSArray *)templateViews { return [NSArray array]; } - (double)matchForPredicate:(NSPredicate *)p { return 0; } - (void)setPredicate:(NSPredicate *)p { [p retain]; [_now release]; _now = p; } - (NSPredicate *)predicateWithSubpredicates:(NSArray *)a { return _now; }
@end

// Date and time, in the control of the desktop. Its value holds minutes to years in one number.
@implementation NSDatePickerCell { @public NSDate *_least, *_most; NSUInteger _parts; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _parts = (NSUInteger)[c decodeIntegerForKey:@"NSDatePickerElements"]; _least = [[c decodeObjectForKey:@"NSMinDate"] retain]; _most = [[c decodeObjectForKey:@"NSMaxDate"] retain]; } return self; } - (void)dealloc { [_least release]; [_most release]; [super dealloc]; }
@end
@implementation NSDatePicker { NSDate *_date, *_least, *_most; NSCalendar *_calendar; NSTimeZone *_zone; NSUInteger _parts, _style, _mode; __weak id _delegate; }
+ (Class)cellClass { return [NSDatePickerCell class]; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _date = [[NSDate date] retain]; _parts = NSDatePickerElementFlagYearMonthDay | NSDatePickerElementFlagHourMinute; } return self; } - (void)dealloc { [_date release]; [_least release]; [_most release]; [_calendar release]; [_zone release]; [super dealloc]; }
- (void)_adopt:(NSCell *)c { [super _adopt:c]; if (![c isKindOfClass:[NSDatePickerCell class]]) return; NSDatePickerCell *d = (NSDatePickerCell *)c; if (d->_parts) _parts = d->_parts; [self setMinDate:d->_least]; [self setMaxDate:d->_most]; id v = [c objectValue]; if ([v isKindOfClass:[NSDate class]]) [self setDateValue:v]; }
- (NSCalendar *)_gregorian { NSCalendar *g = [[[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian] autorelease]; if (_zone) [g setTimeZone:_zone]; return g; }
- (NSDate *)dateValue { return _date; } - (void)setDateValue:(NSDate *)d { if (!d) return; if (_least && [d compare:_least] == NSOrderedAscending) d = _least; if (_most && [d compare:_most] == NSOrderedDescending) d = _most; [_date autorelease]; _date = [d copy]; [self _show]; } - (id)objectValue { return _date; } - (void)setObjectValue:(id)v { if ([v isKindOfClass:[NSDate class]]) [self setDateValue:v]; }
- (NSDate *)minDate { return _least; } - (void)setMinDate:(NSDate *)d { [_least autorelease]; _least = [d copy]; } - (NSDate *)maxDate { return _most; } - (void)setMaxDate:(NSDate *)d { [_most autorelease]; _most = [d copy]; } - (NSCalendar *)calendar { return _calendar; } - (void)setCalendar:(NSCalendar *)c { [_calendar autorelease]; _calendar = [c copy]; } - (NSTimeZone *)timeZone { return _zone; } - (void)setTimeZone:(NSTimeZone *)z { [_zone autorelease]; _zone = [z copy]; [self _show]; }
- (NSUInteger)datePickerElements { return _parts; } - (void)setDatePickerElements:(NSUInteger)p { _parts = p; control_text(self, TEXT_TEXT, [self _startText]); } VALUE(NSUInteger, datePickerStyle, setDatePickerStyle, _style) VALUE(NSUInteger, datePickerMode, setDatePickerMode, _mode) VALUE(id, delegate, setDelegate, _delegate)
- (int)_part { return KIND_DATE; } - (NSString *)_startText { return !(_parts & 0xc0) ? @"time" : !(_parts & 0x0c) ? @"date" : @"datetime"; } - (NSSize)intrinsicContentSize { return NSMakeSize([[self _startText] isEqual:@"datetime"] ? 190 : 130, 30); }
- (void)_show { NSDateComponents *c = [[self _gregorian] components:NSCalendarUnitYear | NSCalendarUnitMonth | NSCalendarUnitDay | NSCalendarUnitHour | NSCalendarUnitMinute fromDate:_date]; control_set(self, SET_STATE, (uint32_t)([c minute] | [c hour] << 6 | [c day] << 11 | [c month] << 16 | ([c year] & 0xfff) << 20)); }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] != ACTION_CHANGE) return; uint32_t v = (uint32_t)e->v[1]; NSDateComponents *c = [[[NSDateComponents alloc] init] autorelease]; [c setMinute:v & 63]; [c setHour:v >> 6 & 31]; [c setDay:v >> 11 & 31]; [c setMonth:v >> 16 & 15]; [c setYear:v >> 20]; NSDate *d = [[self _gregorian] dateFromComponents:c]; if (!d) return; [self setDateValue:d]; [self _store]; [self sendAction:_action to:_target]; }
@end
BOOL NSPerformService(NSString *name, NSPasteboard *p) { return NO; } // no program offers services
