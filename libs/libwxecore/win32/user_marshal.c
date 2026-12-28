// SPDX-License-Identifier: MIT
// The NDR forms of BSTR and VARIANT. MIDL's tables name these routines for
// parameters of those types. A routine returns no position, or a size of 0,
// for a value that it cannot carry. SAFEARRAYs and references are not among
// those that it can.
#include "dispatcher.h"
#include "automation.h"
#include "user_marshal.h"
#include "rpc.h"
u32 wxe_com_pack(void *object, const void *iid, uint8_t *data);
u32 wxe_com_unpack(const uint8_t *data, void **object);

// The routines get no length. The interpreter announces the end of the data
// that it received, under the address of the flags it passes.
static UserLimit *limits;
static int limits_busy;
static void lock(void) {
    while (__atomic_exchange_n(&limits_busy, 1, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
}
static void unlock(void) { __atomic_store_n(&limits_busy, 0, __ATOMIC_RELEASE); }
void wxe_user_limit_push(UserLimit *l) {
    lock();
    l->next = limits;
    limits = l;
    unlock();
}
void wxe_user_limit_pop(UserLimit *l) {
    lock();
    UserLimit **at = &limits;
    while (*at && *at != l) at = &(*at)->next;
    if (*at) *at = l->next;
    unlock();
}
static uintptr_t limit_of(const u32 *flags) {
    lock();
    UserLimit *l = limits;
    while (l && l->flags != flags) l = l->next;
    uintptr_t end = l ? (uintptr_t)l->end : UINTPTR_MAX;
    unlock();
    return end;
}
static int inside(uintptr_t at, uintptr_t bytes, uintptr_t end) { return at <= end && bytes <= end - at; }
#define ALIGN(x, n) (((x) + (n) - 1) & ~(uintptr_t)((n) - 1))

// A window goes by its number, which is the same for every program.
enum { BY_NUMBER = 0x48746457 }; // WDT_INPROC_CALL
u32 WIN(HWND_UserSize, 12) HWND_UserSize(u32 *flags, u32 start, uintptr_t *window) {
    (void)flags, (void)window;
    return (u32)ALIGN(start, 4) + 8;
}
uintptr_t WIN(HWND_UserMarshal, 12) HWND_UserMarshal(u32 *flags, uint8_t *at, uintptr_t *window) {
    (void)flags;
    at = (uint8_t *)ALIGN((uintptr_t)at, 4);
    const u32 words[2] = {BY_NUMBER, (u32)*window};
    __builtin_memcpy(at, words, 8);
    return (uintptr_t)at + 8;
}
uintptr_t WIN(HWND_UserUnmarshal, 12) HWND_UserUnmarshal(u32 *flags, uint8_t *data, uintptr_t *window) {
    const uintptr_t at = ALIGN((uintptr_t)data, 4);
    u32 words[2];
    if (!inside(at, 8, limit_of(flags))) return 0;
    __builtin_memcpy(words, (const void *)at, 8);
    if (words[0] != BY_NUMBER) return 0;
    *window = words[1];
    return at + 8;
}
void WIN(HWND_UserFree, 8) HWND_UserFree(u32 *flags, uintptr_t *window) { (void)flags, (void)window; }

// FLAGGED_WORD_BLOB behind its conformance
u32 WIN(BSTR_UserSize, 12) BSTR_UserSize(u32 *flags, u32 start, u16 **s) {
    (void)flags;
    return (u32)ALIGN(start, 4) + 12 + ((SysStringByteLen(*s) + 1) & ~1u);
}
uintptr_t WIN(BSTR_UserMarshal, 12) BSTR_UserMarshal(u32 *flags, uint8_t *at, u16 **s) {
    (void)flags;
    at = (uint8_t *)ALIGN((uintptr_t)at, 4);
    u32 bytes = SysStringByteLen(*s), units = (bytes + 1) / 2;
    u32 head[3] = {units, *s ? bytes : UINT32_MAX, units};
    __builtin_memcpy(at, head, 12);
    if (bytes) __builtin_memcpy(at + 12, *s, bytes);
    if (bytes & 1) at[12 + bytes] = 0;
    return (uintptr_t)at + 12 + units * 2;
}
uintptr_t WIN(BSTR_UserUnmarshal, 12) BSTR_UserUnmarshal(u32 *flags, uint8_t *data, u16 **s) {
    uintptr_t at = ALIGN((uintptr_t)data, 4), end = limit_of(flags);
    u32 head[3];
    if (!inside(at, 12, end)) return 0;
    __builtin_memcpy(head, (void *)at, 12);
    at += 12;
    int none = head[1] == UINT32_MAX;
    if (head[0] != head[2] || head[2] > 0x3fffffff || !inside(at, head[2] * 2, end) ||
        (none ? head[2] != 0 : head[1] / 2 + (head[1] & 1) != head[2]))
        return 0;
    SysFreeString(*s);
    *s = none ? NULL : SysAllocStringByteLen((const char *)at, head[1]);
    return none || *s ? at + head[2] * 2 : 0;
}
void WIN(BSTR_UserFree, 8) BSTR_UserFree(u32 *flags, u16 **s) {
    (void)flags;
    SysFreeString(*s);
    *s = NULL;
}

// wireVARIANT: its size in units of 8 bytes, the type, then the value
typedef struct { u32 units, reserved; u16 type, words[3]; u32 kind; } WireVariant;
_Static_assert(sizeof(WireVariant) == 20, "wireVARIANT");
static u32 value_width(u16 type) {
    switch (type) {
    case VT_EMPTY: case VT_NULL: return 0;
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case VT_INT: case VT_UINT: case 4: case 10: return 4; // R4, ERROR
    case 5: case 6: case 7: case 20: case 21: return 8; // R8, CY, DATE, I8, UI8
    }
    return UINT32_MAX;
}
// An object: whether there is one, then its reference
static const uint8_t dispatch_iid[16] = {0, 4, 2, [8] = 0xc0, [15] = 0x46}, unknown_iid[16] = {[8] = 0xc0, [15] = 0x46};
static int is_object(u16 type) { return type == VT_DISPATCH || type == VT_UNKNOWN; }
static const uint8_t *iid_of(u16 type) { return type == VT_DISPATCH ? dispatch_iid : unknown_iid; }
u32 WIN(VARIANT_UserSize, 12) VARIANT_UserSize(u32 *flags, u32 start, Variant *v) {
    u32 at = (u32)ALIGN(start, 8) + sizeof(WireVariant), n = value_width(v->type);
    if (v->type == VT_BSTR) return BSTR_UserSize(flags, at, &v->string);
    if (is_object(v->type)) return at + 4 + (v->object ? WXE_COM_REFERENCE : 0);
    if (n == UINT32_MAX) return 0;
    return n ? (u32)ALIGN(at, n) + n : at;
}
uintptr_t WIN(VARIANT_UserMarshal, 12) VARIANT_UserMarshal(u32 *flags, uint8_t *data, Variant *v) {
    uint8_t *start = (uint8_t *)ALIGN((uintptr_t)data, 8), *at = start + sizeof(WireVariant);
    u32 size = VARIANT_UserSize(flags, 0, v), n = value_width(v->type);
    if (!size) return 0;
    WireVariant w = {(size + 7) / 8, 0, v->type, {v->reserved[0], v->reserved[1], v->reserved[2]}, v->type};
    __builtin_memcpy(start, &w, sizeof w);
    if (v->type == VT_BSTR) return BSTR_UserMarshal(flags, at, &v->string);
    if (is_object(v->type)) {
        const u32 some = v->object != NULL;
        __builtin_memcpy(at, &some, 4);
        if (some && wxe_com_pack(v->object, iid_of(v->type), at + 4)) return 0;
        return (uintptr_t)at + 4 + (some ? WXE_COM_REFERENCE : 0);
    }
    if (n) {
        uint8_t *to = (uint8_t *)ALIGN((uintptr_t)at, n);
        while (at < to) *at++ = 0;
        __builtin_memcpy(at, &v->bits, n);
    }
    return (uintptr_t)at + n;
}
uintptr_t WIN(VARIANT_UserUnmarshal, 12) VARIANT_UserUnmarshal(u32 *flags, uint8_t *data, Variant *v) {
    uintptr_t at = ALIGN((uintptr_t)data, 8), end = limit_of(flags);
    WireVariant w;
    if (!inside(at, sizeof w, end)) return 0;
    __builtin_memcpy(&w, (void *)at, sizeof w);
    at += sizeof w;
    u32 n = value_width(w.type);
    if (w.kind != w.type || (n == UINT32_MAX && w.type != VT_BSTR && !is_object(w.type))) return 0;
    Variant value = {.type = w.type, .reserved = {w.words[0], w.words[1], w.words[2]}};
    if (w.type == VT_BSTR) {
        value.string = NULL;
        if (!(at = BSTR_UserUnmarshal(flags, (uint8_t *)at, &value.string))) return 0;
    } else if (is_object(w.type)) {
        u32 some;
        if (!inside(at, 4, end)) return 0;
        __builtin_memcpy(&some, (void *)at, 4);
        at += 4;
        value.object = NULL;
        if (some > 1 || (some && !inside(at, WXE_COM_REFERENCE, end))) return 0;
        if (some && wxe_com_unpack((const uint8_t *)at, &value.object)) return 0;
        if (some) at += WXE_COM_REFERENCE;
    } else if (n) {
        at = ALIGN(at, n);
        if (!inside(at, n, end)) return 0;
        __builtin_memcpy(&value.bits, (void *)at, n);
        at += n;
    }
    VariantClear(v);
    *v = value;
    return at;
}
void WIN(VARIANT_UserFree, 8) VARIANT_UserFree(u32 *flags, Variant *v) {
    (void)flags;
    VariantClear(v);
}
