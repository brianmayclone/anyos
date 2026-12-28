// SPDX-License-Identifier: MIT
// MSDMO: the memory of a DMO_MEDIA_TYPE, which is also an AM_MEDIA_TYPE.
#include "dispatcher.h"
#ifdef _M_IX86
#define CDECL __cdecl
#else
#define CDECL
#endif
extern void *CDECL malloc(size_t); // CoTaskMemAlloc uses the same memory
extern void CDECL free(void *);
typedef struct {
    u32 major[4], minor[4];
    int fixed_size, temporal;
    u32 sample_size, format[4];
    void *owner; // IUnknown
    u32 bytes;
    void *data;
} MediaType;
_Static_assert(sizeof(MediaType) == (sizeof(void *) == 8 ? 88 : 72), "DMO_MEDIA_TYPE");
enum { POINTER = 0x80004003u, OOM = 0x8007000eu };
u32 WIN(MoInitMediaType, 8) MoInitMediaType(MediaType *type, u32 bytes) {
    if (!type) return POINTER;
    type->owner = NULL, type->data = NULL, type->bytes = 0;
    if (!bytes) return 0;
    if (!(type->data = malloc(bytes))) return OOM;
    type->bytes = bytes;
    return 0;
}
u32 WIN(MoFreeMediaType, 4) MoFreeMediaType(MediaType *type) {
    if (!type) return POINTER;
    if (type->owner) (*(u32(__stdcall ***)(void *))type->owner)[2](type->owner);
    free(type->data);
    type->owner = NULL, type->data = NULL, type->bytes = 0;
    return 0;
}
