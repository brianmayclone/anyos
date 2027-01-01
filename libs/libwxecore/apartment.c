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
IMPORT uint32_t API GetCurrentThreadId(void);

enum { STA = 0, MTA = 1, MAIN_STA = 3, REF = 4 };
static uint32_t slot = UINT32_MAX;
static uint32_t ole_depth = UINT32_MAX;
static unsigned main_sta, mta_refs; // the thread of the main STA, or 0

void wxe_com_leave(int mta);
uint32_t wxe_main_apartment(void) { return __atomic_load_n(&main_sta, __ATOMIC_SEQ_CST); }

static void API release(void *state) {
    switch ((uintptr_t)state & 3) {
    case MTA:
        if (__atomic_fetch_sub(&mta_refs, 1, __ATOMIC_SEQ_CST) == 1)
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

// A cookie holds one process-wide reference, independently of explicit
// per-thread initialization. Odd generations are active. Never reuse a
// generation, even after a slot is released on a different thread.
static uintptr_t usage[256];

uint32_t WIN(CoIncrementMTAUsage, 4) CoIncrementMTAUsage(void **cookie) {
    if (!cookie)
        return 0x80070057;
    *cookie = NULL;
    for (unsigned i = 0; i < 256; ++i) {
        uintptr_t gen = __atomic_load_n(&usage[i], __ATOMIC_ACQUIRE);
        if ((gen & 1) || gen >= (UINTPTR_MAX >> 8))
            continue;
        if (!__atomic_compare_exchange_n(&usage[i], &gen, gen + 1, 0,
                                         __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            continue;
        __atomic_fetch_add(&mta_refs, 1, __ATOMIC_SEQ_CST);
        *cookie = (void *)(((gen + 1) << 8) | i);
        return 0;
    }
    return 0x8007000e;
}

uint32_t WIN(CoDecrementMTAUsage, 4) CoDecrementMTAUsage(void *cookie) {
    uintptr_t id = (uintptr_t)cookie, gen = id >> 8;
    if (!(gen & 1) || !__atomic_compare_exchange_n(&usage[id & 255], &gen, gen + 1, 0,
                                                  __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
        return 0x80070057;
    release((void *)(REF | MTA));
    return 0;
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

// IMessageFilter belongs to one STA. Direct calls within that apartment
// do not need dispatch arbitration. WXE has no remote COM transport.
typedef struct {
    void *query;
    uint32_t (API *add_ref)(void *);
    uint32_t (API *release)(void *);
} FilterMethods;
typedef struct { const FilterMethods *methods; } ApartmentUnknown;
static uint32_t filter_slot = UINT32_MAX;

static void API drop_filter(void *value) {
    ApartmentUnknown *filter = value;
    if (filter)
        filter->methods->release(filter);
}

// A local drop target belongs to the window owner's OLE apartment.
// Never invoke an IDropTarget under a window/queue lock. These registrations
// do not provide cross-process marshalling or external drag delivery.
typedef struct DropRegistration {
    uintptr_t hwnd;
    ApartmentUnknown *target; // Only the three IUnknown slots are used here.
    struct DropRegistration *next;
} DropRegistration;
static uint32_t drop_slot = UINT32_MAX;
extern void *calloc(size_t, size_t);
extern void free(void *);
uint32_t API GetWindowThreadProcessId(uintptr_t, uint32_t *);

static void API release_targets(void *list) {
    DropRegistration *entry = list;
    while (entry) {
        DropRegistration *next = entry->next;
        entry->target->methods->release(entry->target);
        free(entry);
        entry = next;
    }
}

static void clear_targets(void) {
    uint32_t index = __atomic_load_n(&drop_slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) return;
    DropRegistration *list = FlsGetValue(index);
    if (list && FlsSetValue(index, NULL)) release_targets(list);
}

uint32_t WIN(RegisterDragDrop, 8) RegisterDragDrop(uintptr_t h, ApartmentUnknown *target) {
    uint32_t ole = __atomic_load_n(&ole_depth, __ATOMIC_ACQUIRE);
    if (ole == UINT32_MAX || !FlsGetValue(ole)) return 0x8007000e;
    if (!target) return 0x80070057;
    if (!h || GetWindowThreadProcessId(h, NULL) != GetCurrentThreadId()) return 0x80040102;
    uint32_t index = reserve_slot(&drop_slot, release_targets);
    if (index == UINT32_MAX) return 0x8007000e;
    DropRegistration *entry = calloc(1, sizeof *entry);
    if (!entry) return 0x8007000e;
    target->methods->add_ref(target);
    entry->target = target;
    entry->hwnd = h;
    DropRegistration *head = FlsGetValue(index);
    for (DropRegistration *it = head; it; it = it->next) {
        if (it->hwnd == h) {
            release_targets(entry);
            return 0x80040101;
        }
    }
    entry->next = head;
    if (FlsSetValue(index, entry)) return 0;
    entry->next = NULL;
    release_targets(entry);
    return 0x8007000e;
}

#ifdef _M_IX86
// A drag may call back into RevokeDragDrop. Take a reference and never
// dereference the registration again once AddRef has run.
void *wxe_drop_target(uintptr_t h) {
    uint32_t index = __atomic_load_n(&drop_slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX || !h || GetWindowThreadProcessId(h, NULL) != GetCurrentThreadId()) return NULL;
    for (DropRegistration *it = FlsGetValue(index); it; it = it->next) {
        if (it->hwnd != h) continue;
        ApartmentUnknown *target = it->target;
        target->methods->add_ref(target);
        return target;
    }
    return NULL;
}
#endif

uint32_t WIN(RevokeDragDrop, 4) RevokeDragDrop(uintptr_t h) {
    if (!h || GetWindowThreadProcessId(h, NULL) != GetCurrentThreadId()) return 0x80040102;
    uint32_t index = __atomic_load_n(&drop_slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) return 0x80040100;
    DropRegistration *prev = NULL, *it = FlsGetValue(index);
    while (it && it->hwnd != h) { prev = it; it = it->next; }
    if (!it) return 0x80040100;
    if (prev) prev->next = it->next;
    else if (!FlsSetValue(index, it->next)) return 0x8007000e;
    it->next = NULL;
    release_targets(it);
    return 0;
}

uint32_t WIN(CoRegisterMessageFilter, 8)
CoRegisterMessageFilter(ApartmentUnknown *filter, ApartmentUnknown **previous) {
    if (previous)
        *previous = NULL;
    uint32_t apartment = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (apartment == UINT32_MAX)
        return 1;
    uintptr_t state = (uintptr_t)FlsGetValue(apartment);
    if (!state || (state & 3) == MTA)
        return 1;
    uint32_t index = reserve_slot(&filter_slot, drop_filter);
    if (index == UINT32_MAX)
        return 1;
    if (filter)
        filter->methods->add_ref(filter);
    ApartmentUnknown *old = FlsGetValue(index);
    if (!FlsSetValue(index, filter)) {
        drop_filter(filter);
        return 1;
    }
    // Transfer the old registration reference to the caller, if requested.
    if (previous)
        *previous = old;
    else
        drop_filter(old);
    return 0;
}

// Only the owning thread changes its nesting depth. Other threads may
// inspect the ID to distinguish disabled cancellation from an idle caller.
typedef struct {
    uint32_t thread;
    unsigned depth;
} CallState;
static CallState callers[256];
static uint32_t cancel_slot = UINT32_MAX;
static const uint32_t disabled = 0x80010140; // CO_E_CANCEL_DISABLED

static void API drop_caller(void *value) {
    CallState *state = value;
    if (state) {
        state->depth = 0;
        __atomic_store_n(&state->thread, 0, __ATOMIC_RELEASE);
    }
}
static void reset_caller(void) {
    uint32_t index = __atomic_load_n(&cancel_slot, __ATOMIC_ACQUIRE);
    if (index != UINT32_MAX) {
        CallState *state = FlsGetValue(index);
        if (state && FlsSetValue(index, NULL))
            drop_caller(state);
    }
}

uint32_t WIN(CoEnableCallCancellation, 4) CoEnableCallCancellation(void *reserved) {
    if (reserved)
        return 0x80070057;
    uint32_t index = reserve_slot(&cancel_slot, drop_caller);
    if (index == UINT32_MAX)
        return 0x8007000e;
    CallState *state = FlsGetValue(index);
    if (state) {
        if (state->depth == UINT32_MAX)
            return 0x8007000e;
        ++state->depth;
        return 0;
    }
    uint32_t tid = GetCurrentThreadId();
    for (unsigned i = 0; i < sizeof callers / sizeof callers[0]; ++i) {
        uint32_t empty = 0;
        if (!__atomic_compare_exchange_n(&callers[i].thread, &empty, tid, 0, __ATOMIC_ACQ_REL,
                                         __ATOMIC_RELAXED))
            continue;
        callers[i].depth = 1;
        if (FlsSetValue(index, &callers[i]))
            return 0;
        drop_caller(&callers[i]);
        break;
    }
    return 0x8007000e;
}

uint32_t WIN(CoDisableCallCancellation, 4) CoDisableCallCancellation(void *reserved) {
    if (reserved)
        return 0x80070057;
    uint32_t index = __atomic_load_n(&cancel_slot, __ATOMIC_ACQUIRE);
    CallState *state = index == UINT32_MAX ? NULL : FlsGetValue(index);
    if (!state)
        return disabled;
    if (state->depth > 1)
        --state->depth;
    else if (FlsSetValue(index, NULL))
        drop_caller(state);
    else
        return 0x8007000e;
    return 0;
}

uint32_t WIN(CoCancelCall, 8) CoCancelCall(uint32_t tid, uint32_t timeout) {
    // In-process COM dispatch has no outbound RPC cancellation object.
    // A timeout applies only after a cancel object accepts a request.
    (void)timeout;
    if (!tid)
        tid = GetCurrentThreadId();
    for (unsigned i = 0; i < sizeof callers / sizeof callers[0]; ++i)
        if (__atomic_load_n(&callers[i].thread, __ATOMIC_ACQUIRE) == tid)
            return 0x80004002; // E_NOINTERFACE
    return disabled;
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

// Keep the prefix of ReservedForOle in the TEB in sync with explicit
// apartment initialization. The FLS entry remains authoritative.
typedef struct {
    uintptr_t thread_base, allocator;
    uint32_t apartment_id, flags;
} OleThreadData;

static void publish_apartment(unsigned type, int active) {
#ifdef _WIN64
    enum { FOR_OLE = 0x1758, DATA = 0x1900 };
    uintptr_t thread;
    __asm__ volatile ("movq %%gs:0x30, %0" : "=r"(thread));
    // Older WXE kernels place the PEB or TLS vector on the second
    // page. Never overwrite those structures when using a newer DLL.
    if (*(uintptr_t *)(thread + 0x60) == thread + 0x1000 ||
        *(uintptr_t *)(thread + 0x58) == thread + 0x1000) return;
#else
    enum { FOR_OLE = 0xf80, DATA = 0x860 }; // the data behind the other words of WXE
    uintptr_t thread = teb();
#endif
    OleThreadData **slot = (OleThreadData **)(thread + FOR_OLE);
    OleThreadData *data = (OleThreadData *)(thread + DATA);
    if (!active) {
        *slot = NULL;
        return;
    }
    *data = (OleThreadData){thread, 0, type == MTA ? 0 : GetCurrentThreadId(),
                            type == MTA ? 0x140 : 0x80};
    *slot = data;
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
        __atomic_fetch_add(&mta_refs, 1, __ATOMIC_SEQ_CST);
    else {
        unsigned none = 0;
        if (__atomic_compare_exchange_n(&main_sta, &none, GetCurrentThreadId(), 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST))
            type = MAIN_STA;
    }
    state = type | REF;
    if (FlsSetValue(index, (void *)state)) {
        publish_apartment(type, 1);
        return 0;
    }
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
        publish_apartment(0, 0);
        uint32_t filters = __atomic_load_n(&filter_slot, __ATOMIC_ACQUIRE);
        if (filters != UINT32_MAX) {
            ApartmentUnknown *filter = FlsGetValue(filters);
            if (filter && FlsSetValue(filters, NULL))
                drop_filter(filter);
        }
        uint32_t ole = __atomic_load_n(&ole_depth, __ATOMIC_ACQUIRE);
        if (ole != UINT32_MAX)
            FlsSetValue(ole, NULL);
        clear_targets();
        reset_caller();
        release((void *)state);
    }
}

// Each successful OLE initialization owns one STA reference. Keep an
// independent count so OleUninitialize cannot consume an unrelated COM
// initialization. The COM slot handles thread exit, including leaked refs.
uint32_t WIN(OleInitialize, 4) OleInitialize(void *reserved) {
    uint32_t status = CoInitializeEx(reserved, 2);
    if (status > 1)
        return status;
    uint32_t index = reserve_slot(&ole_depth, NULL);
    if (index != UINT32_MAX) {
        uintptr_t depth = (uintptr_t)FlsGetValue(index);
        if (depth < UINTPTR_MAX && FlsSetValue(index, (void *)(depth + 1)))
            return status;
    }
    CoUninitialize();
    return 0x8007000e;
}

void WIN(OleUninitialize, 0) OleUninitialize(void) {
    uint32_t index = __atomic_load_n(&ole_depth, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX)
        return;
    uintptr_t depth = (uintptr_t)FlsGetValue(index);
    if (depth && FlsSetValue(index, (void *)(depth - 1))) {
        if (depth == 1) clear_targets();
        CoUninitialize();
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
    } else if (__atomic_load_n(&mta_refs, __ATOMIC_SEQ_CST)) {
        *type = MTA;
        *qualifier = 1; // APTTYPEQUALIFIER_IMPLICIT_MTA
    } else {
        return 0x800401f0; // CO_E_NOTINITIALIZED
    }
    return 0;
}
