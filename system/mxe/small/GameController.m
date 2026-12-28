// Controllers for games. Programs learn that none is connected.
#import <Foundation/Foundation.h>
#define NAME(k) NSString *const k = @#k;
NAME(GCControllerDidConnectNotification) NAME(GCControllerDidDisconnectNotification) NAME(GCHapticsLocalityHandles) NAME(GCHapticsLocalityLeftHandle) NAME(GCHapticsLocalityLeftTrigger) NAME(GCHapticsLocalityRightHandle) NAME(GCHapticsLocalityRightTrigger) NAME(GCHapticsLocalityTriggers) NAME(GCInputButtonA) NAME(GCInputButtonB) NAME(GCInputButtonHome) NAME(GCInputButtonMenu) NAME(GCInputButtonOptions) NAME(GCInputButtonX) NAME(GCInputButtonY) NAME(GCInputDirectionPad) NAME(GCInputDualShockTouchpadButton) NAME(GCInputDualShockTouchpadOne) NAME(GCInputDualShockTouchpadTwo) NAME(GCInputLeftShoulder) NAME(GCInputLeftThumbstick) NAME(GCInputLeftThumbstickButton) NAME(GCInputLeftTrigger) NAME(GCInputRightShoulder) NAME(GCInputRightThumbstick) NAME(GCInputRightThumbstickButton) NAME(GCInputRightTrigger) NAME(GCInputXboxPaddleFour) NAME(GCInputXboxPaddleOne) NAME(GCInputXboxPaddleThree) NAME(GCInputXboxPaddleTwo)
const float GCHapticDurationInfinite = 3.4028234663852886e38f;
@interface GCController : NSObject @end
@implementation GCController
+ (NSArray *)controllers { return @[]; } + (GCController *)current { return nil; } + (BOOL)shouldMonitorBackgroundEvents { return NO; } + (void)setShouldMonitorBackgroundEvents:(BOOL)y { }
+ (void)startWirelessControllerDiscoveryWithCompletionHandler:(void (^)(void))f { if (f) dispatch_async(dispatch_get_main_queue(), f); } + (void)stopWirelessControllerDiscovery { } + (BOOL)supportsHIDDevice:(void *)d { return NO; }
@end
@interface GCControllerElement : NSObject @end
@implementation GCControllerElement @end
@interface GCControllerAxisInput : GCControllerElement @end
@implementation GCControllerAxisInput - (float)value { return 0; } @end
@interface GCControllerButtonInput : GCControllerElement @end
@implementation GCControllerButtonInput - (float)value { return 0; } - (BOOL)isPressed { return NO; } @end
@interface GCKeyboard : NSObject @end
@implementation GCKeyboard + (id)coalescedKeyboard { return nil; } @end
@interface GCMouse : NSObject @end
@implementation GCMouse + (id)current { return nil; } + (NSArray *)mice { return @[]; } @end
@interface GCColor : NSObject @property (readonly) float red, green, blue; @end
@implementation GCColor - (id)initWithRed:(float)r green:(float)g blue:(float)b { if ((self = [super init])) { _red = r; _green = g; _blue = b; } return self; } @end
