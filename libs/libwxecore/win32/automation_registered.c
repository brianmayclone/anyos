// SPDX-License-Identifier: MIT
#include "automation_registered.h"
#include "typelib_registry.h"
#include <stddef.h>
#include <stdint.h>
extern void *malloc(size_t);
extern void free(void *);
typedef unsigned char Byte;

// Descriptions are kept, because every proxy needs one and reading a library
// starts a worker.
typedef struct {
    Byte iid[16];
    int bytes; // zero if no library describes the interface
    Byte data[];
} KnownInterface;
enum { KNOWN_INTERFACES = 128 };
static KnownInterface *known_interfaces[KNOWN_INTERFACES];

static const KnownInterface *known_interface(const void *iid) {
    for (unsigned i = 0; i < KNOWN_INTERFACES; ++i) {
        KnownInterface *k = __atomic_load_n(&known_interfaces[i], __ATOMIC_ACQUIRE);
        if (!k) break;
        if (!__builtin_memcmp(k->iid, iid, 16)) return k;
    }
    return NULL;
}
static void keep_interface(KnownInterface *k) {
    for (unsigned i = 0; i < KNOWN_INTERFACES; ++i) {
        KnownInterface *none = NULL;
        if (__atomic_compare_exchange_n(&known_interfaces[i], &none, k, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED)) return;
    }
    free(k);
}

// Libraries that described an interface before. An interface with its own proxy
// DLL is registered without a library, but the one of its neighbours has it.
enum { USED_LIBRARIES = 8 };
static void *used_libraries[USED_LIBRARIES];

static void release_library(void *library) { (*(unsigned(__stdcall ***)(void *))library)[2](library); }

// Takes over the reference to the library.
static void keep_library(void *library) {
    uint32_t length, kept_length;
    const void *bytes = wxe_library_bytes(library, &length);
    for (unsigned i = 0; i < USED_LIBRARIES; ++i) {
        void *kept = NULL;
        if (__atomic_compare_exchange_n(&used_libraries[i], &kept, library, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return;
        const void *known = wxe_library_bytes(kept, &kept_length);
        if (kept_length == length && !__builtin_memcmp(known, bytes, length)) break;
    }
    release_library(library);
}

static int read_library(void *library, const void *iid, unsigned op, void *target, unsigned capacity) {
    uint32_t length;
    const void *bytes = wxe_library_bytes(library, &length);
    return wxe_library_metadata(bytes, length, iid, op, target, capacity);
}

static int describe_interface(const void *iid, unsigned op, void *target, unsigned capacity) {
    void *library;
    if (!wxe_load_interface_library(iid, &library)) {
        int n = read_library(library, iid, op, target, capacity);
        if (n) keep_library(library);
        else release_library(library);
        return n;
    }
    for (unsigned i = 0; i < USED_LIBRARIES; ++i) {
        library = __atomic_load_n(&used_libraries[i], __ATOMIC_ACQUIRE);
        int n = library ? read_library(library, iid, op, target, capacity) : 0;
        if (n) return n;
    }
    return 0;
}

int wxe_registered_interface(const void *iid, unsigned op, void *target, unsigned capacity) {
    if (op != 11u) return describe_interface(iid, op, target, capacity); // kept by sta_shape.c
    const KnownInterface *known = known_interface(iid);
    if (known) {
        if ((unsigned)known->bytes > capacity) return 0;
        __builtin_memcpy(target, known->data, (unsigned)known->bytes);
        return known->bytes;
    }
    int n = describe_interface(iid, op, target, capacity);
    KnownInterface *k = malloc(sizeof *k + (unsigned)n);
    if (k) {
        __builtin_memcpy(k->iid, iid, 16);
        k->bytes = n;
        __builtin_memcpy(k->data, target, (unsigned)n);
        keep_interface(k);
    }
    return n;
}
