// SPDX-License-Identifier: MIT
// Per-thread COM apartment lifetime. WXE has one fiber per thread. An FLS
// destructor releases the process-wide claim if a worker exits unbalanced.
#include <stddef.h>
#include <stdint.h>
#ifdef _M_IX86
#include "win32/runtime.h"
#define API __stdcall
#define IMPORT
#else
#define API
#define IMPORT __declspec(dllimport)
#define WIN(name, bytes) __declspec(dllexport)
#endif
IMPORT uint32_t API FlsAlloc(void (API *)(void *));
IMPORT int API FlsFree(uint32_t);
IMPORT void *API FlsGetValue(uint32_t);
IMPORT int API FlsSetValue(uint32_t, void *);

enum { STA = 0, MTA = 1, MAIN_STA = 3, REF = 4 };
static uint32_t slot = UINT32_MAX;
static unsigned main_sta, mta_threads;

void wxe_com_leave(int mta);

static void API release(void *state) {
    switch ((uintptr_t)state & 3) {
    case MTA:
        if (__atomic_fetch_sub(&mta_threads, 1, __ATOMIC_SEQ_CST) == 1)
            wxe_com_leave(1);
        break;
    case MAIN_STA:
        __atomic_store_n(&main_sta, 0, __ATOMIC_SEQ_CST);
        // fall through
    case STA:
        wxe_com_leave(0);
        break;
    }
}

static uint32_t reserve_slot(uint32_t *target, void (API *destructor)(void *)) {
    uint32_t index = __atomic_load_n(target, __ATOMIC_ACQUIRE);
    if (index != UINT32_MAX)
        return index;
    uint32_t candidate = FlsAlloc(destructor);
    if (candidate == UINT32_MAX)
        return candidate;
    if (__atomic_compare_exchange_n(target, &index, candidate, 0, __ATOMIC_ACQ_REL,
                                    __ATOMIC_ACQUIRE))
        return candidate;
    FlsFree(candidate);
    return index;
}

// Only the IUnknown prefix of a caller-supplied IErrorInfo is needed.
// The FLS value owns one reference until replaced, retrieved or destroyed.
typedef struct ErrorInfo ErrorInfo;
typedef struct {
    uint32_t (API *query)(ErrorInfo *, const void *, void **);
    uint32_t (API *addref)(ErrorInfo *);
    uint32_t (API *release)(ErrorInfo *);
} ErrorMethods;
struct ErrorInfo { const ErrorMethods *methods; };
static uint32_t errors = UINT32_MAX;

static void API drop_error(void *value) {
    ErrorInfo *info = value;
    if (info)
        info->methods->release(info);
}

uint32_t WIN(SetErrorInfo, 8) SetErrorInfo(uint32_t reserved, ErrorInfo *info) {
    if (reserved)
        return 0x80070057;
    uint32_t index = info ? reserve_slot(&errors, drop_error) :
                            __atomic_load_n(&errors, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX)
        return info ? 0x8007000e : 0;
    if (info)
        info->methods->addref(info);
    ErrorInfo *previous = FlsGetValue(index);
    if (!FlsSetValue(index, info)) {
        drop_error(info);
        return 0x8007000e;
    }
    // Release can re-enter COM. Publish the new value first.
    drop_error(previous);
    return 0;
}

uint32_t WIN(GetErrorInfo, 8) GetErrorInfo(uint32_t reserved, ErrorInfo **out) {
    if (!out || reserved)
        return 0x80070057;
    *out = NULL;
    uint32_t index = __atomic_load_n(&errors, __ATOMIC_ACQUIRE);
    ErrorInfo *info = index == UINT32_MAX ? NULL : FlsGetValue(index);
    if (!info)
        return 1; // S_FALSE
    if (!FlsSetValue(index, NULL))
        return 0x8007000e;
    *out = info;
    return 0;
}

uint32_t WIN(CoInitializeEx, 8) CoInitializeEx(void *reserved, uint32_t mode) {
    const uint32_t oom = 0x8007000e;
    if (reserved || (mode & ~14u))
        return 0x80070057; // E_INVALIDARG
    uint32_t index = reserve_slot(&slot, release);
    if (index == UINT32_MAX)
        return oom;
    uintptr_t state = (uintptr_t)FlsGetValue(index);
    unsigned type = mode & 2 ? STA : MTA;
    if (state) {
        if (((state & 3) == MTA) != (type == MTA))
            return 0x80010106; // RPC_E_CHANGED_MODE
        if (state > UINTPTR_MAX - REF || !FlsSetValue(index, (void *)(state + REF)))
            return oom;
        return 1; // S_FALSE, balanced by a separate CoUninitialize.
    }
    if (type == MTA)
        __atomic_fetch_add(&mta_threads, 1, __ATOMIC_SEQ_CST);
    else if (!__atomic_exchange_n(&main_sta, 1, __ATOMIC_SEQ_CST))
        type = MAIN_STA;
    state = type | REF;
    if (FlsSetValue(index, (void *)state))
        return 0;
    release((void *)state);
    return oom;
}

uint32_t WIN(CoInitialize, 4) CoInitialize(void *reserved) { return CoInitializeEx(reserved, 2); }

void WIN(CoUninitialize, 0) CoUninitialize(void) {
    uint32_t index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX)
        return;
    uintptr_t state = (uintptr_t)FlsGetValue(index);
    if (!state)
        return;
    if (state >= 2 * REF) {
        FlsSetValue(index, (void *)(state - REF));
    } else if (FlsSetValue(index, NULL)) {
        release((void *)state);
    }
}

uint32_t WIN(CoGetApartmentType, 8) CoGetApartmentType(int *type, int *qualifier) {
    if (!type || !qualifier)
        return 0x80070057;
    uint32_t index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    uintptr_t state = index != UINT32_MAX ? (uintptr_t)FlsGetValue(index) : 0;
    if (state) {
        *type = state & 3;
        *qualifier = 0;
    } else if (__atomic_load_n(&mta_threads, __ATOMIC_SEQ_CST)) {
        *type = MTA;
        *qualifier = 1; // APTTYPEQUALIFIER_IMPLICIT_MTA
    } else {
        return 0x800401f0; // CO_E_NOTINITIALIZED
    }
    return 0;
}
