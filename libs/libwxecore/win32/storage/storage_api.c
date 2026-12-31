// SPDX-License-Identifier: MIT
// The functions of ole32.dll that create and open compound files.
#include "storage_com.h"

u32 __stdcall StgIsStorageFile(const u16 *);
u32 __stdcall StgIsStorageILockBytes(void *);
DISPATCH_IMPORT u32 __stdcall GetTempPathW(u32, u16 *);
DISPATCH_IMPORT u32 __stdcall GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
DISPATCH_IMPORT int __stdcall SetFileTime(uintptr_t, const void *, const void *, const void *);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);

typedef struct {
    u16 version, reserved;
    u32 sector;
    const u16 *template_file;
} StorageOptions;
enum { FORMAT_STORAGE = 0, FORMAT_FILE = 3, FORMAT_ANY = 4, FORMAT_DOCFILE = 5 };
// Access, sharing, CREATE, TRANSACTED, CONVERT, PRIORITY, NOSCRATCH,
// NOSNAPSHOT, DIRECT_SWMR, SIMPLE and DELETEONRELEASE.
enum { KNOWN_MODES = 0xc770000 | STGM_CREATE | STGM_SHARE | STGM_ACCESS };

static u32 check_mode(u32 mode) {
    u32 share = mode & STGM_SHARE;
    return (mode & ~KNOWN_MODES) || (mode & STGM_ACCESS) == STGM_ACCESS || share > 0x40 ? STG_E_FLAG : 0;
}
// PE32 keeps its direct file writer in docfile.h. The ILockBytes entry
// points below use the same in-memory tree and serializer at either width.
#ifdef _M_X64
static u32 create_file(const u16 *path, u32 mode, u32 shift, Storage **out) {
    u16 folder[261], temporary[261];
    u32 hr = check_mode(mode);
    if (hr) return hr;
    if (!(mode & STGM_ACCESS)) return STG_E_FLAG;
    if (mode & STGM_CONVERT) return STG_E_UNIMPLEMENTED;
    if (!path) { // A new file in the folder for temporary files.
        if (!GetTempPathW(261, folder) || !GetTempFileNameW(folder, u"~DF", 0, temporary)) return STG_E_ACCESSDENIED;
        path = temporary;
        mode |= STGM_CREATE;
    } else if (!*path) return STG_E_NAME;
    StgStore *store;
    hr = stg_store_file(path, mode, 1, &store);
    return hr ? hr : stg_open_root(store, mode, 1, shift, out);
}
static u32 open_file(const u16 *path, u32 mode, Storage **out) {
    u32 hr = check_mode(mode);
    if (hr) return hr;
    if (mode & (STGM_CREATE | STGM_CONVERT | STGM_DELETEONRELEASE)) return STG_E_FLAG;
    if (!path || !*path) return STG_E_NAME;
    if (mode & STGM_PRIORITY) {
        // A short look at a file that somebody else has open, also for writing.
        if ((mode & STGM_ACCESS) || (mode & (STGM_SHARE | STGM_TRANSACTED))) return STG_E_FLAG;
        mode |= STGM_DENY_NONE;
    }
    // Without sharing, other programs may only read what is written here.
    if (!(mode & (STGM_TRANSACTED | STGM_PRIORITY)) && (mode & STGM_ACCESS) && (mode & STGM_SHARE) != STGM_EXCLUSIVE &&
        (mode & STGM_SHARE) != 0x20)
        return STG_E_FLAG;
    StgStore *store;
    hr = stg_store_file(path, mode, 0, &store);
    if (!hr) hr = stg_open_root(store, mode, 0, 0, out);
    // A file with other contents is an existing file here, not a damaged
    // storage. Programs tell their newer formats apart by this code.
    return hr == STG_E_HEADER ? STG_E_EXISTS : hr;
}

