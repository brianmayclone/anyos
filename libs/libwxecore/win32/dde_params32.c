// SPDX-License-Identifier: MIT
// Message parameters exchanged by PE32 DDE clients. The sender transfers
// ownership of a movable pair with the message, except for packed words
// and the execute command, whose handle is supplied by the caller.
#include "runtime.h"
void *__stdcall GlobalAlloc(u32, size_t);
void *__stdcall GlobalLock(void *);
int __stdcall GlobalUnlock(void *);
void *__stdcall GlobalFree(void *);
size_t __stdcall GlobalSize(void *);

static int pair_message(u32 m) {
    return m == 0x3e2 || m == 0x3e4 || m == 0x3e5 || m == 0x3e7;
}
static u32 store(void *handle, u32 low, u32 high) {
    u32 *pair = handle && GlobalSize(handle) >= 8 ? GlobalLock(handle) : NULL;
    if (!pair) return 0;
    pair[0] = low;
    pair[1] = high;
    GlobalUnlock(handle);
    return U(handle);
}
u32 WIN(PackDDElParam, 12) PackDDElParam(u32 message, u32 low, u32 high) {
    if (message == 0x3e8) return high;
    if (!pair_message(message)) return (low & 0xffff) | (high << 16);
    void *handle = GlobalAlloc(2, 8);
    if (!store(handle, low, high)) {
        if (handle) GlobalFree(handle);
        return 0;
    }
    return U(handle);
}
int WIN(UnpackDDElParam, 16) UnpackDDElParam(u32 message, u32 value, u32 *low, u32 *high) {
    u32 a = value & 0xffff, b = value >> 16;
    if (message == 0x3e8) a = 0, b = value;
    if (pair_message(message)) {
        u32 *p = value && GlobalSize(PTR(value)) >= 8 ? GlobalLock(PTR(value)) : NULL;
        if (!p) return 0;
        a = p[0];
        b = p[1];
        GlobalUnlock(PTR(value));
    }
    if (low) *low = a;
    if (high) *high = b;
    return 1;
}
int WIN(FreeDDElParam, 8) FreeDDElParam(u32 message, u32 value) {
    return !pair_message(message) || !GlobalFree(PTR(value));
}
u32 WIN(ReuseDDElParam, 20) ReuseDDElParam(u32 value, u32 in, u32 out, u32 low, u32 high) {
    if (pair_message(in) && pair_message(out)) return store(PTR(value), low, high);
    if (!FreeDDElParam(in, value)) return 0;
    return PackDDElParam(out, low, high);
}
