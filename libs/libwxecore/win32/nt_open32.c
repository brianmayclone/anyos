// SPDX-License-Identifier: MIT
// NtCreateFile and NtOpenFile for PE32. The kernel reads the structures of
// 64-bit programs, so the names and the results are carried over.
#include "runtime.h"
typedef struct { u16 length, capacity; const u16 *text; } NtString32;
typedef struct { u32 size, root; const NtString32 *name; u32 flags; const void *security, *qos; } NtAttributes32;
typedef struct { u32 status, information; } IoStatus32;
_Static_assert(sizeof(NtAttributes32) == 24 && sizeof(NtString32) == 8, "PE32 OBJECT_ATTRIBUTES");
typedef struct { u16 length, capacity; u32 pad; uint64_t text; } NativeString;
typedef struct { u32 size, pad; uint64_t root, name; u32 flags, pad2; uint64_t security, qos; } NativeAttributes;
_Static_assert(sizeof(NativeAttributes) == 48 && sizeof(NativeString) == 16, "OBJECT_ATTRIBUTES");
enum { CREATE = 0x0e, OPEN = 0x0f };

static u32 open_file(u32 service, u32 *handle, u32 access, const NtAttributes32 *oa, IoStatus32 *io, void *size,
                     u32 attributes, u32 share, u32 disposition, u32 options, const void *ea, u32 ea_size) {
    if (!handle || !io) return 0xc0000005u;                 // STATUS_ACCESS_VIOLATION
    if (!oa || oa->size != sizeof *oa) return 0xc000000du; // STATUS_INVALID_PARAMETER
    NativeString name = {0};
    if (oa->name) name = (NativeString){oa->name->length, oa->name->capacity, 0, U(oa->name->text)};
    NativeAttributes native = {.size = sizeof native, .root = oa->root, .name = oa->name ? U(&name) : 0, .flags = oa->flags};
    uint64_t opened = 0, result[2] = {0, 0};
    const u32 status = service == OPEN
        ? wxe_call8(service, U(&opened), access, U(&native), U(result), share, options, 0, 0)
        : wxe_call12(service, U(&opened), access, U(&native), U(result), U(size), attributes, share, disposition, options,
                     U(ea), ea_size, 0);
    if (!status) *handle = (u32)opened;
    io->status = status;
    io->information = (u32)result[1];
    return status;
}
u32 WIN(NtCreateFile, 44) NtCreateFile(u32 *handle, u32 access, const NtAttributes32 *oa, IoStatus32 *io, void *size,
                                       u32 attributes, u32 share, u32 disposition, u32 options, const void *ea, u32 ea_size) {
    return open_file(CREATE, handle, access, oa, io, size, attributes, share, disposition, options, ea, ea_size);
}
u32 WIN(NtOpenFile, 24) NtOpenFile(u32 *handle, u32 access, const NtAttributes32 *oa, IoStatus32 *io, u32 share, u32 options) {
    return open_file(OPEN, handle, access, oa, io, 0, 0, share, 0, options, 0, 0);
}
