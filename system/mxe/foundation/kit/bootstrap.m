// Ports by name, and messages to them. Other programs offer none, so nobody is found.
#import <Foundation/Foundation.h>
@interface NSPortNameServer : NSObject
@end
@implementation NSPortNameServer
+ (id)systemDefaultPortNameServer { static id s; static dispatch_once_t once; dispatch_once(&once, ^{ s = [[NSClassFromString(@"NSMachBootstrapServer") alloc] init]; }); return s; }
- (NSPort *)portForName:(NSString *)n { return nil; }
- (NSPort *)portForName:(NSString *)n host:(NSString *)h { return nil; }
- (BOOL)registerPort:(NSPort *)p name:(NSString *)n { return NO; }
@end
@interface NSMachBootstrapServer : NSPortNameServer
@end
@implementation NSMachBootstrapServer
+ (id)sharedInstance { return [self systemDefaultPortNameServer]; }
- (NSPort *)servicePortWithName:(NSString *)n { return nil; }
@end
@interface NSPortMessage : NSObject { NSPort *_to, *_from; NSArray *_parts; uint32_t _number; }
@end
@implementation NSPortMessage
- (id)initWithSendPort:(NSPort *)to receivePort:(NSPort *)from components:(NSArray *)parts { if ((self = [super init])) { _to = [to retain]; _from = [from retain]; _parts = [parts copy]; } return self; }
- (void)dealloc { [_to release]; [_from release]; [_parts release]; [super dealloc]; }
- (NSPort *)sendPort { return _to; } - (NSPort *)receivePort { return _from; } - (NSArray *)components { return _parts; }
- (uint32_t)msgid { return _number; } - (void)setMsgid:(uint32_t)n { _number = n; }
- (BOOL)sendBeforeDate:(NSDate *)d { return NO; }
@end
