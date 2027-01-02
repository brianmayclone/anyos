// SPDX-License-Identifier: MIT
// gdi32 entry points that talk to a Windows display driver, for PE32 and PE32+.
// The kernel checks and serves them, see drivers/nt/wddm/user.rs. Without such
// a driver they refuse with an NTSTATUS, and libraries that ask one for vendor
// data take their default.
#include "display_registry.h"
enum { INVALID_PARAMETER = 0xc000000du, NOT_SUPPORTED = 0xc00000bbu };

// In the order of the kernel, the position is the number of the call. OWN: with a function below.
#define CALLS(X, OWN) \
    X(OpenAdapterFromLuid) \
    X(CloseAdapter) \
    X(EnumAdapters) \
    X(EnumAdapters2) \
    OWN(QueryAdapterInfo) \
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
    OWN(OpenAdapterFromDeviceName) \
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
    X(WaitForVerticalBlankEvent) \
    X(SetDisplayPrivateDriverFormat) \
    X(SetVidPnSourceOwner2) \
    X(UpdateAllocationProperty)

#ifdef _M_IX86
static u32 kernel(u32 call, void *data) { return wxe_call(0x343, call, U(data), 0, 0); }
#else
DISPATCH_IMPORT u32 WxeDisplayDriver(u32, void *);
static u32 kernel(u32 call, void *data) { return WxeDisplayDriver(call, data); }
#endif
#define NUMBER(name) CALL_##name,
enum { CALLS(NUMBER, NUMBER) };
#define ENTRY(name) u32 WIN(D3DKMT##name, 4) D3DKMT##name(void *data) { return kernel(CALL_##name, data); }
#define NOTHING(name)
CALLS(ENTRY, NOTHING)

typedef struct { u32 adapter, type; void *data; u32 bytes; } Question; // D3DKMT_QUERYADAPTERINFO
enum { PLACE = 6, NAMES = 31, REGISTRY = 48, INTEL = 0x8086 };
u32 WIN(D3DKMTQueryAdapterInfo, 4) D3DKMTQueryAdapterInfo(Question *question) {
    const int library = question && (question->type == LIBRARY_DIRECT3D || question->type == LIBRARY_OPENGL);
    if (!question || (question->type != REGISTRY && !library)) return kernel(CALL_QueryAdapterInfo, question);
    // The kernel checks the handle and tells which card it is.
    Card card;
    u32 names[7] = {0};
    Question place = {question->adapter, PLACE, card.place, sizeof card.place};
    Question ids = {question->adapter, NAMES, names, sizeof names};
    u32 status = kernel(CALL_QueryAdapterInfo, &place);
    if (!status) status = kernel(CALL_QueryAdapterInfo, &ids);
    if (status) return status;
    card.vendor = names[1], card.device = names[2];
    // Only the driver of Intel needs these names. The others run without an answer.
    if (library && card.vendor != INTEL) return kernel(CALL_QueryAdapterInfo, question);
    return library ? wxe_display_library(&card, question->type, question->data, question->bytes, __builtin_return_address(0))
                   : wxe_display_registry(&card, question->data, question->bytes);
}

