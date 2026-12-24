// SPDX-License-Identifier: MIT
// OLE compound files ([MS-CFB]): the tree in memory and the file format.
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;

enum { STG_STORAGE = 1, STG_STREAM = 2, STG_ROOT = 5 };
enum { STG_NAME = 32, STG_DEPTH = 200 };
#define STG_E_FILENOTFOUND 0x80030002u
#define STG_E_ACCESSDENIED 0x80030005u
#define STG_E_NOMEM 0x80030008u
#define STG_E_BADPTR 0x80030009u
#define STG_E_INVALIDPARAM 0x80030057u
#define STG_E_FULL 0x80030070u
#define STG_E_EXISTS 0x80030050u
#define STG_E_HEADER 0x800300fbu
#define STG_E_NAME 0x800300fcu
#define STG_E_FLAG 0x800300ffu
#define STG_E_REVERTED 0x80030102u
#define STG_E_CORRUPT 0x80030109u
#define STG_E_READ 0x8003001eu
#define STG_E_WRITE 0x8003001du
#define STG_E_SEEK 0x80030019u

// The bytes of a stream. Copies of a tree share them until one side writes.
typedef struct {
    u32 refs;
    size_t room;
    u8 bytes[];
} StgBytes;

typedef struct StgNode {
    struct StgNode *next, *children, *parent;
    u32 refs;    // The tree and every open object.
    u32 opened;  // Open objects of this element.
    u8 kind, gone;
    u16 name[STG_NAME];
    u8 clsid[16];
    u32 state;
    u64 created, modified;
    u64 size;
    StgBytes *data; // NULL with a size: still in the file, from sector start.
    u32 start;
} StgNode;

// Where a compound file is stored. All functions return an HRESULT.
typedef struct StgStore {
    u32 (*read)(struct StgStore *, u64 at, void *, u32 n, u32 *done);
    u32 (*write)(struct StgStore *, u64 at, const void *, u32 n);
    u32 (*size)(struct StgStore *, u64 *);
    u32 (*resize)(struct StgStore *, u64);
    u32 (*flush)(struct StgStore *);
    void (*close)(struct StgStore *);
} StgStore;

// The parts of an open file that streams are loaded from.
typedef struct {
    StgStore *store;
    u32 shift, sectors, *fat, *minifat, fat_count, minifat_count;
    u64 bytes;
    u8 *mini;
    u64 mini_size;
    u32 mini_start;
} StgFile;

// storage_tree.c
void *stg_alloc(size_t); // zeroed
void stg_free(void *);
StgNode *stg_node(u8 kind, const u16 *name);
void stg_node_release(StgNode *);
void stg_append(StgNode *parent, StgNode *child);
void stg_insert(StgNode *parent, StgNode *child);
void stg_detach(StgNode *);
StgNode *stg_find(StgNode *parent, const u16 *name);
int stg_order(const u16 *a, const u16 *b);
u32 stg_name_length(const u16 *);
u32 stg_copy_children(StgFile *, StgNode *from, StgNode *to);
void stg_clear_children(StgNode *);
u32 stg_resize(StgNode *, u64 size); // The data must be loaded.
u32 stg_unique(StgNode *);

// storage_file.c
u32 stg_file_open(StgFile *, StgStore *, StgNode **root);
void stg_file_close(StgFile *);
u32 stg_load(StgFile *, StgNode *stream);
u32 stg_load_all(StgFile *, StgNode *root);
u32 stg_file_write(StgStore *, StgNode *root, u32 shift);
