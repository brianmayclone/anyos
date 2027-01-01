// SPDX-License-Identifier: MIT
// Windows Runtime base ABI for PE32 and PE32+. The COM apartment and all string
// ownership stay in the Windows process.
#include "winrt.h"

u32 __stdcall CoInitializeEx(void *, u32);
void __stdcall CoUninitialize(void);
u32 __stdcall CoGetApartmentType(int *, int *);

enum {
    POINTER = 0x80004003,
    INVALID = 0x80070057,
    NO_MEMORY = 0x8007000e
};

// A caller can supply a fast-pass header directly. Its two reserved
// words are opaque. Keep the reference count outside the public header.
enum { BORROWED = 1 };
typedef struct {
    u32 flags, length, reserved[2];
    const u16 *data;
} String;
typedef struct {
    String header;
    u32 count;
    u16 text[];
} Owned;
_Static_assert(sizeof(String) == 16 + sizeof(void *) && offsetof(String, data) == 16,
               "HSTRING_HEADER layout");

static u32 length(const String *s) { return s ? s->length : 0; }
static const u16 *data(const String *s) { return s ? s->data : L""; }

static u32 join(const u16 *a, u32 na, const u16 *b, u32 nb, String **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if ((na && !a) || (nb && !b))
        return POINTER;
    if (!na && !nb)
        return 0;
    u32 max = (UINT32_MAX - sizeof(Owned)) / 2 - 1;
    if (na > max || nb > max - na)
        return NO_MEMORY;
    u32 n = na + nb;
    Owned *s = malloc(sizeof *s + 2 * (n + 1));
    if (!s)
        return NO_MEMORY;
    u16 *dst = s->text;
    if (na)
        __builtin_memcpy(dst, a, na * 2);
    if (nb)
        __builtin_memcpy(dst + na, b, nb * 2);
    dst[n] = 0;
    s->header = (String){0, n, {0, 0}, dst};
    s->count = 1;
    *out = &s->header;
    return 0;
}

#ifdef _WIN64
// Mutable buffers carry a distinct flag until the caller commits the
// terminator. Promotion transfers this allocation without copying it.
enum { MUTABLE_BUFFER = 2 };
__declspec(dllexport) u32 WindowsPreallocateStringBuffer(u32 n, u16 **data_out, Owned **buffer) {
    if (!data_out || !buffer) return POINTER;
    *data_out = NULL;
    *buffer = NULL;
    if (!n) {
        static u16 empty;
        *data_out = &empty;
        return 0;
    }
    if (n > (UINT32_MAX - sizeof(Owned)) / 2 - 1) return NO_MEMORY;
    Owned *s = malloc(sizeof(*s) + 2 * (n + 1));
    if (!s) return NO_MEMORY;
    s->header = (String){MUTABLE_BUFFER, n, {0, 0}, s->text};
    s->count = 1;
    s->text[n] = 0;
    *data_out = s->text;
    *buffer = s;
    return 0;
}
__declspec(dllexport) u32 WindowsPromoteStringBuffer(Owned *s, String **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!s) return 0;
    if (s->header.flags != MUTABLE_BUFFER || s->text[s->header.length]) return INVALID;
    s->header.flags = 0;
    *out = &s->header;
    return 0;
}
__declspec(dllexport) u32 WindowsDeleteStringBuffer(Owned *s) {
    if (!s) return POINTER;
    if (s->header.flags != MUTABLE_BUFFER) return INVALID;
    free(s);
    return 0;
}
#endif

