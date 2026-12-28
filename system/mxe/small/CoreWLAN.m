// The wireless networks belong to the desktop. Programs learn that there is no such interface.
#import <Foundation/Foundation.h>
@interface CWInterface : NSObject
@end
@implementation CWInterface
+ (id)interface { return nil; } + (id)interfaceWithName:(NSString *)n { return nil; } + (NSSet *)interfaceNames { return [NSSet set]; }
- (NSString *)ssid { return nil; } - (NSString *)bssid { return nil; } - (NSString *)interfaceName { return nil; } - (BOOL)powerOn { return NO; }
@end
@interface CWWiFiClient : NSObject
@end
@implementation CWWiFiClient
+ (CWWiFiClient *)sharedWiFiClient { static CWWiFiClient *c; static dispatch_once_t once; dispatch_once(&once, ^{ c = [[CWWiFiClient alloc] init]; }); return c; }
- (id)interface { return nil; } - (id)interfaceWithName:(NSString *)n { return nil; } - (NSArray *)interfaces { return @[]; }
@end
OSStatus CWKeychainFindWiFiPassword(int domain, NSData *ssid, NSString **password) { if (password) *password = nil; return -25300; }
