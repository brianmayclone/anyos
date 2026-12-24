// Ports of distributed objects over the network. They are not offered: programs
// get none and use the names of NSMachBootstrapServer on this computer.
#import <Foundation/Foundation.h>
@interface NSSocketPort : NSPort
@end
@implementation NSSocketPort
- (id)init { return [self initWithTCPPort:0]; }
- (id)initWithTCPPort:(unsigned short)p {
  [self release];
  return nil;
}
- (id)initRemoteWithTCPPort:(unsigned short)p host:(NSString *)h { return [self initWithTCPPort:p]; }
- (id)initWithProtocolFamily:(int)f socketType:(int)t protocol:(int)p address:(NSData *)a { return [self initWithTCPPort:0]; }
- (id)initRemoteWithProtocolFamily:(int)f socketType:(int)t protocol:(int)p address:(NSData *)a { return [self initWithTCPPort:0]; }
@end
@interface NSSocketPortNameServer : NSObject
@end
@implementation NSSocketPortNameServer
+ (id)sharedInstance {
  static id only;
  static dispatch_once_t once;
  dispatch_once(&once, ^{ only = [[self alloc] init]; });
  return only;
}
- (NSPort *)portForName:(NSString *)n { return nil; }
- (NSPort *)portForName:(NSString *)n host:(NSString *)h { return nil; }
- (BOOL)registerPort:(NSPort *)p name:(NSString *)n { return NO; }
- (BOOL)removePortForName:(NSString *)n { return NO; }
@end
