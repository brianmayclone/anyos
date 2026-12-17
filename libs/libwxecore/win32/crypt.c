// SPDX-License-Identifier: MIT
// Query binary PKCS#7 SignedData and PE attribute certificates in WXE.
// No trust, chain validation, signature verification or authorization is
// implied by a successful query. These APIs only return decoded metadata.
#include "runtime.h"
#include "signed_data.h"

extern void *malloc(size_t);
extern void free(void *);
extern void *memcpy(void *, const void *, size_t);
extern int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
extern int __stdcall CloseHandle(u32);
extern u32 __stdcall GetLastError(void);

enum {
    FILE_OBJECT = 1,
    BLOB_OBJECT = 2,
    SIGNED = 8,
    EMBEDDED = 10,
    BINARY = 1,
    ENCODING = 0x10001,
    ENCODED_LIMIT = 16 * 1024 * 1024,
    BAD_ARGUMENT = 87,
    INVALID_HANDLE = 6,
    NO_MEMORY = 8,
    MORE_DATA = 234,
    NO_MATCH = 0x80092009u,
    BAD_MSG = 0x8009200du,
    BAD_INDEX = 0x80091008u,
    BAD_TYPE = 0x80091004u,
    UNKNOWN_TYPE = 0x80091007u
};

typedef struct {
    u32 count;
    u8 *data;
} Blob;
typedef struct {
    char *id;
    Blob parameters;
} Algorithm;
typedef struct {
    char *id;
    u32 count;
    Blob *values;
} Attribute;
typedef struct {
    u32 count;
    Attribute *list;
} Attributes;
typedef struct {
    u32 version;
    Blob issuer, serial;
    Algorithm digest, encryption;
    Blob hash;
    Attributes authenticated, unauthenticated;
} SignerInfo;

_Static_assert(sizeof(SignerInfo) == 68, "CMSG_SIGNER_INFO32");

static int error(u32 code) {
    SetLastError(code);
    return 0;
}

// A message and a store can refer to the same immutable certificate set.
// Handles are process-local IDs, never pointers supplied by the caller.
typedef struct {
    u32 refs, message, store;
    SignedData parsed;
    u8 *bytes;
} Object;
static Object *objects[64];
static u32 generation;
static unsigned char busy;
static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

static void drop(Object *obj) {
    if (!__atomic_sub_fetch(&obj->refs, 1, __ATOMIC_ACQ_REL)) {
        free(obj->bytes);
        free(obj);
    }
}

static int publish(Object *obj, u32 *store, u32 *message) {
    lock();
    for (u32 i = 0; i < 64; i++) {
        if (objects[i])
            continue;
        u32 token = 0x30000000u | ((++generation & 0x1fffffu) << 7) | i;
        obj->message = message ? token : 0;
        obj->store = store ? token | 64u : 0;
        obj->refs = !!message + !!store;
        objects[i] = obj;
        unlock();
        if (store)
            *store = token | 64u;
        if (message)
            *message = token;
        return 1;
    }
    unlock();
    free(obj->bytes);
    free(obj);
    return error(NO_MEMORY);
}

static Object *acquire(u32 handle, int store, int close) {
    if (!handle)
        return NULL;
    lock();
    Object *obj = objects[handle & 63];
    if (obj && (store ? obj->store : obj->message) == handle) {
        if (close) {
            if (store)
                obj->store = 0;
            else
                obj->message = 0;
            if (!obj->message && !obj->store)
                objects[handle & 63] = NULL;
        } else {
            __atomic_fetch_add(&obj->refs, 1, __ATOMIC_RELAXED);
        }
    } else
        obj = NULL;
    unlock();
    return obj;
}

int WIN(CryptMsgClose, 4) CryptMsgClose(u32 handle) {
    Object *obj = acquire(handle, 0, 1);
    if (!obj)
        return error(INVALID_HANDLE);
    drop(obj);
    return 1;
}