// The number of `digits` hexadecimal digits behind `mark`, or as many as there are.
static int number(const u16 **at, const char *mark, u32 digits, u32 *value) {
    const u16 *s = *at;
    for (; *mark; mark++, s++) if ((*s >= 'a' && *s <= 'z' ? *s - 32 : *s) != *mark) return 0;
    const u16 *first = s;
    for (*value = 0; (u32)(s - first) < digits; s++) {
        u16 c = *s >= 'a' ? *s - 32 : *s;
        if (c >= '0' && c <= '9') *value = *value * 16 + c - '0';
        else if (c >= 'A' && c <= 'F') *value = *value * 16 + c - 'A' + 10;
        else break;
    }
    *at = s;
    return s != first;
}
// Path of a device interface as graphics_package.rs makes it:
// \\?\PCI#VEN_10DE&DEV_2B85&...#4&<bus>&0&<device and function>#{kind}
static int card_of(const u16 *path, Card *card) {
    u32 ids, spot;
    if (!number(&path, "\\\\?\\PCI#VEN_", 4, &card->vendor) || !number(&path, "&DEV_", 4, &card->device)) return 0;
    for (ids = 0; *path && *path != '#'; path++) if (++ids > 128) return 0;
    if (!number(&path, "#4&", 2, &card->place[0]) || !number(&path, "&0&", 4, &spot) || *path != '#') return 0;
    card->place[1] = spot >> 3, card->place[2] = spot & 7;
    return 1;
}
typedef struct { const u16 *name; u32 adapter, luid[2]; } OpenFromName; // D3DKMT_OPENADAPTERFROMDEVICENAME
typedef struct { u32 adapter, luid[2], sources, precise; } Found; // D3DKMT_ADAPTERINFO
typedef struct { u32 count; Found *list; } Cards; // D3DKMT_ENUMADAPTERS2
enum { MOST = 16 };
u32 WIN(D3DKMTOpenAdapterFromDeviceName, 4) D3DKMTOpenAdapterFromDeviceName(OpenFromName *open) {
    Card card;
    if (!open || !open->name || !card_of(open->name, &card)) return INVALID_PARAMETER;
    Found found[MOST];
    Cards cards = {MOST, found};
    u32 status = kernel(CALL_EnumAdapters2, &cards), result = INVALID_PARAMETER;
    if (status) return status;
    for (u32 i = 0; i < cards.count; i++) {
        u32 place[3], names[7] = {0};
        Question where = {found[i].adapter, PLACE, place, sizeof place};
        Question ids = {found[i].adapter, NAMES, names, sizeof names};
        if (result && !kernel(CALL_QueryAdapterInfo, &where) && !kernel(CALL_QueryAdapterInfo, &ids)
            && place[0] == card.place[0] && place[1] == card.place[1] && place[2] == card.place[2]
            && names[1] == card.vendor && names[2] == card.device) {
            open->adapter = found[i].adapter;
            open->luid[0] = found[i].luid[0], open->luid[1] = found[i].luid[1];
            result = 0; // This handle is now the program's.
        } else kernel(CALL_CloseAdapter, &found[i].adapter);
    }
    return result;
}

typedef struct { uintptr_t dc; u32 adapter, luid[2], source; } OpenFromDc; // D3DKMT_OPENADAPTERFROMHDC
u32 WIN(D3DKMTOpenAdapterFromHdc, 4) D3DKMTOpenAdapterFromHdc(OpenFromDc *open) {
    if (!open || !open->dc) return INVALID_PARAMETER;
    open->adapter = open->luid[0] = open->luid[1] = open->source = 0;
    return NOT_SUPPORTED;
}

// These have no structure of their own, or nothing behind them. A driver looks
// for all of them by name before it uses any.
#define REFUSED(name) u32 WIN(D3DKMT##name, 4) D3DKMT##name(const void *data) { \
    return data ? NOT_SUPPORTED : INVALID_PARAMETER; }
#ifndef _M_IX86 // dc_memory.c has them for 32 bits.
REFUSED(CreateDCFromMemory)
REFUSED(DestroyDCFromMemory)
#endif
REFUSED(PresentMultiPlaneOverlay2)
REFUSED(RegisterBudgetChangeNotification)
REFUSED(UnregisterBudgetChangeNotification)
REFUSED(WaitForIdle)
// All programs have the same priority on a card.
enum { NORMAL_CLASS = 2, HIGHEST_CLASS = 5, ACCESS_DENIED = 0xc0000022u };
u32 WIN(D3DKMTGetProcessSchedulingPriorityClass, 8) D3DKMTGetProcessSchedulingPriorityClass(uintptr_t process, u32 *class) {
    if (!process || !class) return INVALID_PARAMETER;
    *class = NORMAL_CLASS;
    return 0;
}
u32 WIN(D3DKMTSetProcessSchedulingPriorityClass, 8) D3DKMTSetProcessSchedulingPriorityClass(uintptr_t process, u32 class) {
    if (!process || class > HIGHEST_CLASS) return INVALID_PARAMETER;
    return class == NORMAL_CLASS ? 0 : ACCESS_DENIED;
}
// No program can own the whole screen.
u32 WIN(D3DKMTReleaseProcessVidPnSourceOwners, 4) D3DKMTReleaseProcessVidPnSourceOwners(uintptr_t process) {
    return process ? 0 : INVALID_PARAMETER;
}
u32 WIN(D3DKMTCheckExclusiveOwnerShip, 0) D3DKMTCheckExclusiveOwnerShip(void) { return 0; }
u32 WIN(D3DKMTShareObjects, 20) D3DKMTShareObjects(u32 count, const u32 *objects, const void *names, u32 access,
                                                   uintptr_t *shared) {
    (void)names, (void)access;
    return count && objects && shared ? NOT_SUPPORTED : INVALID_PARAMETER;
}
