// SPDX-License-Identifier: MIT
// Win64 COM objects of DXGI, Direct3D and DirectComposition: layout, result
// codes and the methods every object answers in the same way.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef uint32_t Hr;
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct {
    const void *const *methods;
    unsigned refs;
} Object;

__declspec(dllimport) uintptr_t GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(uintptr_t, unsigned, size_t);
__declspec(dllimport) int HeapFree(uintptr_t, unsigned, void *);

enum {
    POINTER = 0x80004003, NO_INTERFACE = 0x80004002, NO_MEMORY = 0x8007000e,
    INVALID_CALL = 0x887a0001, NOT_FOUND = 0x887a0002, UNSUPPORTED = 0x887a0004,
};
extern const Guid iid_unknown, iid_dxgi_object;

int guid_equal(const Guid *a, const Guid *b);
unsigned com_retain(Object *f);
unsigned com_release(Object *f);
Hr com_set_data(Object *f, const Guid *id, unsigned size, const void *data);
Hr com_set_interface(Object *f, const Guid *id, void *data);
Hr com_get_data(Object *f, const Guid *id, unsigned *size, void *data);
Hr com_no_parent(Object *f, const Guid *id, void **out);
Hr com_unsupported(Object *o, ...);
unsigned com_zero(Object *o);
