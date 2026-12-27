// SPDX-License-Identifier: MIT
// The compiler references this symbol directly from .rdata even when
// type_info's methods are DLL imports. Static descriptors own no storage.
// The sole virtual slot of type_info is its scalar deleting destructor.
#ifndef WXE_CXXRT_TYPE_H
#define WXE_CXXRT_TYPE_H
__declspec(dllimport) void free(void *);
static void *delete_descriptor(void *self, unsigned flags) {
    if (flags & 1) free(self);
    return self;
}
typedef void *(*TypeDestructor)(void *, unsigned);
__declspec(selectany) TypeDestructor const descriptor_vftable[]
    __asm__("??_7type_info@@6B@") = {delete_descriptor};
#endif
