// SPDX-License-Identifier: MIT
// Query binary PKCS#7 SignedData and PE attribute certificates in WXE.
// No trust, chain validation, signature verification or authorization is
// implied by a successful query. These APIs only return decoded metadata.
#include "wintrust.h"
#include <bearssl.h>

extern void *malloc(size_t);
extern void free(void *);
extern void *memcpy(void *, const void *, size_t);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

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

_Static_assert(sizeof(SignerInfo) == 17 * sizeof(void *), "CMSG_SIGNER_INFO");

static int error(u32 code) {
    SetLastError(code);
    return 0;
}

// A message and a store can refer to the same immutable certificate set.
// Handles are process-local IDs, never pointers supplied by the caller.
enum { STORE_ENTRIES = 128 };
typedef struct {
    u32 refs, message, store, ready, provider, copies;
    u32 deferred; // stays open until its last context is gone
    u32 count;
    Blob entries[STORE_ENTRIES]; // no data: a deleted one
    uintptr_t key; // of a named store, see cert_named_store.h
    SignedData parsed;
    u8 *bytes;
} Object;
enum { OBJECTS = 512 }; // Programs often leave stores to a garbage collector.
static Object *objects[OBJECTS];
static u32 generation;
static unsigned char busy;
static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

long __stdcall RegCloseKey(uintptr_t);
static void drop(Object *obj) {
    if (!__atomic_sub_fetch(&obj->refs, 1, __ATOMIC_ACQ_REL)) {
        for (u32 i = 0; i < obj->count; ++i) free(obj->entries[i].data);
        if (obj->key) RegCloseKey(obj->key);
        free(obj->bytes);
        free(obj);
    }
}

static int publish(Object *obj, uintptr_t *store, uintptr_t *message, u32 provider) {
    lock();
    for (u32 i = 0; i < OBJECTS; i++) {
        if (objects[i])
            continue;
        u32 token = 0x30000000u | ((++generation & 0x3ffffu) << 10) | i;
        obj->message = message ? token : 0;
        obj->store = store ? token | OBJECTS : 0;
        obj->refs = !!message + !!store;
        obj->ready = obj->bytes ? 1 : 0;
        obj->provider = provider;
        obj->count = obj->copies = obj->deferred = 0;
        obj->key = 0;
        objects[i] = obj;
        unlock();
        if (store)
            *store = token | OBJECTS;
        if (message)
            *message = token;
        return 1;
    }
    unlock();
    free(obj->bytes);
    free(obj);
    return error(NO_MEMORY);
}

static Object *acquire(uintptr_t handle, int store, int close) {
    if (!handle)
        return NULL;
    lock();
    Object *obj = objects[handle & (OBJECTS - 1)];
    if (obj && (store ? obj->store : obj->message) == handle) {
        if (close && store && obj->copies) {
            // The caller drops a reference of its own.
            --obj->copies;
            __atomic_fetch_add(&obj->refs, 1, __ATOMIC_RELAXED);
        } else if (close) {
            if (store)
                obj->store = 0;
            else
                obj->message = 0;
            if (!obj->message && !obj->store)
                objects[handle & (OBJECTS - 1)] = NULL;
        } else {
            __atomic_fetch_add(&obj->refs, 1, __ATOMIC_RELAXED);
        }
    } else
        obj = NULL;
    unlock();
    return obj;
}

int WIN(CryptMsgClose, 4) CryptMsgClose(uintptr_t handle) {
    Object *obj = acquire(handle, 0, 1);
    if (!obj)
        return error(INVALID_HANDLE);
    drop(obj);
    return 1;
}

// A copy is the same handle, which has to be closed once more.
uintptr_t WIN(CertDuplicateStore, 4) CertDuplicateStore(uintptr_t handle) {
    Object *obj = acquire(handle, 1, 0);
    if (!obj) return error(INVALID_HANDLE);
    lock();
    int open = obj->store == handle;
    if (open) ++obj->copies;
    unlock();
    drop(obj);
    return open ? handle : (uintptr_t)error(INVALID_HANDLE);
}

// Every context of a deferred store counts as one more open handle.
static int hold_store(uintptr_t handle) {
    if (!handle) return 0;
    lock();
    Object *obj = objects[handle & (OBJECTS - 1)];
    int held = obj && obj->store == handle && obj->deferred;
    if (held) ++obj->copies;
    unlock();
    return held;
}

