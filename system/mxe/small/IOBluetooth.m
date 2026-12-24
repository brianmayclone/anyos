// Programs see no Bluetooth devices.
#import <Foundation/Foundation.h>
@interface IOBluetoothDevice : NSObject
@end
@implementation IOBluetoothDevice
+ (NSArray *)pairedDevices { return @[]; }
+ (NSArray *)recentDevices:(unsigned long)n { return @[]; }
+ (id)deviceWithAddressString:(NSString *)a { return nil; }
+ (id)registerForConnectNotifications:(id)o selector:(SEL)s { return nil; }
@end
