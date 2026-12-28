// SPDX-License-Identifier: MIT
// Native ARM64 vcruntime140 helpers. The exception payload and relative RTTI
// structures have the same layout on both 64-bit Windows targets.
#include "../typeinfo.c"
#include "cxxrt_type.h"
#include "cxxrt_state.h"

EXPORT void **__current_exception(void) { return &cxx_runtime()->record; }
EXPORT void **__current_exception_context(void) { return &cxx_runtime()->context; }
EXPORT int *__processing_throw(void) { return &cxx_runtime()->processing; }
EXPORT int __uncaught_exceptions(void) { return cxx_runtime()->processing; }

IMPORT unsigned TlsAlloc(void);
IMPORT void *TlsGetValue2(unsigned);
IMPORT int TlsSetValue(unsigned, void *);
IMPORT int TlsFree(unsigned);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT unsigned WxeWaitWord(const volatile int *, int, unsigned);
IMPORT unsigned WxeWakeWord(const volatile int *, unsigned);

typedef void (*Handler)(void);
static Handler pure;
static unsigned terminate_index = UINT32_MAX;

EXPORT Handler _set_purecall_handler(Handler next) {
    return __atomic_exchange_n(&pure, next, __ATOMIC_ACQ_REL);
}
EXPORT Handler _get_purecall_handler(void) {
    return __atomic_load_n(&pure, __ATOMIC_ACQUIRE);
}
EXPORT __declspec(noreturn) int _purecall(void) {
    Handler handler = _get_purecall_handler();
    if (handler) handler();
    ExitProcess(3);
}

// A terminate handler belongs to a thread. Allocate one process TLS index
// lazily and return surplus slots when two threads race on the first call.
EXPORT Handler _get_terminate(void) {
    unsigned index = __atomic_load_n(&terminate_index, __ATOMIC_ACQUIRE);
    return index == UINT32_MAX ? NULL : (Handler)TlsGetValue2(index);
}
EXPORT Handler set_terminate(Handler next) {
    unsigned index = __atomic_load_n(&terminate_index, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) {
        if (!next) return NULL;
        unsigned fresh = TlsAlloc();
        if (fresh == UINT32_MAX) return NULL;
        if (__atomic_compare_exchange_n(&terminate_index, &index, fresh, 0,
                                         __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            index = fresh;
        else
            TlsFree(fresh);
    }
    Handler old = (Handler)TlsGetValue2(index);
    return TlsSetValue(index, (void *)next) ? old : NULL;
}
EXPORT __declspec(noreturn) void terminate(void) {
    Handler handler = set_terminate(NULL);
    if (handler) handler();
    ExitProcess(0x40000015u);
}
EXPORT __declspec(noreturn) void __std_terminate(void) { terminate(); }

// Guard states are zero (unclaimed), -1 (initializing), or a published
// epoch. A constructor that throws hands its claim back to the waiters.
EXPORT int _Init_global_epoch = INT32_MIN;
EXPORT void _Init_thread_header(int *guard) {
    for (;;) {
        int state = 0;
        if (__atomic_compare_exchange_n(guard, &state, -1, 0,
                                         __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) return;
        if (state != -1) return;
        WxeWaitWord(guard, -1, UINT32_MAX);
    }
}
EXPORT void _Init_thread_abort(int *guard) {
    __atomic_store_n(guard, 0, __ATOMIC_RELEASE);
    WxeWakeWord(guard, UINT32_MAX);
}
EXPORT void _Init_thread_footer(int *guard) {
    int epoch = __atomic_add_fetch(&_Init_global_epoch, 1, __ATOMIC_ACQ_REL);
    __atomic_store_n(guard, epoch, __ATOMIC_RELEASE);
    WxeWakeWord(guard, UINT32_MAX);
}

// Bridge the ARM64 ntdll image lookup to the shared RTTI decoder. Keep
// its pointer-valued base local to this translation unit.
typedef uint32_t U32;
typedef uint64_t U64;
typedef struct { uint8_t *base; U32 size; const void *table; U32 count; } Image;
IMPORT int wxe_data_image(U64, Image *);
IMPORT int wxe_span(const Image *, U64, U64, int);
static int image_at(U64 p, Image *img) { return wxe_data_image(p, img); }
static const void *span(const Image *img, U64 offset, U64 length) {
    if (offset >= img->size || length > img->size - offset) return NULL;
    const uint8_t *p = img->base + offset;
    return wxe_span(img, (U64)p, length, 0) ? p : NULL;
}
static void duplicate(void *dst, const void *src, size_t n) {
    __builtin_memcpy(dst, src, n);
}

// A TypeDescriptor has two pointer-sized fields before its decorated
// spelling. Check each segment up to the end of its mapped page.
static const char *type_name(const Image *img, U32 rva) {
    if (!span(img, rva, 18)) return NULL;
    U64 at = (U64)rva + 16;
    const char *name = (const char *)img->base + at;
    for (U32 length = 0; length < 4096;) {
        U64 n = 4096 - ((at + length) & 4095);
        if (n > 4096 - length) n = 4096 - length;
        if (n > img->size - at - length) n = img->size - at - length;
        if (!n || !span(img, at + length, n)) return NULL;
        for (U64 i = 0; i < n; ++i)
            if (!name[length++]) return length > 1 ? name : NULL;
    }
    return NULL;
}
static int same_type(const Image *a, U32 x, const Image *b, U32 y) {
    const char *left = type_name(a, x), *right = type_name(b, y);
    if (!left || !right) return 0;
    while (*left && *left == *right) ++left, ++right;
    return *left == *right;
}
#include "../rtti64.h"

EXPORT void *__RTCastToVoid(void *object) {
    Image image;
    const RttiLocator *loc = rtti_locator((U64)object, &image);
    return loc ? (uint8_t *)object - loc->offset : NULL;
}
