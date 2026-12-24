// Programs that answer addresses of their own kind. Classes can be registered
// and asked; sessions do not consult them yet.
#import "../private.h"
#import <Foundation/NSURLProtocol.h>

static NSMutableArray *classes(void) {
    static NSMutableArray *a;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ a = [[NSMutableArray alloc] init]; });
    return a;
}
static char properties;

@implementation NSURLProtocol
+ (BOOL)registerClass:(Class)c {
    if (![c isSubclassOfClass:[NSURLProtocol class]]) return NO;
    @synchronized(classes()) { [classes() addObject:c]; }
    return YES;
}
+ (void)unregisterClass:(Class)c { @synchronized(classes()) { [classes() removeObjectIdenticalTo:c]; } }
+ (BOOL)canInitWithRequest:(NSURLRequest *)r { _MXEAbstract(self, _cmd); }
+ (NSURLRequest *)canonicalRequestForRequest:(NSURLRequest *)r { _MXEAbstract(self, _cmd); }
+ (BOOL)requestIsCacheEquivalent:(NSURLRequest *)a toRequest:(NSURLRequest *)b { return [[self canonicalRequestForRequest:a] isEqual:[self canonicalRequestForRequest:b]]; }
+ (id)propertyForKey:(NSString *)k inRequest:(NSURLRequest *)r { return [objc_getAssociatedObject(r, &properties) objectForKey:k]; }
+ (void)setProperty:(id)v forKey:(NSString *)k inRequest:(NSMutableURLRequest *)r {
    NSMutableDictionary *d = objc_getAssociatedObject(r, &properties);
    if (!d) objc_setAssociatedObject(r, &properties, d = [NSMutableDictionary dictionary], OBJC_ASSOCIATION_RETAIN);
    [d setObject:v forKey:k];
}
+ (void)removePropertyForKey:(NSString *)k inRequest:(NSMutableURLRequest *)r { [objc_getAssociatedObject(r, &properties) removeObjectForKey:k]; }
- (id)initWithRequest:(NSURLRequest *)r cachedResponse:(NSCachedURLResponse *)c client:(id<NSURLProtocolClient>)l {
    if ((self = [super init])) { _request = [r copy]; _cached = [(id)c retain]; _client = [l retain]; }
    return self;
}
- (void)dealloc { [_request release]; [(id)_cached release]; [_client release]; [super dealloc]; }
- (NSURLRequest *)request { return _request; }
- (NSCachedURLResponse *)cachedResponse { return _cached; }
- (id<NSURLProtocolClient>)client { return _client; }
- (void)startLoading { _MXEAbstract(self, _cmd); }
- (void)stopLoading { _MXEAbstract(self, _cmd); }
@end
