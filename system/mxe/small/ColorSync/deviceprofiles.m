// Names of what is known about devices with colour profiles. No device is registered.
#include <CoreFoundation/CoreFoundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kColorSyncCustomProfiles, "CustomProfiles") NAME(kColorSyncDeviceDefaultProfileID, "DeviceDefaultProfileID") NAME(kColorSyncDeviceProfileURL, "DeviceProfileURL")
NAME(kColorSyncDisplayDeviceClass, "mntr") NAME(kColorSyncFactoryProfiles, "FactoryProfiles")
CFDictionaryRef ColorSyncDeviceCopyDeviceInfo(CFStringRef kind, CFUUIDRef device) { return NULL; }
