// SPDX-License-Identifier: MIT
// Access lists of named events, mutexes, semaphores and sections. The kernel
// keeps them with the name, kernel/src/syscall/windows/object_security.rs.
#include "dispatcher.h"
#include "object_list.h"

DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT void __stdcall SetLastError(u32);
int __stdcall IsValidAcl(const void *);
int __stdcall IsValidSecurityDescriptor(const void *);
int __stdcall GetSecurityDescriptorDacl(const void *, int *, void **, int *);
// Descriptors come from the allocator that token.c uses.
#ifdef _M_IX86
void *malloc(size_t);
void free(void *);
#define allocate malloc
#define release free
static u32 security(uintptr_t object, u32 parts, void *data, u32 room) { return wxe_call(0x326, object, parts, U(data), room); }
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *allocate(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void release(void *p) { HeapFree(GetProcessHeap(), 0, p); }
DISPATCH_IMPORT u32 WxeObjectSecurity(uintptr_t, uintptr_t, void *, uintptr_t);
#define security WxeObjectSecurity
#endif
enum { REPLACE = 0x100, DACL = 4, UNPROTECTED = 0x20000000, HEADER = 20 };

u32 wxe_object_list(uintptr_t object, u32 parts, u32 **descriptor) {
    u32 size = security(object, parts, 0, 0);
    while (size) {
        u32 *sd = allocate(size);
        if (!sd) return 8;
        u32 now = security(object, parts, sd, size), status = GetLastError();
        if (now && now <= size) {
            *descriptor = sd;
            return 0;
        }
        release(sd);
        if (!now) return status;
        size = now; // someone set a longer list in between
    }
    return GetLastError();
}

u32 wxe_set_object_list(uintptr_t object, u32 info, const void *list) {
    // Objects inherit nothing, so protection from it changes nothing.
    if ((info & ~(UNPROTECTED | 0x80000000u)) != DACL) return 50;
    if (list && !IsValidAcl(list)) return 1336;
    u32 size = list ? ((const u16 *)list)[1] : 0;
    u32 *sd = allocate(HEADER + size);
    if (!sd) return 8;
    sd[0] = 0x80040001; // SE_SELF_RELATIVE and SE_DACL_PRESENT
    sd[1] = sd[2] = sd[3] = 0;
    sd[4] = list ? HEADER : 0;
    for (u32 i = 0; i < size; ++i) ((volatile unsigned char *)sd)[HEADER + i] = ((const unsigned char *)list)[i];
    u32 status = security(object, REPLACE, sd, 0) ? 0 : GetLastError();
    release(sd);
    return status;
}

int WIN(SetKernelObjectSecurity, 12) SetKernelObjectSecurity(uintptr_t object, u32 info, const void *descriptor) {
    u32 status = 87;
    int present = 0, inferred;
    void *list = 0;
    if (!object) status = 6;
    else if (info && IsValidSecurityDescriptor(descriptor)) {
        status = 50;
        if (GetSecurityDescriptorDacl(descriptor, &present, &list, &inferred) && present)
            status = wxe_set_object_list(object, info, list);
    }
    if (status) SetLastError(status);
    return !status;
}