u32 WIN(StgCreateDocfile, 16) StgCreateDocfile(const u16 *path, u32 mode, u32 reserved, Storage **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    return reserved ? STG_E_INVALIDPARAM : create_file(path, mode, 9, out);
}
u32 WIN(StgOpenStorage, 24)
StgOpenStorage(const u16 *path, Storage *priority, u32 mode, u16 **exclude, u32 reserved, Storage **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (reserved) return STG_E_INVALIDPARAM;
    return priority || exclude ? STG_E_UNIMPLEMENTED : open_file(path, mode, out);
}
static u32 query(Storage *s, const void *iid, void **out) {
    u32 hr = s->v->query(s, iid, out);
    s->v->release(s);
    return hr;
}
u32 WIN(StgCreateStorageEx, 32)
StgCreateStorageEx(const u16 *path, u32 mode, u32 format, u32 attributes, const StorageOptions *options,
                   void *security, const void *iid, void **out) {
    (void)security;
    if (!out || !iid) return STG_E_BADPTR;
    *out = NULL;
    u32 shift = 9;
    if (format == FORMAT_FILE) return STG_E_UNIMPLEMENTED; // Property sets of ordinary files.
    if (format != FORMAT_STORAGE && format != FORMAT_DOCFILE) return STG_E_INVALIDPARAM;
    if (attributes && format == FORMAT_STORAGE) return STG_E_INVALIDPARAM;
    if (options) {
        if (!options->version || options->reserved || (options->sector != 512 && options->sector != 4096)) return STG_E_INVALIDPARAM;
        if (options->sector == 4096) shift = 12;
    }
    Storage *s = NULL;
    u32 hr = create_file(path, mode, shift, &s);
    return hr ? hr : query(s, iid, out);
}
u32 WIN(StgOpenStorageEx, 32)
StgOpenStorageEx(const u16 *path, u32 mode, u32 format, u32 attributes, StorageOptions *options, void *reserved,
                 const void *iid, void **out) {
    if (!out || !iid) return STG_E_BADPTR;
    *out = NULL;
    if (format == FORMAT_FILE) return STG_E_UNIMPLEMENTED;
    if ((format != FORMAT_STORAGE && format != FORMAT_DOCFILE && format != FORMAT_ANY) || reserved) return STG_E_INVALIDPARAM;
    if (attributes && format != FORMAT_DOCFILE) return STG_E_INVALIDPARAM;
    (void)options; // The sector size comes from the file.
    Storage *s = NULL;
    u32 hr = open_file(path, mode, &s);
    return hr ? hr : query(s, iid, out);
}
#endif

u32 WIN(StgCreateDocfileOnILockBytes, 16)
StgCreateDocfileOnILockBytes(LockBytes *bytes, u32 mode, u32 reserved, Storage **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!bytes) return STG_E_BADPTR;
    if (reserved) return STG_E_INVALIDPARAM;
    u32 hr = check_mode(mode);
    if (hr || !(mode & STGM_CREATE) || !(mode & STGM_ACCESS)) return STG_E_FLAG;
    StgStore *store;
    hr = stg_store_bytes(bytes, &store);
    return hr ? hr : stg_open_root(store, mode & ~STGM_DELETEONRELEASE, 1, 9, out);
}
u32 WIN(StgOpenStorageOnILockBytes, 24)
StgOpenStorageOnILockBytes(LockBytes *bytes, Storage *priority, u32 mode, u16 **exclude, u32 reserved, Storage **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!bytes) return STG_E_BADPTR;
    if (reserved) return STG_E_INVALIDPARAM;
    if (priority || exclude) return STG_E_UNIMPLEMENTED;
    u32 hr = check_mode(mode);
    if (hr || (mode & (STGM_CREATE | STGM_CONVERT | STGM_DELETEONRELEASE))) return STG_E_FLAG;
    hr = StgIsStorageILockBytes(bytes);
    if (hr) return hr == 1 ? STG_E_HEADER : hr;
    StgStore *store;
    hr = stg_store_bytes(bytes, &store);
    return hr ? hr : stg_open_root(store, mode, 0, 0, out);
}
#ifdef _M_X64
u32 WIN(StgSetTimes, 16) StgSetTimes(const u16 *path, const void *created, const void *accessed, const void *modified) {
    uintptr_t file = path ? CreateFileW(path, 0x40000000, 3, NULL, 3, 0, 0) : UINTPTR_MAX;
    if (file == UINTPTR_MAX) return STG_E_FILENOTFOUND;
    int ok = SetFileTime(file, created, accessed, modified);
    dispatch_close(file);
    return ok ? 0 : STG_E_ACCESSDENIED;
}
#endif