int WIN(CertCloseStore, 8) CertCloseStore(uintptr_t handle, u32 flags) {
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
static u32 load_file(const u16 *path, Blob *blob, u32 limit) {
    uintptr_t fd = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (fd == UINTPTR_MAX) {
        u32 code = GetLastError();
        return code ? code : 2;
    }
    int64_t size = 0;
    u32 code = 0;
    if (!GetFileSizeEx(fd, &size) || size < 0)
        code = 30;
    else if (!size)
        code = NO_MATCH;
    else if (size > limit)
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

#include "catalog.h"
#include "catalog_admin.h"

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

// CryptMsgGetParam returns a single caller-owned allocation. Compute the
// size first and place pointers inside that allocation only on a second
// pass. The parsed DER belongs to an immutable, retained message.
typedef struct {
    u8 *base;
    u32 used;
} Buffer;
static void *reserve(Buffer *b, u32 size) {
    const u32 mask = sizeof(void *) - 1;
    u32 pos = (b->used + mask) & ~mask;
    b->used = pos + size;
    return b->base ? b->base + pos : NULL;
}

static void put_blob(Buffer *b, Blob *out, Bytes bytes, int reverse) {
    u8 *p = bytes.n ? reserve(b, bytes.n) : NULL;
    if (out) {
        out->count = bytes.n;
        out->data = p;
        for (u32 i = 0; i < bytes.n; i++)
            p[i] = bytes.p[reverse ? bytes.n - i - 1 : i];
    }
}

static u32 number(char *out, u32 n) {
    u32 i = n >= 10 ? number(out, n / 10) : 0;
    out[i] = '0' + n % 10;
    return i + 1;
}

// Each OID has at most 128 encoded bytes. A single byte can expand to
// at most three decimal digits and a separator.
static char *put_oid(Buffer *b, Bytes id) {
    char text[520];
    u32 n = 0, v = 0;
    for (u32 i = 0; i < id.n; i++) {
        v = (v << 7) | (id.p[i] & 127);
        if (id.p[i] & 128)
            continue;
        if (!n) {
            unsigned first = v < 80 ? v / 40 : 2;
            text[n++] = '0' + first;
            v -= first * 40;
        }
        text[n++] = '.';
        n += number(text + n, v);
        v = 0;
    }
    text[n++] = 0;
    char *result = reserve(b, n);
    if (result)
        memcpy(result, text, n);
    return result;
}

static void put_algorithm(Buffer *b, Algorithm *out, Bytes fields) {
    Bytes id;
    oid(&fields, &id);
    char *name = put_oid(b, id);
    if (out)
        out->id = name;
    put_blob(b, out ? &out->parameters : NULL, fields, 0);
}

static u32 count_fields(Bytes fields) {
    u32 count = 0;
    while (fields.n && der(&fields, fields.p[0], NULL, NULL))
        count++;
    return count;
}

static void put_attributes(Buffer *b, Attributes *out, Bytes fields) {
    u32 count = count_fields(fields);
    Attribute *list = count ? reserve(b, count * sizeof *list) : NULL;
    if (out) {
        out->count = count;
        out->list = list;
    }
    for (u32 i = 0; i < count; i++) {
        Bytes id, values;
        attribute(&fields, &id, &values);
        char *name = put_oid(b, id);
        u32 items = count_fields(values);
        Blob *array = reserve(b, items * sizeof *array);
        if (list)
            list[i] = (Attribute){name, items, array};
        for (u32 j = 0; j < items; j++) {
            Bytes value;
            der(&values, values.p[0], NULL, &value);
            put_blob(b, array ? &array[j] : NULL, value, 0);
        }
    }
}

static void put_signer(Buffer *b, const Signer *s) {
    SignerInfo *out = reserve(b, sizeof *out);
    if (out)
        out->version = s->version;
    put_blob(b, out ? &out->issuer : NULL, s->issuer, 0);
    put_blob(b, out ? &out->serial : NULL, s->serial, 1);
    put_algorithm(b, out ? &out->digest : NULL, s->digest);
    put_algorithm(b, out ? &out->encryption : NULL, s->encryption);
    put_blob(b, out ? &out->hash : NULL, s->hash, 0);
    put_attributes(b, out ? &out->authenticated : NULL, s->attributes);
    put_attributes(b, out ? &out->unauthenticated : NULL, s->unauthenticated);
}

typedef struct {
    char *id;
    u32 critical;
    Blob value;
} Extension;
typedef struct {
    Blob bytes;
    u32 unused;
} BitBlob;
typedef struct {
    u32 version;
    Blob serial;
    Algorithm signature;
    Blob issuer;
    WxeFileTime start, end;
    Blob subject;
    Algorithm key;
    BitBlob bits, issuer_id, subject_id;
    u32 count;
    Extension *extensions;
} CertInfo;
_Static_assert(sizeof(CertInfo) == (sizeof(void *) == 4 ? 112 : 208), "CERT_INFO");

// Marshal v3 metadata for verified signatures and read-only store contexts.
// Put every referenced buffer inside the provider allocation.
static int put_certificate(Buffer *b, WxeCertContext *context, const AuthCertificate *cert) {
    Bytes key = cert->public_key, alg, bits;
    if (!algorithm(&key, &alg) || !der(&key, 3, &bits, NULL) || key.n || bits.n < 2 || *bits.p)
        return 0;
    u8 *der_bytes = reserve(b, cert->encoded.n);
    CertInfo *info = reserve(b, sizeof *info);
    if (info) {
        memcpy(der_bytes, cert->encoded.p, cert->encoded.n);
        *context = (WxeCertContext){1, der_bytes, cert->encoded.n, info, NULL};
        info->version = 2;
        if (!wxe_auth_time(cert->start, &info->start) || !wxe_auth_time(cert->end, &info->end))
            return 0;
    }
    put_blob(b, info ? &info->serial : NULL, cert->serial, 1);
    put_algorithm(b, info ? &info->signature : NULL, cert->algorithm);
    put_blob(b, info ? &info->issuer : NULL, cert->issuer, 0);
    put_blob(b, info ? &info->subject : NULL, cert->subject, 0);
    put_algorithm(b, info ? &info->key : NULL, alg);
    put_blob(b, info ? &info->bits.bytes : NULL, (Bytes){bits.p + 1, bits.n - 1}, 0);
    Bytes extensions = cert->extensions;
    u32 count = count_fields(extensions);
    Extension *list = reserve(b, count * sizeof *list);
    if (info) {
        info->count = count;
        info->extensions = list;
    }
    for (u32 i = 0; i < count; i++) {
        Bytes ext, id, value;
        if (!der(&extensions, 0x30, &ext, NULL) || !oid(&ext, &id))
            return 0;
        int critical = ext.n && *ext.p == 1;
        if ((critical && !der(&ext, 1, NULL, NULL)) || !der(&ext, 4, &value, NULL) || ext.n)
            return 0;
        char *name = put_oid(b, id);
        if (list) {
            list[i].id = name;
            list[i].critical = critical;
        }
        put_blob(b, list ? &list[i].value : NULL, value, 0);
    }
    return !extensions.n;
}

#include "cert_store.h"
uintptr_t WIN(CertOpenSystemStoreW, 8) CertOpenSystemStoreW(uintptr_t provider, const u16 *name) {
    return CertOpenStore(10, 0, provider, 1u << 16, name); // of the current user
}
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
uintptr_t WIN(CertOpenSystemStoreA, 8) CertOpenSystemStoreA(uintptr_t provider, const char *name) {
    u16 wide[260];
    if (!name || !MultiByteToWideChar(0, 0, name, -1, wide, 260)) {
        SetLastError(87);
        return 0;
    }
    return CertOpenSystemStoreW(provider, wide);
}

u32 wxe_auth_records(const AuthCertificate *const chain[3], const Signer *signer,
                     WxeCertContext *contexts, u8 *buffer) {
    Buffer out = {buffer, 0};
    put_signer(&out, signer);
    for (u32 i = 0; i < 3; i++)
        if (!put_certificate(&out, contexts ? contexts + i : NULL, chain[i]))
            return 0;
    return out.used;
}

static u32 parameter(const SignedData *info, u32 param, u32 index, Buffer *out) {
    Bytes src = {0};
    u32 scalar;
    switch (param) {
    case 1:
        scalar = 2;
        break; // CMSG_SIGNED
    case 5:
        scalar = info->signer_count;
        break;
    case 11:
        scalar = info->certificate_count;
        break;
    case 30:
        scalar = info->version;
        break;
    case 29:
        src = info->encoded;
        break;
    case 2: { // CMSG_CONTENT_PARAM: an octet string without its header, anything else as it is
        Bytes wrapped = info->content, inner, octets;
        if (wrapped.n && der(&wrapped, 0xa0, &inner, NULL)) {
            Bytes all = inner;
            src = der(&inner, 4, &octets, NULL) && !inner.n ? octets : all;
        }
        if (!src.n) return 0;
        break;
    }
    case 4: // CMSG_INNER_CONTENT_TYPE_PARAM
        put_oid(out, info->content_id);
        return 0;
    case 7: { // CMSG_SIGNER_CERT_INFO_PARAM
        if (index >= info->signer_count) return BAD_INDEX;
        Bytes signers = info->signers;
        Signer signer;
        for (u32 i = 0; i <= index; i++)
            if (!signer_info(&signers, &signer)) return BAD_MSG;
        CertInfo *cert = reserve(out, sizeof *cert);
        if (cert) *cert = (CertInfo){0};
        put_blob(out, cert ? &cert->serial : NULL, signer.serial, 1);
        put_blob(out, cert ? &cert->issuer : NULL, signer.issuer, 0);
        return 0;
    }
    case 12: {
        if (index >= info->certificate_count)
            return BAD_INDEX;
        Bytes certs = info->certificates;
        for (u32 i = 0; i <= index;)
            if (der(&certs, 0x30, NULL, &src)) i++;
            else der(&certs, certs.p[0], NULL, NULL);
        break;
    }
    case 6:
    case 8:
    case 9:
    case 10:
    case 28: {
        if (index >= info->signer_count)
            return BAD_INDEX;
        Bytes signers = info->signers;
        for (u32 i = 0; i <= index; i++)
            der(&signers, 0x30, NULL, &src);
        if (param == 28)
            break;
        Signer signer;
        if (!signer_info(&src, &signer))
            return BAD_MSG;
        if (param == 6)
            put_signer(out, &signer);
        else if (param == 8)
            put_algorithm(out, reserve(out, sizeof(Algorithm)), signer.digest);
        else
            put_attributes(out, reserve(out, sizeof(Attributes)),
                           param == 9 ? signer.attributes : signer.unauthenticated);
        return 0;
    }
    default:
        return BAD_TYPE;
    }
    if (!src.p)
        src = (Bytes){(const u8 *)&scalar, sizeof scalar};
    u8 *target = reserve(out, src.n);
    if (target)
        memcpy(target, src.p, src.n);
    return 0;
}

int WIN(CryptMsgGetParam, 20) CryptMsgGetParam(uintptr_t handle, u32 param, u32 index, void *buffer, u32 *size) {
    if (!size)
        return error(BAD_ARGUMENT);
    Object *obj = acquire(handle, 0, 0);
    if (!obj)
        return error(INVALID_HANDLE);
    Buffer probe = {NULL, 0};
    u32 code = __atomic_load_n(&obj->ready, __ATOMIC_ACQUIRE) == 1
                   ? parameter(&obj->parsed, param, index, &probe)
                   : BAD_MSG;
    if (!code) {
        if (buffer) {
            if (*size < probe.used)
                code = MORE_DATA;
            else {
                Buffer output = {buffer, 0};
                code = parameter(&obj->parsed, param, index, &output);
            }
        }
        *size = probe.used;
    }
    drop(obj);
    return code ? error(code) : 1;
}

// Both attached and detached messages carry signer metadata in the first
// finalized PKCS#7 block. This reader exposes that block only. It does not
// consume detached content or compute/verify a digest.
uintptr_t WIN(CryptMsgOpenToDecode, 24)
    CryptMsgOpenToDecode(u32 encoding, u32 flags, u32 type, uintptr_t provider, void *recipient, void *stream) {
    if (!(encoding & 0x10000) || (type && type != 2))
        return error(BAD_ARGUMENT);
    if ((flags & ~4u) || provider || recipient || stream) // CMSG_DETACHED_FLAG
        return error(50);
    Object *obj = malloc(sizeof *obj);
    if (!obj)
        return error(NO_MEMORY);
    obj->bytes = NULL;
    uintptr_t handle;
    return publish(obj, NULL, &handle, 0) ? handle : 0;
}

int WIN(CryptMsgUpdate, 16) CryptMsgUpdate(uintptr_t handle, const u8 *data, u32 length, int final) {
    if (!final)
        return error(50);
    if (!data || !length || length > ENCODED_LIMIT)
        return error(BAD_ARGUMENT);
    Object *obj = acquire(handle, 0, 0);
    if (!obj)
        return error(INVALID_HANDLE);
    u32 state = 0;
    int ok = 0;
    if (!__atomic_compare_exchange_n(&obj->ready, &state, 2, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED))
        error(BAD_MSG);
    else {
        SignedData info;
        if (!signed_data((Bytes){data, length}, 0, &info))
            error(BAD_MSG);
        else
            ok = save(obj, &info, 0);
        __atomic_store_n(&obj->ready, ok ? 1 : 0, __ATOMIC_RELEASE);
    }
    drop(obj);
    return ok;
}

// SPC_SP_OPUS_INFO is an optional program name followed by up to two
// optional links. First validate all encoded lengths, then build the Win32
// structures and pointed-to data in the caller's single output buffer.
typedef struct {
    u32 choice;
    union {
        u16 *text;
        struct {
            u8 class_id[16];
            Blob data;
        } moniker;
    };
} SpcLink;
typedef struct {
    u16 *program;
    SpcLink *links[2];
} SpcOpus;
_Static_assert(sizeof(SpcOpus) == 3 * sizeof(void *) &&
               sizeof(SpcLink) == (sizeof(void *) == 4 ? 28 : 40), "SPC_SP_OPUS_INFO");

typedef struct {
    Bytes data, class_id;
    u32 width, choice;
} SpcValue;

// SpcString is a choice of an implicit BMPString (big endian) or IA5String.
static int spc_string(Bytes value, SpcValue *out) {
    if (!value.n || (value.p[0] != 0x80 && value.p[0] != 0x81))
        return 0;
    out->width = value.p[0] == 0x80 ? 2 : 1;
    if (!der(&value, value.p[0], &out->data, NULL) || value.n || out->data.n % out->width)
        return 0;
    for (u32 i = 0; i < out->data.n; i += out->width) {
        u8 c = out->data.p[i];
        if (out->width == 1 ? c > 127 : (c >= 0xd8 && c <= 0xdf))
            return 0;
    }
    return 1;
}

static int spc_link(Bytes value, SpcValue *out) {
    Bytes item;
    if (!value.n)
        return 0;
    u8 tag = value.p[0];
    if (!der(&value, tag, &item, NULL) || value.n)
        return 0;
    if (tag == 0x80) { // URL, implicit IA5String
        out->choice = 1;
        out->width = 1;
        out->data = item;
        for (u32 i = 0; i < item.n; i++)
            if (item.p[i] > 127)
                return 0;
        return 1;
    }
    if (tag == 0xa1) { // Serialized moniker, never instantiated
        out->choice = 2;
        return der(&item, 4, &out->class_id, NULL) && out->class_id.n == 16 &&
               der(&item, 4, &out->data, NULL) && !item.n;
    }
    out->choice = 3; // File name, explicit SpcString
    return tag == 0xa2 && spc_string(item, out);
}

static u16 *put_spc_text(Buffer *b, const SpcValue *v) {
    u32 n = v->data.n / v->width;
    u16 *p = reserve(b, (n + 1) * sizeof *p);
    if (p) {
        const u8 *s = v->data.p;
        for (u32 i = 0; i < n; i++)
            p[i] = v->width == 1 ? s[i] : ((u16)s[2 * i] << 8) | s[2 * i + 1];
        p[n] = 0;
    }
    return p;
}

static void put_opus(Buffer *b, const SpcValue fields[3]) {
    SpcOpus *out = reserve(b, sizeof *out);
    u16 *program = fields[0].width ? put_spc_text(b, fields) : NULL;
    if (out)
        *out = (SpcOpus){program, {NULL, NULL}};
    for (u32 i = 1; i < 3; i++) {
        const SpcValue *v = &fields[i];
        if (!v->choice)
            continue;
        SpcLink *link = reserve(b, sizeof *link);
        if (link) {
            out->links[i - 1] = link;
            link->choice = v->choice;
        }
        if (v->choice == 2) {
            if (link)
                memcpy(link->moniker.class_id, v->class_id.p, 16);
            put_blob(b, link ? &link->moniker.data : NULL, v->data, 0);
        } else {
            u16 *text = put_spc_text(b, v);
            if (link)
                link->text = text;
        }
    }
}

static int opus_type(const char *type) {
    static const char id[] = "1.3.6.1.4.1.311.2.1.12";
    if ((uintptr_t)type <= 0xffff)
        return (uintptr_t)type == 2007; // SPC_SP_OPUS_INFO_STRUCT
    for (u32 i = 0; i < sizeof id; i++)
        if (type[i] != id[i])
            return 0;
    return 1;
}


typedef struct {
    u16 *dst;
    u32 cap, count;
} Text;

static void append(Text *t, u16 c) {
    if (t->dst && t->count < t->cap)
        t->dst[t->count] = c;
    t->count++;
}
static void ascii(Text *t, const char *s) {
    while (*s)
        append(t, *s++);
}

static const char *x500_key(Bytes id) {
    static const u8 mail[] = {42, 134, 72, 134, 247, 13, 1, 9, 1};
    static const u8 dc[] = {9, 146, 38, 137, 147, 242, 44, 100, 1, 25};
    if (equals_oid(id, mail, sizeof mail))
        return "E";
    if (equals_oid(id, dc, sizeof dc))
        return "DC";
    if (id.n != 3 || id.p[0] != 85 || id.p[1] != 4)
        return NULL;
    switch (id.p[2]) {
    case 3:
        return "CN";
    case 4:
        return "SN";
    case 5:
        return "SERIALNUMBER";
    case 6:
        return "C";
    case 7:
        return "L";
    case 8:
        return "S";
    case 9:
        return "STREET";
    case 10:
        return "O";
    case 11:
        return "OU";
    case 12:
        return "T";
    case 42:
        return "G";
    default:
        return NULL;
    }
}

static int rdn_value(Text *out, u32 flags, u8 tag, Bytes value) {
    if (!value.n || value.n > 65536)
        return 0;
    u16 *text = malloc(value.n * 2);
    if (!text)
        return 0;
    unsigned n = 0;
    if (tag == 0x1e && !(value.n & 1)) {
        for (u32 i = 0; i < value.n; i += 2)
            text[n++] = ((u16)value.p[i] << 8) | value.p[i + 1];
    } else if (tag == 0x13 || tag == 0x16 || tag == 0x0c || tag == 0x12) {
        n = MultiByteToWideChar(65001, 8, (const char *)value.p, value.n, text, value.n);
    }
    if (!n) {
        free(text);
        return 0;
    }
    int quote = text[0] <= 32 || text[n - 1] <= 32;
    for (unsigned i = 0; i < n; i++) {
        if (!text[i]) {
            free(text);
            return 0;
        }
        const char *special = ",+=\"\r\n<>#;";
        while (*special)
            if (text[i] == *special++)
                quote = 1;
    }
    if (flags & 0x10000000u)
        quote = 0;
    if (quote)
        append(out, '"');
    for (unsigned i = 0; i < n; i++) {
        if (quote && text[i] == '"')
            append(out, '"');
        append(out, text[i]);
    }
    if (quote)
        append(out, '"');
    free(text);
    return 1;
}

static int rdn(Text *out, u32 flags, Bytes set) {
    if (!set.n)
        return 0;
    while (set.n) {
        Bytes pair, id, value;
        if (!der(&set, 0x30, &pair, NULL) || !oid(&pair, &id) || !pair.n)
            return 0;
        u8 tag = *pair.p;
        if (!der(&pair, tag, &value, NULL) || pair.n)
            return 0;
        u32 mode = flags & 255;
        if (mode != 1) {
            const char *key = mode == 3 ? x500_key(id) : NULL;
            if (key)
                ascii(out, key);
            else {
                if (mode == 3)
                    ascii(out, "OID.");
                u8 dotted[520];
                Buffer b = {dotted, 0};
                ascii(out, put_oid(&b, id));
            }
            append(out, '=');
        }
        if (!rdn_value(out, flags, tag, value))
            return 0;
        if (set.n)
            ascii(out, flags & 0x20000000u ? " " : " + ");
    }
    return 1;
}

u32 WIN(CertNameToStrW, 20)
    CertNameToStrW(u32 encoding, const Blob *name, u32 flags, u16 *buffer, u32 capacity) {
    if (!(encoding & 1) || !name || !name->data || name->count > 65536 || (flags & 255) < 1 ||
        (flags & 255) > 3 || (flags & ~0x7a0000ffu))
        return error(BAD_ARGUMENT);
    Bytes fields = {name->data, name->count}, list, sets[128];
    if (!der(&fields, 0x30, &list, NULL) || fields.n)
        return error(BAD_MSG);
    unsigned count = 0;
    while (list.n) {
        if (count == 128 || !der(&list, 0x31, &sets[count++], NULL))
            return error(BAD_MSG);
    }
    Text text = {buffer, capacity, 0};
    for (unsigned i = 0; i < count; i++) {
        if (i)
            ascii(&text, flags & 0x08000000u ? "\r\n" : flags & 0x40000000u ? "; " : ", ");
        if (!rdn(&text, flags, sets[flags & 0x02000000u ? count - 1 - i : i])) {
            if (buffer && capacity)
                buffer[0] = 0;
            return error(BAD_MSG);
        }
    }
    append(&text, 0);
    if (buffer && capacity && text.count > capacity) {
        buffer[capacity - 1] = 0;
        return capacity;
    }
    return text.count;
}

// ---- Hash of an encoded SubjectPublicKeyInfo
typedef struct {
    Algorithm algorithm;
    Blob key;
    u32 unused_bits;
} PublicKey;
static u8 *der_head(u8 *out, u8 tag, u32 n) {
    *out++ = tag;
    if (n > 0xffff) *out++ = 0x83, *out++ = (u8)(n >> 16), *out++ = (u8)(n >> 8);
    else if (n > 0xff) *out++ = 0x82, *out++ = (u8)(n >> 8);
    else if (n > 0x7f) *out++ = 0x81;
    *out++ = (u8)n;
    return out;
}
static u32 der_length(u32 n) { return n + (n > 0xffff ? 5 : n > 0xff ? 4 : n > 0x7f ? 3 : 2); }
// The dotted text of an object identifier as its content bytes, 0 if invalid.
static u32 parse_oid(const char *text, u8 *out, u32 room) {
    u32 used = 0, first = 0;
    for (u32 part = 0;; ++part) {
        u32 value = 0, digits = 0;
        for (; *text >= '0' && *text <= '9'; ++text, ++digits) {
            if (value > 0x0fffffff) return 0;
            value = value * 10 + (u32)(*text - '0');
        }
        if (!digits || (*text && *text != '.')) return 0;
        if (!part) {
            if (value > 2) return 0;
            first = value;
        } else {
            if (part == 1) {
                if (first < 2 && value > 39) return 0;
                value += first * 40;
            }
            u32 septets = 1;
            while (septets < 5 && value >> (7 * septets)) ++septets;
            if (used + septets > room) return 0;
            while (septets--) out[used++] = (u8)((value >> (7 * septets) & 127) | (septets ? 128 : 0));
        }
        if (!*text) return part ? used : 0;
        ++text;
    }
}

int WIN(CryptHashPublicKeyInfo, 28)
    CryptHashPublicKeyInfo(uintptr_t provider, u32 algorithm, u32 flags, u32 encoding,
                           const PublicKey *info, u8 *hash, u32 *size) {
    (void)provider; // It would only choose who computes the same result.
    if (!info || !size || !info->algorithm.id || flags || !(encoding & 1) ||
        info->key.count > ENCODED_LIMIT || info->algorithm.parameters.count > 0xffff || info->unused_bits > 7) {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    if (!algorithm) algorithm = 0x8003;
    u32 length = algorithm == 0x8003 ? 16 : algorithm == 0x8004 ? 20 : algorithm == 0x800c ? 32 : 0;
    if (!length) {
        SetLastError(0x80090008u); // NTE_BAD_ALGID
        return 0;
    }
    u32 room = *size;
    *size = length;
    if (!hash) return 1;
    if (room < length) {
        SetLastError(MORE_DATA);
        return 0;
    }
    u8 id[64];
    static const u8 null[] = {5, 0};
    u32 id_length = parse_oid(info->algorithm.id, id, sizeof id);
    Blob parameters = info->algorithm.parameters;
    if (!parameters.count) parameters = (Blob){sizeof null, (u8 *)null};
    u32 inner = der_length(id_length) + parameters.count, bits = info->key.count + 1;
    u32 body = der_length(inner) + der_length(bits);
    u8 *encoded = id_length ? malloc(der_length(body)) : NULL;
    if (!encoded) {
        SetLastError(id_length ? NO_MEMORY : BAD_ARGUMENT);
        return 0;
    }
    u8 *p = der_head(encoded, 0x30, body);
    p = der_head(p, 0x30, inner);
    p = der_head(p, 6, id_length);
    memcpy(p, id, id_length);
    p += id_length;
    memcpy(p, parameters.data, parameters.count);
    p = der_head(p + parameters.count, 3, bits);
    *p++ = (u8)info->unused_bits;
    memcpy(p, info->key.data, info->key.count);
    const br_hash_class *kind = length == 16 ? &br_md5_vtable : length == 20 ? &br_sha1_vtable : &br_sha256_vtable;
    br_hash_compat_context context;
    kind->init(&context.vtable);
    kind->update(&context.vtable, encoded, der_length(body));
    kind->out(&context.vtable, hash);
    free(encoded);
    return 1;
}

int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
void *__stdcall LocalAlloc(u32, size_t);
void *__stdcall LocalFree(void *);
#include "cert_query.h"
#include "cert_name.h"
#include "cms_verify.h"

int WIN(CryptDecodeObject, 28)
    CryptDecodeObject(u32 encoding, const char *type, const u8 *data, u32 count, u32 flags,
                      void *buffer, u32 *size) {
    if (!size || !type || !data || !count || count > ENCODED_LIMIT)
        return error(BAD_ARGUMENT);
    u32 kind = decoder(type);
    if (!(encoding & ENCODING) || (!kind && !opus_type(type)))
        return error(2); // No decoder registered for this type.
    if (flags & ~15u)
        return error(50);
    if (kind) {
        Buffer probe = {NULL, 0};
        if (!put_decoded(&probe, kind, (Bytes){data, count})) return error(ASN1_CORRUPT);
        u32 room = *size;
        *size = probe.used;
        if (!buffer) return 1;
        if (room < probe.used) return error(MORE_DATA);
        Buffer output = {buffer, 0};
        return put_decoded(&output, kind, (Bytes){data, count});
    }
    const u32 corrupt = 0x80093103; // CRYPT_E_ASN1_CORRUPT
    Bytes input = {data, count}, sequence;
    if (!der(&input, 0x30, &sequence, NULL) || input.n)
        return error(corrupt);
    SpcValue fields[3] = {0};
    for (u32 i = 0; i < 3 && sequence.n; i++) {
        if (sequence.p[0] != 0xa0 + i)
            continue;
        Bytes value;
        if (!der(&sequence, 0xa0 + i, &value, NULL) ||
            !(i ? spc_link(value, &fields[i]) : spc_string(value, &fields[i])))
            return error(corrupt);
    }
    if (sequence.n)
        return error(corrupt);
    Buffer probe = {NULL, 0};
    put_opus(&probe, fields);
    if (buffer && *size < probe.used) {
        *size = probe.used;
        return error(MORE_DATA);
    }
    if (buffer) {
        Buffer output = {buffer, 0};
        put_opus(&output, fields);
    }
    *size = probe.used;
    return 1;
}
typedef struct { u32 size; void *(__stdcall *alloc)(size_t); void(__stdcall *free)(void *); } DecodeMemory;
int WIN(CryptDecodeObjectEx, 32)
    CryptDecodeObjectEx(u32 encoding, const char *type, const u8 *data, u32 count, u32 flags,
                        const DecodeMemory *memory, void *buffer, u32 *size) {
    const u32 own = flags & 0x8000; // CRYPT_DECODE_ALLOC_FLAG
    if (!own) return CryptDecodeObject(encoding, type, data, count, flags, buffer, size);
    if (!buffer || !size) return error(BAD_ARGUMENT);
    void **out = buffer;
    *out = NULL;
    if (!CryptDecodeObject(encoding, type, data, count, flags & ~own, NULL, size)) return 0;
    void *room = memory && memory->alloc ? memory->alloc(*size) : LocalAlloc(0, *size);
    if (!room) return error(8);
    if (!CryptDecodeObject(encoding, type, data, count, flags & ~own, room, size)) {
        if (memory && memory->free) memory->free(room);
        else LocalFree(room);
        return 0;
    }
    *out = room;
    return 1;
}
