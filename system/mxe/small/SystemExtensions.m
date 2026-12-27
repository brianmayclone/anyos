// Extensions of macOS, such as drivers and cameras of a program. anyOS has no place for them: each request fails and says so.
#import <Foundation/Foundation.h>
NSString *const OSSystemExtensionErrorDomain = @"OSSystemExtensionErrorDomain";
NSString *const NSSystemExtensionUsageDescriptionKey = @"NSSystemExtensionUsageDescription", *const OSBundleUsageDescriptionKey = @"OSBundleUsageDescription";
@interface NSObject (Extensions)
- (void)request:(id)r didFailWithError:(NSError *)e;
@end
@interface OSSystemExtensionRequest : NSObject { @public NSString *_name; dispatch_queue_t _queue; id _delegate; }
@end
@implementation OSSystemExtensionRequest
+ (id)_requestFor:(NSString *)n queue:(dispatch_queue_t)q { OSSystemExtensionRequest *r = [[[self alloc] init] autorelease]; r->_name = [n copy]; r->_queue = q ? q : dispatch_get_main_queue(); dispatch_retain(r->_queue); return r; }
+ (id)activationRequestForExtension:(NSString *)n queue:(dispatch_queue_t)q { return [self _requestFor:n queue:q]; }
+ (id)deactivationRequestForExtension:(NSString *)n queue:(dispatch_queue_t)q { return [self _requestFor:n queue:q]; }
+ (id)propertiesRequestForExtension:(NSString *)n queue:(dispatch_queue_t)q { return [self _requestFor:n queue:q]; }
- (void)dealloc { [_name release]; if (_queue) dispatch_release(_queue); [super dealloc]; }
- (NSString *)identifier { return _name; } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; }
@end
@interface OSSystemExtensionManager : NSObject
@end
@implementation OSSystemExtensionManager
+ (id)sharedManager { static id m; static dispatch_once_t once; dispatch_once(&once, ^{ m = [[self alloc] init]; }); return m; }
- (void)submitRequest:(OSSystemExtensionRequest *)r {
  if (r) dispatch_async(r->_queue, ^{ NSError *e = [NSError errorWithDomain:OSSystemExtensionErrorDomain code:1 userInfo:@{NSLocalizedDescriptionKey: @"anyOS cannot install extensions of macOS."}]; if ([r->_delegate respondsToSelector:@selector(request:didFailWithError:)]) [r->_delegate request:r didFailWithError:e]; });
}
@end
