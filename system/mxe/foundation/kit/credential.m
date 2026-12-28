// Names and passwords that a program gives for a server.
#import <Foundation/Foundation.h>
@interface NSURLCredential : NSObject <NSCopying> { NSString *_user, *_password; NSUInteger _persistence; id _trust; } @end
@implementation NSURLCredential
+ (NSURLCredential *)credentialWithUser:(NSString *)u password:(NSString *)p persistence:(NSUInteger)k { return [[[self alloc] initWithUser:u password:p persistence:k] autorelease]; }
+ (NSURLCredential *)credentialForTrust:(CFTypeRef)t { return [[[self alloc] initWithTrust:t] autorelease]; }
- (id)initWithUser:(NSString *)u password:(NSString *)p persistence:(NSUInteger)k { if ((self = [super init])) { _user = [u copy]; _password = [p copy]; _persistence = k; } return self; }
- (id)initWithTrust:(CFTypeRef)t { if ((self = [super init])) { _trust = [(id)t retain]; _persistence = 1; } return self; }
- (void)dealloc { [_user release]; [_password release]; [_trust release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSString *)user { return _user; } - (NSString *)password { return _password; } - (BOOL)hasPassword { return _password != nil; } - (NSUInteger)persistence { return _persistence; } - (CFTypeRef)identity { return NULL; } - (NSArray *)certificates { return @[]; }
@end
