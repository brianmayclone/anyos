// Files that a program shows in the Finder without having them. There is no such
// service in anyOS, so programs find it empty and cannot add to it.
#import <Foundation/Foundation.h>
NSString *const NSFileProviderErrorDomain = @"NSFileProviderErrorDomain", *const NSFileProviderRootContainerItemIdentifier = @"NSFileProviderRootContainerItemIdentifier", *const NSFileProviderWorkingSetContainerItemIdentifier = @"NSFileProviderWorkingSetContainerItemIdentifier", *const NSFileProviderTrashContainerItemIdentifier = @"NSFileProviderTrashContainerItemIdentifier";
static NSError *none(void) { return [NSError errorWithDomain:NSFileProviderErrorDomain code:-2001 userInfo:nil]; } // the provider was not found
@interface NSFileProviderDomain : NSObject { NSString *_name, *_shown; }
@end
@implementation NSFileProviderDomain
- (id)initWithIdentifier:(NSString *)n displayName:(NSString *)s { if ((self = [super init])) { _name = [n copy]; _shown = [s copy]; } return self; } - (void)dealloc { [_name release]; [_shown release]; [super dealloc]; } - (NSString *)identifier { return _name; } - (NSString *)displayName { return _shown; }
@end
@interface NSFileProviderManager : NSObject
@end
@implementation NSFileProviderManager
+ (id)defaultManager { return nil; } + (id)managerForDomain:(id)d { return nil; }
+ (void)_say:(void (^)(NSError *))b { b = [[b copy] autorelease]; if (b) dispatch_async(dispatch_get_main_queue(), ^{ b(none()); }); }
+ (void)addDomain:(id)d completionHandler:(void (^)(NSError *))b { [self _say:b]; } + (void)removeDomain:(id)d completionHandler:(void (^)(NSError *))b { [self _say:b]; } + (void)removeAllDomainsWithCompletionHandler:(void (^)(NSError *))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_main_queue(), ^{ if (b) b(nil); }); }
+ (void)removeDomain:(id)d mode:(NSInteger)m completionHandler:(void (^)(NSURL *, NSError *))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_main_queue(), ^{ if (b) b(nil, none()); }); } + (void)getDomainsWithCompletionHandler:(void (^)(NSArray *, NSError *))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_main_queue(), ^{ if (b) b([NSArray array], nil); }); }
@end