int WIN(CertCloseStore, 8) CertCloseStore(u32 handle, u32 flags) {
    if (flags & ~3u)
        return error(BAD_ARGUMENT);
    Object *obj = acquire(handle, 1, 1);
    if (!obj)
        return error(INVALID_HANDLE);
    drop(obj);
    return 1;
}

// Use WXE's existing Win32 OPEN_EXISTING and synchronous file calls.
// Parse the file image on disk, never the executable mapped in memory.
static u32 load_file(const u16 *path, Blob *blob) {
    u32 fd = wxe_call8(0x106, U(path), 0x80000000u, 1, 0, 3, 0, 0, 0);
    if (fd == UINT32_MAX) {
        u32 code = GetLastError();
        return code ? code : 2;
    }
    uint64_t size = 0;
    u32 code = 0;
    if (!wxe_call(0x109, fd, U(&size), 0, 0))
        code = 30;
    else if (!size)
        code = NO_MATCH;
    else if (size > 128 * 1024 * 1024u)
        code = 223;
    else if (!(blob->data = malloc((u32)size)))
        code = NO_MEMORY;
    else {
        blob->count = (u32)size;
        for (u32 pos = 0; pos < blob->count;) {
            u32 got = 0, n = blob->count - pos;
            if (n > 65536)
                n = 65536;
            if (!ReadFile(fd, blob->data + pos, n, &got, NULL) || !got || got > n) {
                code = 30;
                break;
            }
            pos += got;
        }
    }
    CloseHandle(fd);
    return code;
}

static int save(Object *obj, const SignedData *info, int embedded) {
    if (info->encoded.n > ENCODED_LIMIT)
        return error(223);
    obj->bytes = malloc(info->encoded.n);
    if (!obj->bytes)
        return error(NO_MEMORY);
    memcpy(obj->bytes, info->encoded.p, info->encoded.n);
    // Rebase slices onto our private copy. A caller may immediately
    // release or modify the original query blob after this call.
    if (!signed_data((Bytes){obj->bytes, info->encoded.n}, embedded, &obj->parsed)) {
        free(obj->bytes);
        obj->bytes = NULL;
        return error(BAD_MSG);
    }
    return 1;
}

int WIN(CryptQueryObject, 44) CryptQueryObject(u32 object_type, const void *input, u32 requested_content,
                                               u32 requested_format, u32 flags, u32 *encoding, u32 *content,
                                               u32 *format, u32 *store, u32 *message, const void **context) {
    if (store)
        *store = 0;
    if (message)
        *message = 0;
    if (context)
        *context = NULL;
    if (!input || (object_type != FILE_OBJECT && object_type != BLOB_OBJECT) || flags ||
        (store && store == message))
        return error(BAD_ARGUMENT);
    if (!(requested_format & (1u << BINARY)) || !(requested_content & ((1u << SIGNED) | (1u << EMBEDDED))))
        return error(NO_MATCH);
    Blob file = {0, NULL};
    const Blob *source = input;
    if (object_type == FILE_OBJECT) {
        u32 code = load_file(input, &file);
        if (code) {
            free(file.data);
            return error(code);
        }
        source = &file;
    }
    u32 kind = 0;
    SignedData info;
    if (source->data && source->count) {
        Bytes bytes = {source->data, source->count};
        if ((requested_content & (1u << EMBEDDED)) && pe_signed_data(bytes, &info))
            kind = EMBEDDED;
        else if ((requested_content & (1u << SIGNED)) && signed_data(bytes, 0, &info))
            kind = SIGNED;
    }
    Object *obj = NULL;
    if (kind && (store || message)) {
        obj = malloc(sizeof *obj);
        if (!obj || !save(obj, &info, kind == EMBEDDED)) {
            free(file.data);
            if (!obj)
                return error(NO_MEMORY);
            free(obj);
            return 0;
        }
    }
    free(file.data);
    if (!kind)
        return error(NO_MATCH);
    if (obj && !publish(obj, store, message))
        return 0;
    if (encoding)
        *encoding = ENCODING;
    if (content)
        *content = kind;
    if (format)
        *format = BINARY;
    return 1;
}
