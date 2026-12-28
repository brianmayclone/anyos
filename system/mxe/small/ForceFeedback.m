// Devices that push back. There are none.
#include <CoreFoundation/CoreFoundation.h>
enum { NOT_SUPPORTED = (int32_t)0x80004001 };
#define NO(name) int32_t name(void) { return NOT_SUPPORTED; }
NO(FFCreateDevice) NO(FFDeviceCreateEffect) NO(FFDeviceGetForceFeedbackCapabilities) NO(FFDeviceGetForceFeedbackProperty) NO(FFDeviceReleaseEffect) NO(FFDeviceSendForceFeedbackCommand) NO(FFDeviceSetForceFeedbackProperty) NO(FFEffectGetEffectStatus) NO(FFEffectSetParameters) NO(FFEffectStart) NO(FFEffectStop) NO(FFIsForceFeedback) NO(FFReleaseDevice)
