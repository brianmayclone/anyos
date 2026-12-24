// SPDX-License-Identifier: MIT
// COM declarations of structured storage.
#pragma once
#include "../dispatcher.h"
#include "storage.h"

typedef struct ComStream ComStream;
typedef struct LockBytes LockBytes;
typedef struct Storage Storage;
typedef struct {
    u16 *name;
    u32 type;
    u64 size;
    u64 modified, created, accessed;
    u32 mode, locks;
    u8 clsid[16];
    u32 state, reserved;
} StorageStat;
_Static_assert(sizeof(StorageStat) == (sizeof(void *) == 8 ? 80 : 72), "STATSTG layout");

struct ComStream {
    const struct StreamMethods {
        u32 (__stdcall *query)(ComStream *, const void *, void **);
        u32 (__stdcall *add)(ComStream *);
        u32 (__stdcall *release)(ComStream *);
        u32 (__stdcall *read)(ComStream *, void *, u32, u32 *);
        u32 (__stdcall *write)(ComStream *, const void *, u32, u32 *);
        u32 (__stdcall *seek)(ComStream *, int64_t, u32, u64 *);
        u32 (__stdcall *resize)(ComStream *, u64);
        u32 (__stdcall *copy)(ComStream *, ComStream *, u64, u64 *, u64 *);
        u32 (__stdcall *commit)(ComStream *, u32);
        u32 (__stdcall *revert)(ComStream *);
        u32 (__stdcall *lock)(ComStream *, u64, u64, u32);
        u32 (__stdcall *unlock)(ComStream *, u64, u64, u32);
        u32 (__stdcall *stat)(ComStream *, StorageStat *, u32);
        u32 (__stdcall *clone)(ComStream *, ComStream **);
    } *v;
};
struct LockBytes {
    const struct LockBytesMethods {
        u32 (__stdcall *query)(LockBytes *, const void *, void **);
        u32 (__stdcall *add)(LockBytes *);
        u32 (__stdcall *release)(LockBytes *);
        u32 (__stdcall *read)(LockBytes *, u64, void *, u32, u32 *);
        u32 (__stdcall *write)(LockBytes *, u64, const void *, u32, u32 *);
        u32 (__stdcall *flush)(LockBytes *);
        u32 (__stdcall *resize)(LockBytes *, u64);
        u32 (__stdcall *lock)(LockBytes *, u64, u64, u32);
        u32 (__stdcall *unlock)(LockBytes *, u64, u64, u32);
        u32 (__stdcall *stat)(LockBytes *, StorageStat *, u32);
    } *v;
};
struct Storage {
    const struct StorageMethods {
        u32 (__stdcall *query)(Storage *, const void *, void **);
        u32 (__stdcall *add)(Storage *);
        u32 (__stdcall *release)(Storage *);
        u32 (__stdcall *create_stream)(Storage *, const u16 *, u32, u32, u32, ComStream **);
        u32 (__stdcall *open_stream)(Storage *, const u16 *, void *, u32, u32, ComStream **);
        u32 (__stdcall *create_storage)(Storage *, const u16 *, u32, u32, u32, Storage **);
        u32 (__stdcall *open_storage)(Storage *, const u16 *, Storage *, u32, u16 **, u32, Storage **);
        u32 (__stdcall *copy)(Storage *, u32, const void *, u16 **, Storage *);
        u32 (__stdcall *move)(Storage *, const u16 *, Storage *, const u16 *, u32);
        u32 (__stdcall *commit)(Storage *, u32);
        u32 (__stdcall *revert)(Storage *);
        u32 (__stdcall *elements)(Storage *, u32, void *, u32, void **);
        u32 (__stdcall *destroy)(Storage *, const u16 *);
        u32 (__stdcall *rename)(Storage *, const u16 *, const u16 *);
        u32 (__stdcall *times)(Storage *, const u16 *, const u64 *, const u64 *, const u64 *);
        u32 (__stdcall *set_class)(Storage *, const void *);
        u32 (__stdcall *set_state)(Storage *, u32, u32);
        u32 (__stdcall *stat)(Storage *, StorageStat *, u32);
    } *v;
};

enum {
    STGM_WRITE = 1, STGM_READWRITE = 2, STGM_ACCESS = 3, STGM_EXCLUSIVE = 0x10, STGM_DENY_NONE = 0x40, STGM_SHARE = 0x70,
    STGM_CREATE = 0x1000, STGM_TRANSACTED = 0x10000, STGM_CONVERT = 0x20000, STGM_PRIORITY = 0x40000,
    STGM_DELETEONRELEASE = 0x4000000
};
#define STG_E_UNIMPLEMENTED 0x80030001u
#define E_NO_INTERFACE 0x80004002u

int stg_is_id(const void *iid, u32 first, u32 second, u32 third, u32 fourth);
static inline int stg_is_ole_id(const void *iid, u32 first) { return stg_is_id(iid, first, 0, 0xc0, 0x46000000); }

// storage_store.c: open takes the mode of a compound file. A store with a
// name knows it for Stat; it is NULL for bytes of the caller.
u32 stg_store_file(const u16 *path, u32 mode, int create, StgStore **out);
u32 stg_store_bytes(LockBytes *, StgStore **out);
const u16 *stg_store_name(StgStore *);

// storage_object.c: takes over the store, also in case of an error.
u32 stg_open_root(StgStore *, u32 mode, int create, u32 shift, Storage **out);
