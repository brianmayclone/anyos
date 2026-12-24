// Pictures of the screen for programs. anyOS does not hand them out through
// this interface yet: programs hear that the user has declined.
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
#define NAMED(k) NSString *const k = @#k;
NAMED(SCStreamErrorDomain) NAMED(SCStreamFrameInfoStatus) NAMED(SCStreamFrameInfoDisplayTime) NAMED(SCStreamFrameInfoScaleFactor) NAMED(SCStreamFrameInfoContentScale)
NAMED(SCStreamFrameInfoContentRect) NAMED(SCStreamFrameInfoBoundingRect) NAMED(SCStreamFrameInfoDirtyRects) NAMED(SCStreamFrameInfoScreenRect) NAMED(SCStreamFrameInfoPresenterOverlayContentRect)
enum { DECLINED = -3801 };
static NSError *declined(void) { return [NSError errorWithDomain:SCStreamErrorDomain code:DECLINED userInfo:@{NSLocalizedDescriptionKey: @"The screen cannot be recorded."}]; }
static void answer(void (^done)(id, NSError *)) {
  if (!done) return;
  done = [done copy];
  dispatch_async(dispatch_get_global_queue(0, 0), ^{ done(nil, declined()); [done release]; });
}

@interface SCShareableContent : NSObject
@end
@implementation SCShareableContent
+ (void)getShareableContentWithCompletionHandler:(void (^)(id, NSError *))done { answer(done); }
+ (void)getShareableContentExcludingDesktopWindows:(BOOL)d onScreenWindowsOnly:(BOOL)o completionHandler:(void (^)(id, NSError *))done { answer(done); }
+ (void)getCurrentProcessShareableContentWithCompletionHandler:(void (^)(id, NSError *))done { answer(done); }
@end

@interface SCContentFilter : NSObject
@end
@implementation SCContentFilter
- (id)initWithDesktopIndependentWindow:(id)w { return [self init]; }
- (id)initWithDisplay:(id)d excludingWindows:(NSArray *)w { return [self init]; }
- (id)initWithDisplay:(id)d excludingApplications:(NSArray *)a exceptingWindows:(NSArray *)w { return [self init]; }
- (CGRect)contentRect { return CGRectZero; }
- (float)pointPixelScale { return 1; }
@end

@interface SCStreamConfiguration : NSObject
@property size_t width, height;
@property BOOL scalesToFit, showsCursor, capturesAudio, preservesAspectRatio, ignoreShadowsDisplay, ignoreShadowsSingleWindow;
@property CGRect sourceRect, destinationRect;
@property OSType pixelFormat;
@property NSInteger queueDepth, sampleRate, channelCount, captureResolution;
@property (assign) CFStringRef colorSpaceName;
@end
@implementation SCStreamConfiguration
@synthesize width = _width, height = _height, scalesToFit = _scalesToFit, showsCursor = _showsCursor, capturesAudio = _capturesAudio, preservesAspectRatio = _preservesAspectRatio, ignoreShadowsDisplay = _ignoreShadowsDisplay,
    ignoreShadowsSingleWindow = _ignoreShadowsSingleWindow, sourceRect = _sourceRect, destinationRect = _destinationRect, pixelFormat = _pixelFormat, queueDepth = _queueDepth, sampleRate = _sampleRate,
    channelCount = _channelCount, captureResolution = _captureResolution, colorSpaceName = _colorSpaceName;
- (id)init { if ((self = [super init])) { _width = 1920; _height = 1080; _showsCursor = _preservesAspectRatio = YES; _pixelFormat = 'BGRA'; _queueDepth = 8; _sampleRate = 48000; _channelCount = 2; } return self; }
@end

@interface SCStream : NSObject
@end
@implementation SCStream
- (id)initWithFilter:(id)f configuration:(id)c delegate:(id)d { return [self init]; }
- (BOOL)addStreamOutput:(id)o type:(NSInteger)t sampleHandlerQueue:(dispatch_queue_t)q error:(NSError **)e { return YES; }
- (BOOL)removeStreamOutput:(id)o type:(NSInteger)t error:(NSError **)e { return YES; }
- (void)failTo:(void (^)(NSError *))done { answer(done ? ^(id nothing, NSError *e) { done(e); } : nil); }
- (void)startCaptureWithCompletionHandler:(void (^)(NSError *))done { [self failTo:done]; }
- (void)stopCaptureWithCompletionHandler:(void (^)(NSError *))done { [self failTo:done]; }
- (void)updateConfiguration:(id)c completionHandler:(void (^)(NSError *))done { [self failTo:done]; }
- (void)updateContentFilter:(id)f completionHandler:(void (^)(NSError *))done { [self failTo:done]; }
@end

@interface NSObject (MXEPickerObserver)
- (void)contentSharingPickerStartDidFailWithError:(NSError *)e;
@end
@interface SCContentSharingPicker : NSObject { NSMutableArray *_observers; }
@property (getter=isActive) BOOL active;
@property (retain) id defaultConfiguration;
@property (retain) NSNumber *maximumStreamCount;
@end
@implementation SCContentSharingPicker
@synthesize active = _active, defaultConfiguration = _defaultConfiguration, maximumStreamCount = _maximumStreamCount;
+ (id)sharedPicker { static id p; static dispatch_once_t once; dispatch_once(&once, ^{ p = [[self alloc] init]; }); return p; }
- (id)init { if ((self = [super init])) _observers = [[NSMutableArray alloc] init]; return self; }
- (void)addObserver:(id)o { if (o) [_observers addObject:o]; }
- (void)removeObserver:(id)o { [_observers removeObjectIdenticalTo:o]; }
- (void)setConfiguration:(id)c forStream:(id)s {}
- (void)present { for (id o in [[_observers copy] autorelease]) if ([o respondsToSelector:@selector(contentSharingPickerStartDidFailWithError:)]) [o performSelector:@selector(contentSharingPickerStartDidFailWithError:) withObject:declined() afterDelay:0]; }
- (void)presentPickerUsingContentStyle:(NSInteger)s { [self present]; }
@end
