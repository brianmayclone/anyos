// SPDX-License-Identifier: MIT
#include <stddef.h>
#include <stdint.h>
typedef unsigned u32;
typedef uint16_t u16;
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#define WIN(name, bytes) EXPORT
#define DISPATCH_IMPORT extern
extern void SetLastError(u32);
extern void Sleep(u32);
#include "fiber_shared.h"

// The kernel owns the global slot numbers and default-thread values.
// Additional stacks have independent values that follow them on a switch.
// Detach records before callbacks so destructors can use FLS themselves.
typedef void (*Destructor)(void *);
typedef struct Value {
    struct Value *next;
    Fiber *fiber;
    void *data;
} Value;
typedef struct {
    Destructor destructor;
    Value *values;
    int allocated;
} Slot;
enum { COUNT = 4080 }; // handles.rs FLS_ALLOC
static Slot slots[COUNT];
static u32 busy;
static void lock(void) {
    while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock(void) { __atomic_store_n(&busy, 0, __ATOMIC_RELEASE); }

IMPORT u32 WxeFlsAlloc(Destructor);
IMPORT void *WxeFlsGetValue(u32);
IMPORT int WxeFlsSetValue(u32, void *);
IMPORT void *WxeRawAlloc(size_t);
IMPORT int WxeRawFree(void *);
extern int free_default_slot(u32);
static Fiber *secondary(void) {
    Fiber *f = IsThreadAFiber() ? TEB(Fiber *, FIBER_DATA) : NULL;
    return f && f->memory ? f : NULL;
}
static Value **find(Slot *slot, Fiber *fiber) {
    Value **p = &slot->values;
    while (*p && (*p)->fiber != fiber) p = &(*p)->next;
    return p;
}
static void dispose(Value *v, Destructor call) {
    void *data = v->data;
    WxeRawFree(v);
    if (call) call(data);
}
static void release_values(Fiber *f) {
    if (!f || !f->memory) return;
    lock();
    for (u32 i = 0; i < COUNT; ++i) {
        Slot *slot = &slots[i];
        Value **p = find(slot, f);
        Value *v = *p;
        if (!v) continue;
        *p = v->next;
        Destructor call = slot->destructor;
        unlock();
        dispose(v, call);
        lock();
    }
    unlock();
}
void release_current_fiber(void) { release_values(secondary()); }

EXPORT u32 FlsAlloc(Destructor callback) {
    lock();
    u32 i = WxeFlsAlloc(callback);
    if (i < COUNT) slots[i] = (Slot){callback, NULL, 1};
    unlock();
    return i;
}
EXPORT void *FlsGetValue(u32 i) {
    Fiber *f = secondary();
    if (!f) return WxeFlsGetValue(i);
    lock();
    int ok = i < COUNT && slots[i].allocated;
    Value *v = ok ? *find(&slots[i], f) : NULL;
    void *data = v ? v->data : NULL;
    unlock();
    SetLastError(ok ? 0 : 87);
    return data;
}
EXPORT int FlsSetValue(u32 i, void *data) {
    Fiber *f = secondary();
    if (!f) return WxeFlsSetValue(i, data);
    lock();
    if (i >= COUNT || !slots[i].allocated) {
        unlock();
        SetLastError(87);
        return 0;
    }
    Value **p = find(&slots[i], f);
    if (!data && *p) {
        Value *v = *p;
        *p = v->next;
        WxeRawFree(v);
    } else if (*p) {
        (*p)->data = data;
    } else if (data) {
        Value *v = WxeRawAlloc(sizeof *v);
        if (!v) { unlock(); SetLastError(8); return 0; }
        *v = (Value){NULL, f, data};
        *p = v;
    }
    unlock();
    return 1;
}
EXPORT int FlsFree(u32 i) {
    lock();
    if (i >= COUNT || !slots[i].allocated) {
        unlock();
        SetLastError(87);
        return 0;
    }
    Slot old = slots[i];
    slots[i] = (Slot){0};
    unlock();
    while (old.values) {
        Value *v = old.values;
        old.values = v->next;
        dispose(v, old.destructor);
    }
    return free_default_slot(i);
}
