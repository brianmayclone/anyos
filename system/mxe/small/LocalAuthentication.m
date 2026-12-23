// Fingerprints and the like: nothing of this kind is set up.
#import <Foundation/Foundation.h>
NSString *const LAErrorDomain = @"com.apple.LocalAuthentication";
@interface LAContext : NSObject
@property (copy) NSString *localizedReason, *localizedFallbackTitle, *localizedCancelTitle; @property NSTimeInterval touchIDAuthenticationAllowableReuseDuration; @property BOOL interactionNotAllowed;
@end
@implementation LAContext
static NSError *none(void) { return [NSError errorWithDomain:LAErrorDomain code:-6 userInfo:[NSDictionary dictionaryWithObject:@"Biometry is not available." forKey:NSLocalizedDescriptionKey]]; }
- (BOOL)canEvaluatePolicy:(NSInteger)p error:(NSError **)e { if (e) *e = none(); return NO; } - (void)evaluatePolicy:(NSInteger)p localizedReason:(NSString *)r reply:(void (^)(BOOL, NSError *))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ b(NO, none()); }); } - (NSInteger)biometryType { return 0; } - (NSData *)evaluatedPolicyDomainState { return nil; } - (void)invalidate { }
- (void)dealloc { [_localizedReason release]; [_localizedFallbackTitle release]; [_localizedCancelTitle release]; [super dealloc]; }
@end
