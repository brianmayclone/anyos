// SPDX-License-Identifier: MIT
// gdi32 entry points that talk to a Windows display driver, for PE32 and PE32+.
// The kernel checks and serves them, see drivers/nt/wddm/user.rs. Without such
// a driver they refuse with an NTSTATUS, and libraries that ask one for vendor
// data take their default.
#include "dispatcher.h"
enum { INVALID_PARAMETER = 0xc000000du, NOT_SUPPORTED = 0xc00000bbu };

// In the order of the kernel, the position is the number of the call.
#define CALLS(X) \
    X(OpenAdapterFromLuid) \
    X(CloseAdapter) \
    X(EnumAdapters) \
    X(EnumAdapters2) \
    X(QueryAdapterInfo) \
    X(Escape) \
    X(EnumAdapters3) \
    X(AcquireKeyedMutex) \
    X(AcquireKeyedMutex2) \
    X(ChangeSurfacePointer) \
    X(ChangeVideoMemoryReservation) \
    X(CheckMonitorPowerState) \
    X(CheckMultiPlaneOverlaySupport2) \
    X(CheckSharedResourceAccess) \
    X(CheckVidPnExclusiveOwnership) \
    X(ConfigureSharedResource) \
    X(CreateAllocation) \
    X(CreateContext) \
    X(CreateContextVirtual) \
    X(CreateDevice) \
    X(CreateHwQueue) \
    X(CreateKeyedMutex) \
    X(CreateKeyedMutex2) \
    X(CreateOverlay) \
    X(CreatePagingQueue) \
    X(CreateSynchronizationObject) \
    X(CreateSynchronizationObject2) \
    X(DestroyAllocation) \
    X(DestroyAllocation2) \
    X(DestroyContext) \
    X(DestroyDevice) \
    X(DestroyHwQueue) \
    X(DestroyKeyedMutex) \
    X(DestroyOverlay) \
    X(DestroyPagingQueue) \
    X(DestroySynchronizationObject) \
    X(Evict) \
    X(FlipOverlay) \
    X(FreeGpuVirtualAddress) \
    X(GetContextSchedulingPriority) \
    X(GetDeviceState) \
    X(GetDisplayModeList) \
    X(GetMultisampleMethodList) \
    X(GetOverlayState) \
    X(GetPresentHistory) \
    X(GetRuntimeData) \
    X(GetScanLine) \
    X(GetSharedPrimaryHandle) \
    X(InvalidateActiveVidPn) \
    X(InvalidateCache) \
    X(Lock) \
    X(Lock2) \
    X(MakeResident) \
    X(MapGpuVirtualAddress) \
    X(OpenAdapterFromDeviceName) \
    X(OpenAdapterFromGdiDisplayName) \
    X(OpenKeyedMutex) \
    X(OpenKeyedMutex2) \
    X(OpenNtHandleFromName) \
    X(OpenResource) \
    X(OpenResourceFromNtHandle) \
    X(OpenSyncObjectFromNtHandle) \
    X(OpenSyncObjectFromNtHandle2) \
    X(OpenSyncObjectNtHandleFromName) \
    X(OpenSynchronizationObject) \
    X(PollDisplayChildren) \
    X(Present) \
    X(QueryAllocationResidency) \
    X(QueryResourceInfo) \
    X(QueryResourceInfoFromNtHandle) \
    X(QueryVideoMemoryInfo) \
    X(ReclaimAllocations2) \
    X(RegisterTrimNotification) \
    X(ReleaseKeyedMutex) \
    X(ReleaseKeyedMutex2) \
    X(Render) \
    X(ReserveGpuVirtualAddress) \
    X(SetAllocationPriority) \
    X(SetContextInProcessSchedulingPriority) \
    X(SetContextSchedulingPriority) \
    X(SetDisplayMode) \
    X(SetGammaRamp) \
    X(SetQueuedLimit) \
    X(SetVidPnSourceOwner) \
    X(SetVidPnSourceOwner1) \
    X(SignalSynchronizationObject) \
    X(SignalSynchronizationObject2) \
    X(SignalSynchronizationObjectFromCpu) \
    X(SignalSynchronizationObjectFromGpu) \
    X(SignalSynchronizationObjectFromGpu2) \
    X(SubmitCommand) \
    X(SubmitCommandToHwQueue) \
    X(SubmitPresentToHwQueue) \
    X(SubmitSignalSyncObjectsToHwQueue) \
    X(SubmitWaitForSyncObjectsToHwQueue) \
    X(Unlock) \
    X(Unlock2) \
    X(UnregisterTrimNotification) \
    X(UpdateGpuVirtualAddress) \
    X(UpdateOverlay) \
    X(WaitForSynchronizationObject) \
    X(WaitForSynchronizationObject2) \
    X(WaitForSynchronizationObjectFromCpu) \
    X(WaitForSynchronizationObjectFromGpu) \
    X(WaitForVerticalBlankEvent)

#ifdef _M_IX86
static u32 kernel(u32 call, void *data) { return wxe_call(0x343, call, U(data), 0, 0); }
#else
DISPATCH_IMPORT u32 WxeDisplayDriver(u32, void *);
static u32 kernel(u32 call, void *data) { return WxeDisplayDriver(call, data); }
#endif
#define NUMBER(name) CALL_##name,
enum { CALLS(NUMBER) };
#define ENTRY(name) u32 WIN(D3DKMT##name, 4) D3DKMT##name(void *data) { return kernel(CALL_##name, data); }
CALLS(ENTRY)

typedef struct { uintptr_t dc; u32 adapter, luid[2], source; } OpenFromDc; // D3DKMT_OPENADAPTERFROMHDC
u32 WIN(D3DKMTOpenAdapterFromHdc, 4) D3DKMTOpenAdapterFromHdc(OpenFromDc *open) {
    if (!open || !open->dc) return INVALID_PARAMETER;
    open->adapter = open->luid[0] = open->luid[1] = open->source = 0;
    return NOT_SUPPORTED;
}
