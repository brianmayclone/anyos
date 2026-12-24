/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach.h>
typedef struct CF_BRIDGED_TYPE(id) __IOSurface *IOSurfaceRef; typedef uint32_t IOSurfaceID;
enum { kIOSurfaceLockReadOnly = 1, kIOSurfaceLockAvoidSync = 2 };
CF_EXTERN_C_BEGIN
extern const CFStringRef kIOSurfaceAllocSize, kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerRow, kIOSurfaceBytesPerElement, kIOSurfaceElementWidth, kIOSurfaceElementHeight, kIOSurfaceOffset, kIOSurfacePixelFormat, kIOSurfaceIsGlobal, kIOSurfaceName, kIOSurfaceColorSpace, kIOSurfaceCacheMode,
  kIOSurfacePlaneInfo, kIOSurfacePlaneWidth, kIOSurfacePlaneHeight, kIOSurfacePlaneBytesPerRow, kIOSurfacePlaneBytesPerElement, kIOSurfacePlaneOffset, kIOSurfacePlaneSize;
IOSurfaceRef IOSurfaceCreate(CFDictionaryRef p); CFTypeID IOSurfaceGetTypeID(void); IOSurfaceID IOSurfaceGetID(IOSurfaceRef s);
int IOSurfaceLock(IOSurfaceRef s, uint32_t options, uint32_t *seed), IOSurfaceUnlock(IOSurfaceRef s, uint32_t options, uint32_t *seed); uint32_t IOSurfaceGetSeed(IOSurfaceRef s);
size_t IOSurfaceGetWidth(IOSurfaceRef s), IOSurfaceGetHeight(IOSurfaceRef s), IOSurfaceGetBytesPerRow(IOSurfaceRef s), IOSurfaceGetBytesPerElement(IOSurfaceRef s), IOSurfaceGetAllocSize(IOSurfaceRef s), IOSurfaceGetPlaneCount(IOSurfaceRef s), IOSurfaceAlignProperty(CFStringRef p, size_t v), IOSurfaceGetPropertyMaximum(CFStringRef p);
void *IOSurfaceGetBaseAddress(IOSurfaceRef s); uint32_t IOSurfaceGetPixelFormat(IOSurfaceRef s);
void IOSurfaceSetValue(IOSurfaceRef s, CFStringRef k, CFTypeRef v), IOSurfaceRemoveValue(IOSurfaceRef s, CFStringRef k), IOSurfaceIncrementUseCount(IOSurfaceRef s), IOSurfaceDecrementUseCount(IOSurfaceRef s); CFTypeRef IOSurfaceCopyValue(IOSurfaceRef s, CFStringRef k); int32_t IOSurfaceGetUseCount(IOSurfaceRef s); Boolean IOSurfaceIsInUse(IOSurfaceRef s);
IOSurfaceRef IOSurfaceLookup(IOSurfaceID n), IOSurfaceLookupFromMachPort(mach_port_t p); mach_port_t IOSurfaceCreateMachPort(IOSurfaceRef s); void *IOSurfaceGetBaseAddressOfPlane(IOSurfaceRef s, size_t i);
size_t IOSurfaceGetWidthOfPlane(IOSurfaceRef s, size_t i), IOSurfaceGetHeightOfPlane(IOSurfaceRef s, size_t i), IOSurfaceGetBytesPerRowOfPlane(IOSurfaceRef s, size_t i), IOSurfaceGetBytesPerElementOfPlane(IOSurfaceRef s, size_t i);
CF_EXTERN_C_END
