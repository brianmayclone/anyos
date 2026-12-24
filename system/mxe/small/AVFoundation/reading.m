// Films from files. There is no reader yet: an asset has no tracks, and what
// would read or show them says that it failed.
#import <Foundation/Foundation.h>
extern NSString *const AVFoundationErrorDomain;
enum { FAILED = 3, NOT_RECOGNIZED = -11828 };
static NSError *unknown(void) { return [NSError errorWithDomain:@"AVFoundationErrorDomain" code:NOT_RECOGNIZED userInfo:nil]; }
@interface AVURLAsset : NSObject { NSURL *_url; }
@end
@implementation AVURLAsset
+ (id)URLAssetWithURL:(NSURL *)u options:(NSDictionary *)o { return [[[self alloc] initWithURL:u options:o] autorelease]; }
+ (id)assetWithURL:(NSURL *)u { return [self URLAssetWithURL:u options:nil]; }
+ (BOOL)isPlayableExtendedMIMEType:(NSString *)t { return NO; }
+ (NSArray *)audiovisualTypes { return @[]; }
+ (NSArray *)audiovisualMIMETypes { return @[]; }
- (id)initWithURL:(NSURL *)u options:(NSDictionary *)o { if ((self = [super init])) _url = [u copy]; return self; }
- (NSURL *)URL { return _url; }
- (NSArray *)tracks { return @[]; }
- (NSArray *)tracksWithMediaType:(NSString *)t { return @[]; }
- (BOOL)isPlayable { return NO; }
- (BOOL)isReadable { return NO; }
- (NSInteger)statusOfValueForKey:(NSString *)k error:(NSError **)e { if (e) *e = unknown(); return FAILED; }
- (void)loadValuesAsynchronouslyForKeys:(NSArray *)k completionHandler:(void (^)(void))done { if (done) { done = [done copy]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ done(); [done release]; }); } }
- (void)dealloc { [_url release]; [super dealloc]; }
@end
@interface AVAssetReader : NSObject
@end
@implementation AVAssetReader
+ (id)assetReaderWithAsset:(id)a error:(NSError **)e { if (e) *e = unknown(); return nil; }
- (id)initWithAsset:(id)a error:(NSError **)e { if (e) *e = unknown(); [self release]; return nil; }
@end
@interface AVAssetReaderTrackOutput : NSObject
@end
@implementation AVAssetReaderTrackOutput
+ (id)assetReaderTrackOutputWithTrack:(id)t outputSettings:(NSDictionary *)s { return nil; }
@end
@interface AVCaptureDeviceDiscoverySession : NSObject { NSArray *_devices; }
@end
@interface NSObject (MXECapture)
+ (NSArray *)devicesWithMediaType:(NSString *)t;
@end
@implementation AVCaptureDeviceDiscoverySession
+ (id)discoverySessionWithDeviceTypes:(NSArray *)kinds mediaType:(NSString *)t position:(NSInteger)p {
  AVCaptureDeviceDiscoverySession *s = [[[self alloc] init] autorelease]; s->_devices = [(t ? [NSClassFromString(@"AVCaptureDevice") devicesWithMediaType:t] : @[]) copy]; return s;
}
- (NSArray *)devices { return _devices; }
- (void)dealloc { [_devices release]; [super dealloc]; }
@end