u32 WIN(WindowsCreateString, 12) WindowsCreateString(const u16 *p, u32 n, String **out) {
    return join(p, n, NULL, 0, out);
}
u32 WIN(WindowsCreateStringReference, 16)
    WindowsCreateStringReference(const u16 *p, u32 n, String *header, String **out) {
    if (!header || !out)
        return INVALID;
    *out = NULL;
    if (!p)
        return n ? POINTER : 0;
    if (n > (UINTPTR_MAX - (uintptr_t)p) / sizeof(*p) || p[n])
        return INVALID;
    if (n) {
        *header = (String){BORROWED, n, {0, 0}, p};
        *out = header;
    }
    return 0;
}
u32 WIN(WindowsDeleteString, 4) WindowsDeleteString(String *s) {
    if (s && !(s->flags & BORROWED) &&
        !__atomic_sub_fetch(&((Owned *)s)->count, 1, __ATOMIC_ACQ_REL))
        free(s);
    return 0;
}
u32 WIN(WindowsDuplicateString, 8) WindowsDuplicateString(String *s, String **out) {
    if (!out)
        return INVALID;
    if (s) {
        if (s->flags & BORROWED)
            return WindowsCreateString(s->data, s->length, out);
        Owned *owned = (Owned *)s;
        u32 count = __atomic_load_n(&owned->count, __ATOMIC_RELAXED);
        do {
            if (count == UINT32_MAX)
                return NO_MEMORY;
        } while (!__atomic_compare_exchange_n(&owned->count, &count, count + 1, 0, __ATOMIC_RELAXED,
                                              __ATOMIC_RELAXED));
    }
    *out = s;
    return 0;
}
u32 WIN(WindowsConcatString, 12) WindowsConcatString(String *a, String *b, String **out) {
    return join(data(a), length(a), data(b), length(b), out);
}
u32 WIN(WindowsGetStringLen, 4) WindowsGetStringLen(const String *s) { return length(s); }
WIN(WindowsGetStringRawBuffer, 8) const u16 *WindowsGetStringRawBuffer(const String *s, u32 *n) {
    if (n)
        *n = length(s);
    return data(s);
}
int WIN(WindowsIsStringEmpty, 4) WindowsIsStringEmpty(const String *s) { return !length(s); }
u32 WIN(WindowsStringHasEmbeddedNull, 8) WindowsStringHasEmbeddedNull(const String *s, int *out) {
    if (!out)
        return INVALID;
    *out = 0;
    for (u32 j = 0; j < length(s); ++j)
        if (!s->data[j]) {
            *out = 1;
            break;
        }
    return 0;
}
u32 WIN(WindowsCompareStringOrdinal, 12)
    WindowsCompareStringOrdinal(const String *a, const String *b, int *out) {
    if (!out)
        return INVALID;
    u32 na = length(a), nb = length(b);
    for (u32 j = 0; j < na && j < nb; ++j) {
        if (a->data[j] != b->data[j]) {
            *out = a->data[j] < b->data[j] ? -1 : 1;
            return 0;
        }
    }
    *out = (na > nb) - (na < nb);
    return 0;
}

u32 WIN(RoInitialize, 4) RoInitialize(u32 mode) {
    if (mode > 1)
        return INVALID;
    return CoInitializeEx(NULL, mode ? 0 : 2);
}
void WIN(RoUninitialize, 0) RoUninitialize(void) { CoUninitialize(); }

u32 wxe_package_activation(const u16 *, u32, const void *, void **);

// Only built-in Windows Runtime classes can be activated. A COM ProgID
// is not an activation factory.
static u32 activation(const String *id, const void *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    int type, qualifier, embedded;
    if (!length(id) || WindowsStringHasEmbeddedNull(id, &embedded) || embedded)
        return INVALID;
    u32 status = CoGetApartmentType(&type, &qualifier);
    return status ? status : wxe_package_activation(id->data, id->length, iid, out);
}
u32 WIN(RoGetActivationFactory, 12) RoGetActivationFactory(const String *id, const void *iid, void **out) {
    return iid ? activation(id, iid, out) : POINTER;
}
u32 WIN(RoActivateInstance, 8) RoActivateInstance(const String *id, void **out) {
    return activation(id, NULL, out);
}

// Classes of a program for other programs. Those are not announced here, so
// that nobody waits for a call that never comes.
u32 WIN(RoRegisterActivationFactories, 16) RoRegisterActivationFactories(String *const *ids, void **get, u32 count, void **cookie) {
    if (cookie) *cookie = NULL;
    return !ids || !get || !count || !cookie ? INVALID : 0x80040154; // REGDB_E_CLASSNOTREG
}
void WIN(RoRevokeActivationFactories, 4) RoRevokeActivationFactories(void *cookie) { (void)cookie; }

#include "ro_error.h"
