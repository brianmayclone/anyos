// Programs cannot add services or start with the desktop yet. They are told so.
#import <Foundation/Foundation.h>
NSString *const SMAppServiceErrorDomain = @"SMAppServiceErrorDomain"; const CFStringRef kSMErrorDomainLaunchd = CFSTR("kSMErrorDomainLaunchd"), kSMDomainUserLaunchd = CFSTR("kSMDomainUserLaunchd"), kSMDomainSystemLaunchd = CFSTR("kSMDomainSystemLaunchd");
@interface SMAppService : NSObject
@end
@implementation SMAppService
+ (id)mainAppService { static id s; if (!s) s = [[self alloc] init]; return s; } + (id)loginItemServiceWithIdentifier:(NSString *)n { return [[[self alloc] init] autorelease]; } + (id)agentServiceWithPlistName:(NSString *)n { return [[[self alloc] init] autorelease]; } + (id)daemonServiceWithPlistName:(NSString *)n { return [[[self alloc] init] autorelease]; }
- (NSInteger)status { return 0; } // not registered
- (BOOL)registerAndReturnError:(NSError **)e { if (e) *e = [NSError errorWithDomain:SMAppServiceErrorDomain code:1 userInfo:nil]; return NO; } - (BOOL)unregisterAndReturnError:(NSError **)e { return YES; } - (void)unregisterWithCompletionHandler:(void (^)(NSError *))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_main_queue(), ^{ if (b) b(nil); }); } + (void)openSystemSettingsLoginItems { }
@end
Boolean SMLoginItemSetEnabled(CFStringRef n, Boolean y) { return !y; } CFDictionaryRef SMJobCopyDictionary(CFStringRef d, CFStringRef n) { return NULL; } CFArrayRef SMCopyAllJobDictionaries(CFStringRef d) { return NULL; }
Boolean SMJobBless(CFStringRef d, CFStringRef n, void *a, CFErrorRef *e) { if (e) *e = CFErrorCreate(NULL, kSMErrorDomainLaunchd, 4, NULL); return false; }
