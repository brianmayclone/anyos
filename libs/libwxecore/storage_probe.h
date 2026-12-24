// SPDX-License-Identifier: MIT
// OLE structured storage probes. The eight-byte signature is sufficient
// for StgIsStorage*, but does not establish a usable compound document.
#ifdef _M_IX86
typedef struct Stream Stream;
uint32_t __stdcall SHCreateStreamOnFileEx(const uint16_t *, uint32_t, uint32_t, int, Stream *, Stream **);
#endif
static unsigned compound_signature(const uint8_t *header, unsigned n) {
    static const uint8_t magic[] = {0xd0,0xcf,0x11,0xe0,0xa1,0xb1,0x1a,0xe1};
    if (n != sizeof magic) return 1;
    for (unsigned i = 0; i < sizeof magic; ++i)
        if (header[i] != magic[i]) return 1;
    return 0;
}
uint32_t WIN(StgIsStorageFile, 4) StgIsStorageFile(const uint16_t *path) {
    if (!path) return INVALID_ARG;
    Stream *stream;
    unsigned hr = SHCreateStreamOnFileEx(path, 0x40, 0, 0, NULL, &stream);
    if (hr) return hr;
    uint8_t header[8];
    unsigned n = 0;
    const void *const *methods = *(const void *const **)stream;
    typedef unsigned (__stdcall *Read)(Stream *, void *, unsigned, unsigned *);
    hr = ((Read)methods[3])(stream, header, sizeof header, &n);
    ((unsigned (__stdcall *)(Stream *))methods[2])(stream);
    return hr & 0x80000000u ? hr : compound_signature(header, n);
}
uint32_t WIN(StgIsStorageILockBytes, 4) StgIsStorageILockBytes(void *bytes) {
    if (!bytes) return INVALID_ARG;
    const void *const *methods = *(const void *const **)bytes;
    typedef unsigned (__stdcall *ReadAt)(void *, uint64_t, void *, unsigned, unsigned *);
    uint8_t header[8];
    unsigned n = 0;
    unsigned hr = ((ReadAt)methods[3])(bytes, 0, header, sizeof header, &n);
    return hr & 0x80000000u ? hr : compound_signature(header, n);
}
#ifdef _M_IX86 // win32/storage has these functions for PE32+.
static unsigned storage_result(unsigned probe) {
    if (probe == 1) return 0x800300fb; // STG_E_INVALIDHEADER
    return probe ? probe : NOT_IMPL; // No IStorage implementation yet.
}
uint32_t WIN(StgOpenStorage, 24)
StgOpenStorage(const uint16_t *path, void *priority, unsigned mode, void *exclude,
               unsigned reserved, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (reserved || (mode & 0x1000)) return 0x800300ff; // STG_E_INVALIDFLAG
    if (priority || exclude) return NOT_IMPL;
    unsigned hr = storage_result(StgIsStorageFile(path));
    // A file with other contents is an existing file here, not a damaged
    // storage. Programs tell their newer formats apart by this code.
    return hr == 0x800300fb ? 0x80030050 : hr; // STG_E_FILEALREADYEXISTS
}
uint32_t WIN(StgOpenStorageOnILockBytes, 24)
StgOpenStorageOnILockBytes(void *bytes, void *priority, unsigned mode, void *exclude,
                           unsigned reserved, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (reserved || (mode & 0x1000)) return 0x800300ff;
    if (priority || exclude) return NOT_IMPL;
    return storage_result(StgIsStorageILockBytes(bytes));
}
#endif
