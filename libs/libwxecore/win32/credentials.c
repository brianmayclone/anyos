// SPDX-License-Identifier: MIT
// Data protection (CryptProtectData) and the credential store. The kernel
// supplies a key per user, because all users share the Windows drive. A
// sealed block is AES-256-CTR with an HMAC-SHA256 over everything before it.
#include "dispatcher.h"
#include <bearssl.h>
typedef uint8_t u8;
DISPATCH_IMPORT u32 WxeUserKey(void *, u32);
DISPATCH_IMPORT u32 WxeCurrentPrincipal(u32 *);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT uintptr_t CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int FlushFileBuffers(uintptr_t);
DISPATCH_IMPORT int GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT int DeleteFileW(const u16 *);
DISPATCH_IMPORT int CreateDirectoryW(const u16 *, void *);
DISPATCH_IMPORT uintptr_t FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int FindClose(uintptr_t);
DISPATCH_IMPORT void GetSystemTimeAsFileTime(u32 *);
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
void *LocalAlloc(u32, size_t);
DISPATCH_IMPORT void *LocalFree(void *);
u16 *CharUpperW(u16 *);
int SHGetFolderPathW(uintptr_t, int, uintptr_t, u32, u16 *);
uint8_t SystemFunction036(void *, u32);
extern void *memcpy(void *, const void *, size_t);
#define API __declspec(dllexport) int

static void *take(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void give(void *p) {
    if (p) HeapFree(GetProcessHeap(), 0, p);
}
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static void wipe(void *p, size_t n) {
    for (volatile u8 *b = p; n--;) *b++ = 0;
}
static u32 units(const u16 *s) {
    u32 n = 0;
    while (s && s[n]) ++n;
    return n;
}

enum { USER, SESSION, MACHINE };
typedef struct { u8 magic[8]; u32 version, kind; u8 salt[16]; u32 name, size; } Header;
static const u8 magic[8] = "WXEdata";
enum { TAG = 32, LIMIT = 64 << 20 };
typedef struct { u32 size; u8 *data; } Blob;
static u32 derive(const Header *h, const Blob *entropy, u8 purpose, u8 out[32]) {
    u8 master[32];
    if (WxeUserKey(master, h->kind)) return 1312;
    br_hmac_key_context key;
    br_hmac_context mac;
    br_hmac_key_init(&key, &br_sha256_vtable, master, sizeof master);
    br_hmac_init(&mac, &key, 0);
    br_hmac_update(&mac, h->salt, sizeof h->salt);
    br_hmac_update(&mac, &purpose, 1);
    if (entropy && entropy->size) br_hmac_update(&mac, entropy->data, entropy->size);
    br_hmac_out(&mac, out);
    wipe(master, sizeof master);
    wipe(&key, sizeof key);
    return 0;
}
static u32 crypt(const Header *h, const Blob *entropy, u8 *data) {
    static const u8 iv[12];
    u8 key[32];
    br_aes_ct64_ctr_keys aes;
    u32 error = derive(h, entropy, 1, key);
    if (error) return error;
    br_aes_ct64_ctr_init(&aes, key, sizeof key);
    br_aes_ct64_ctr_run(&aes, iv, 0, data, h->size);
    wipe(key, sizeof key);
    wipe(&aes, sizeof aes);
    return 0;
}
static u32 tag(const Header *h, const Blob *entropy, u8 out[TAG]) {
    u8 secret[32];
    u32 error = derive(h, entropy, 2, secret);
    if (error) return error;
    br_hmac_key_context key;
    br_hmac_context mac;
    br_hmac_key_init(&key, &br_sha256_vtable, secret, sizeof secret);
    br_hmac_init(&mac, &key, 0);
    br_hmac_update(&mac, h, sizeof *h + h->name + h->size);
    br_hmac_out(&mac, out);
    wipe(secret, sizeof secret);
    wipe(&key, sizeof key);
    return 0;
}
// `name` is stored readable, but the tag covers it.
static u32 seal(u32 kind, const Blob *entropy, const void *name, u32 name_size, const Blob *in, void *(*get)(size_t), Blob *out) {
    if (in->size > LIMIT || name_size > LIMIT) return 87;
    u32 total = sizeof(Header) + name_size + in->size + TAG;
    Header *h = get(total);
    if (!h) return 8;
    *h = (Header){.version = 1, .kind = kind, .name = name_size, .size = in->size};
    memcpy(h->magic, magic, 8);
    u8 *body = (u8 *)(h + 1);
    memcpy(body, name, name_size);
    memcpy(body + name_size, in->data, in->size);
    *out = (Blob){total, (u8 *)h};
    if (!SystemFunction036(h->salt, sizeof h->salt)) return 1312;
    u32 error = crypt(h, entropy, body + name_size);
    return error ? error : tag(h, entropy, body + name_size + in->size);
}
// Decrypts in place and points into `sealed`.
static u32 unseal(Blob sealed, const Blob *entropy, const u8 **name, Blob *out, u32 *kind) {
    Header *h = (Header *)sealed.data;
    u8 want[TAG], different = 0;
    if (sealed.size < sizeof *h + TAG || h->version != 1 || h->kind > MACHINE || h->name > LIMIT || h->size > LIMIT ||
        sealed.size != sizeof *h + h->name + h->size + TAG) return 13;
    for (u32 j = 0; j < 8; ++j) different |= h->magic[j] ^ magic[j];
    if (different) return 13;
    *kind = h->kind;
    u8 *body = (u8 *)(h + 1);
    u32 error = tag(h, entropy, want);
    if (error) return error;
    for (u32 j = 0; j < TAG; ++j) different |= want[j] ^ body[h->name + h->size + j];
    if (different) return 13;
    *name = body;
    *out = (Blob){h->size, body + h->name};
    return crypt(h, entropy, out->data);
}

typedef struct { u32 size, flags; uintptr_t window; const u16 *text; } Prompt;
static void *local(size_t n) { return LocalAlloc(0x40, n); }
API CryptProtectData(const Blob *in, const u16 *name, const Blob *entropy, void *reserved, const Prompt *prompt, u32 flags, Blob *out) {
    if (!in || !out || reserved || (in->size && !in->data) || (entropy && entropy->size && !entropy->data)) return fail(87);
    if (prompt && prompt->flags) return fail(50);  // asking the user before each use
    if (flags & ~0x15u) return fail(87);           // no UI, machine, audit
    Blob sealed = {0};
    u32 error = seal(flags & 4 ? MACHINE : USER, entropy, name ? name : L"", (units(name) + 1) * 2, in, local, &sealed);
    if (error) {
        LocalFree(sealed.data);
        return fail(error);
    }
    *out = sealed;
    return 1;
}
API CryptUnprotectData(const Blob *in, u16 **name, const Blob *entropy, void *reserved, const Prompt *prompt, u32 flags, Blob *out) {
    if (!in || !out || reserved || !in->data || (entropy && entropy->size && !entropy->data)) return fail(87);
    if (name) *name = NULL;
    if (in->size > 2u * LIMIT) return fail(13);
    Blob work = {in->size, take(in->size + 1)}, plain;
    const u8 *text;
    u32 kind, error = 8;
    if (work.data) {
        memcpy(work.data, in->data, in->size);
        error = unseal(work, entropy, &text, &plain, &kind);
    }
    if (!error) {
        u32 size = ((Header *)work.data)->name;
        u8 *data = local(plain.size + 1);
        u16 *copy = name ? local(size + 2) : NULL;
        if (!data || (name && !copy)) {
            LocalFree(data);
            LocalFree(copy);
            error = 8;
        } else {
            memcpy(data, plain.data, plain.size);
            *out = (Blob){plain.size, data};
            if (name) memcpy(copy, text, size), *name = copy;
        }
    }
    if (work.data) wipe(work.data, work.size);
    give(work.data);
    return error ? fail(error) : 1;
}

typedef struct { u16 *keyword; u32 flags, size; u8 *value; } Property;
typedef struct {
    u32 flags, type;
    u16 *target, *comment;
    u32 written[2], blob_size;
    u8 *blob;
    u32 persist, count;
    Property *properties;
    u16 *alias, *user;
} Credential;
typedef struct { u8 *p; u32 n, at; int bad; } Stream;
static void put(Stream *s, const void *p, u32 n) {
    if (s->p) memcpy(s->p + s->at, p, n);
    s->at += n;
}
static void put_number(Stream *s, u32 v) { put(s, &v, 4); }
static void put_bytes(Stream *s, const void *p, u32 n) {
    put_number(s, n);
    put(s, p, n);
}
static u32 get_number(Stream *s) {
    u32 v = 0;
    if (s->n - s->at < 4) s->bad = 1;
    else memcpy(&v, s->p + s->at, 4), s->at += 4;
    return v;
}
static void write_out(Stream *s, const Credential *c) {
    put_number(s, c->flags);
    put_number(s, c->type);
    put_number(s, c->written[0]);
    put_number(s, c->written[1]);
    put_number(s, c->persist);
    put_number(s, c->count);
    put_bytes(s, c->target, units(c->target) * 2);
    put_bytes(s, c->comment, units(c->comment) * 2);
    put_bytes(s, c->alias, units(c->alias) * 2);
    put_bytes(s, c->user, units(c->user) * 2);
    put_bytes(s, c->blob, c->blob_size);
    for (u32 j = 0; j < c->count; ++j) {
        const Property *p = c->properties + j;
        put_bytes(s, p->keyword, units(p->keyword) * 2);
        put_number(s, p->flags);
        put_bytes(s, p->value, p->size);
    }
}
// Texts become terminated. The room for `out` follows from the input size.
static void *get_bytes(Stream *s, u8 **out, u32 *size) {
    u32 n = get_number(s);
    if (s->bad || n > s->n - s->at) return s->bad = 1, NULL;
    u8 *to = *out;
    memcpy(to, s->p + s->at, n);
    to[n] = to[n + 1] = 0;
    s->at += n;
    *out = (u8 *)(((uintptr_t)to + n + 2 + 7) & ~(uintptr_t)7);
    if (size) *size = n;
    return n || size ? to : NULL;
}
static size_t room(const Blob *plain) {
    u32 count = plain->size >= 24 ? *(u32 *)(plain->data + 20) : 0;
    return count > 64 ? 0 : plain->size + (5 + 2 * count) * 10 + count * sizeof(Property) + 16;
}
static int read_in(const Blob *plain, Credential *c, u8 **out) {
    Stream s = {plain->data, plain->size, 0, 0};
    *c = (Credential){.flags = get_number(&s), 0};
    c->type = get_number(&s);
    c->written[0] = get_number(&s);
    c->written[1] = get_number(&s);
    c->persist = get_number(&s);
    c->count = get_number(&s);
    if (s.bad || c->count > 64) return 0;
    if (c->count) {
        c->properties = (Property *)*out;
        *out += c->count * sizeof(Property);
    }
    c->target = get_bytes(&s, out, NULL);
    c->comment = get_bytes(&s, out, NULL);
    c->alias = get_bytes(&s, out, NULL);
    c->user = get_bytes(&s, out, NULL);
    c->blob = get_bytes(&s, out, &c->blob_size);
    if (!c->blob_size) c->blob = NULL;
    for (u32 j = 0; j < c->count && !s.bad; ++j) {
        Property *p = c->properties + j;
        p->keyword = get_bytes(&s, out, NULL);
        p->flags = get_number(&s);
        p->value = get_bytes(&s, out, &p->size);
    }
    return !s.bad && c->target;
}

// One file per credential: the name is a hash of type and target.
typedef struct { u16 text[400]; u32 length; } Path;
static void append(Path *p, const u16 *s) {
    while (*s && p->length < 399) p->text[p->length++] = *s++;
    p->text[p->length] = 0;
}
static void append_hex(Path *p, const u8 *b, u32 n) {
    for (u32 j = 0; j < 2 * n; ++j) {
        u16 digit[2] = {L"0123456789abcdef"[j & 1 ? b[j / 2] & 15 : b[j / 2] >> 4], 0};
        append(p, digit);
    }
}
static u32 directory(Path *p, int create) {
    static const u16 *const parts[] = {L"\\Microsoft", L"\\Credentials", L"\\"};
    u32 identity;
    p->length = 0;
    if (!WxeCurrentPrincipal(&identity)) return 1312;
    if (SHGetFolderPathW(0, 0x1c, 0, 0, p->text)) return 3;  // local application data
    p->length = units(p->text);
    for (u32 j = 0; j < 3; ++j) {
        append(p, parts[j]);
        if (j == 2) append_hex(p, (u8 *)&identity, 2);
        if (create) CreateDirectoryW(p->text, NULL);
    }
    append(p, L"\\");
    return 0;
}
static u16 *upper(const u16 *s) {
    u32 n = units(s);
    u16 *copy = take((size_t)n * 2 + 2);
    if (!copy) return NULL;
    memcpy(copy, s, (size_t)n * 2);
    return CharUpperW(copy);
}
static u32 locate(Path *p, const u16 *target, u32 type, int create) {
    u8 hash[32];
    br_sha256_context sha;
    u32 error = directory(p, create);
    if (error) return error;
    u16 *folded = upper(target);
    if (!folded) return 8;
    br_sha256_init(&sha);
    br_sha256_update(&sha, &type, 4);
    br_sha256_update(&sha, folded, units(folded) * 2);
    br_sha256_out(&sha, hash);
    give(folded);
    append_hex(p, hash, 20);
    return 0;
}
static u32 load(const Path *p, Blob *file, Blob *plain) {
    u32 size = 0, done, kind = USER;
    int64_t length;
    const u8 *name;
    *file = (Blob){0};
    uintptr_t h = CreateFileW(p->text, 0x80000000, 7, NULL, 3, 0, 0);
    if (h == UINTPTR_MAX) return 1168;
    u32 error = !GetFileSizeEx(h, &length) || length > 1 << 20 ? 13 : 0;
    if (!error) size = (u32)length;
    if (!error && !(file->data = take(size + 1))) error = 8;
    if (!error && (!ReadFile(h, file->data, size, &done, NULL) || done != size)) error = 13;
    dispatch_close(h);
    file->size = size;
    if (!error) error = unseal(*file, NULL, &name, plain, &kind);
    if (!error) return 0;
    // Session credentials of an earlier boot have lost their key.
    if (error == 13 && kind == SESSION) {
        DeleteFileW(p->text);
        error = 1168;
    }
    give(file->data);
    file->data = NULL;
    return error;
}
static void unload(Blob *file) {
    if (file->data) wipe(file->data, file->size);
    give(file->data);
}
static int usable(u32 type) { return type == 1 || type == 2; }  // generic, domain password

API CredWriteW(const Credential *c, u32 flags) {
    Path path, temp;
    Blob old = {0}, plain, sealed = {0};
    Credential copy;
    u8 *scratch = NULL;
    if (!c || !c->target || !*c->target) return fail(87);
    if (flags & ~1u) return fail(1004);
    if (!usable(c->type)) return fail(50);
    if (c->persist - 1 > 2 || c->blob_size > 2560 || (c->blob_size && !c->blob) || c->count > 64 || (c->count && !c->properties) ||
        units(c->target) > 32767 || units(c->comment) > 256 || units(c->alias) > 256) return fail(87);
    if (units(c->user) > 513 || (c->type == 2 && !units(c->user))) return fail(2202);
    for (u32 j = 0; j < c->count; ++j)
        if (c->properties[j].size > 256 || units(c->properties[j].keyword) > 256 || (c->properties[j].size && !c->properties[j].value))
            return fail(87);
    u32 error = locate(&path, c->target, c->type, 1);
    if (error) return fail(error);
    copy = *c;
    GetSystemTimeAsFileTime(copy.written);
    if (flags & 1) {
        // Keep the stored secret and replace everything else.
        Credential before;
        u8 *to;
        error = load(&path, &old, &plain);
        if (!error && !(to = scratch = take(room(&plain)))) error = 8;
        if (!error && !read_in(&plain, &before, &to)) error = 13;
        if (!error) copy.blob = before.blob, copy.blob_size = before.blob_size;
    }
    Stream s = {0};
    if (!error) {
        write_out(&s, &copy);
        s.n = s.at;
        s.at = 0;
        if (!(s.p = take(s.n))) error = 8;
    }
    if (!error) {
        write_out(&s, &copy);
        plain = (Blob){s.n, s.p};
        error = seal(c->persist == 1 ? SESSION : USER, NULL, "", 0, &plain, take, &sealed);
    }
    if (!error) {
        u32 thread = GetCurrentThreadId(), done;
        temp = path;
        append(&temp, L".");
        append_hex(&temp, (u8 *)&thread, 4);
        uintptr_t h = CreateFileW(temp.text, 0x40000000, 0, NULL, 2, 0, 0);
        if (h == UINTPTR_MAX) error = 5;
        else {
            int ok = WriteFile(h, sealed.data, sealed.size, &done, NULL) && done == sealed.size && FlushFileBuffers(h);
            dispatch_close(h);
            if (!ok || !MoveFileExW(temp.text, path.text, 1)) {
                DeleteFileW(temp.text);
                error = 29;
            }
        }
    }
    if (s.p) wipe(s.p, s.n);
    if (scratch) wipe(scratch, copy.blob_size);
    give(s.p);
    give(scratch);
    give(sealed.data);
    unload(&old);
    return error ? fail(error) : 1;
}
API CredReadW(const u16 *target, u32 type, u32 flags, Credential **out) {
    Path path;
    Blob file, plain;
    if (!target || !*target || !out) return fail(87);
    *out = NULL;
    if (flags) return fail(1004);
    if (!usable(type)) return fail(type - 1 < 6 ? 1168 : 87);
    u32 error = locate(&path, target, type, 0);
    if (!error) error = load(&path, &file, &plain);
    if (error) return fail(error);
    Credential *c = take(sizeof *c + room(&plain));
    u8 *to = (u8 *)(c + 1);
    if (!c) error = 8;
    else if (!read_in(&plain, c, &to)) error = 13;
    unload(&file);
    if (error) {
        give(c);
        return fail(error);
    }
    // Only the system itself may see the password of a domain credential.
    if (type == 2) c->blob = NULL, c->blob_size = 0;
    *out = c;
    return 1;
}
API CredDeleteW(const u16 *target, u32 type, u32 flags) {
    Path path;
    if (!target || !*target) return fail(87);
    if (flags) return fail(1004);
    if (!usable(type)) return fail(type - 1 < 6 ? 1168 : 87);
    u32 error = locate(&path, target, type, 0);
    if (error) return fail(error);
    return DeleteFileW(path.text) ? 1 : fail(1168);
}
__declspec(dllexport) void CredFree(void *p) { give(p); }

// The filter is a target name or a prefix with '*' at the end.
static int matches(const u16 *filter, const u16 *target) {
    u16 *folded = upper(target);
    u32 j = 0;
    if (!folded) return 0;
    while (filter[j] && filter[j] != '*' && filter[j] == folded[j]) ++j;
    int match = filter[j] == '*' || (!filter[j] && !folded[j]);
    give(folded);
    return match;
}
API CredEnumerateW(const u16 *filter, u32 flags, u32 *count, Credential ***out) {
    struct { u32 attributes[11]; u16 name[274]; } found;
    Path base, path;
    if (!count || !out) return fail(87);
    *count = 0;
    *out = NULL;
    if (flags > 1 || (flags && filter)) return fail(1004);
    u32 error = directory(&base, 0), n = 0, stem = base.length;
    if (error) return fail(error);
    u16 *folded = filter ? upper(filter) : NULL;
    if (filter && !folded) return fail(8);
    append(&base, L"*");
    // Collect single credentials first, then join them into one block.
    struct Item { struct Item *next; size_t size; Credential c; } *items = NULL, **last = &items;
    size_t total = 0;
    uintptr_t h = FindFirstFileW(base.text, &found);
    if (h != UINTPTR_MAX) {
        do {
            Blob file, plain;
            if (units(found.name) != 40) continue;
            path = base;
            path.length = stem;
            append(&path, found.name);
            if (load(&path, &file, &plain)) continue;
            size_t size = room(&plain);
            struct Item *item = take(sizeof *item + size);
            u8 *to = (u8 *)(item + 1);
            if (item && read_in(&plain, &item->c, &to) && (!folded || matches(folded, item->c.target))) {
                item->size = size;
                *last = item;
                last = &item->next;
                total += sizeof(Credential *) + sizeof(Credential) + size + 8;
                ++n;
            } else {
                if (!item) error = 8;
                give(item);
            }
            unload(&file);
        } while (FindNextFileW(h, &found));
        FindClose(h);
    }
    give(folded);
    Credential **list = !error && n ? take(total) : NULL;
    if (!error && !list) error = n ? 8 : 1168;
    u8 *to = (u8 *)(list + n);
    u32 at = 0;
    for (struct Item *item = items, *next; item; item = next) {
        next = item->next;
        if (!error) {
            Credential *c = (Credential *)to;
            uintptr_t move = (uintptr_t)(c + 1) - (uintptr_t)(item + 1);
            memcpy(c, &item->c, sizeof *c);
            memcpy(c + 1, item + 1, item->size);
#define MOVE(field) do { if (field) (field) = (void *)((uintptr_t)(field) + move); } while (0)
            MOVE(c->target);
            MOVE(c->comment);
            MOVE(c->alias);
            MOVE(c->user);
            MOVE(c->blob);
            MOVE(c->properties);
            for (u32 j = 0; j < c->count; ++j) {
                MOVE(c->properties[j].keyword);
                MOVE(c->properties[j].value);
            }
            if (c->type == 2) c->blob = NULL, c->blob_size = 0;
            list[at++] = c;
            to += (sizeof *c + item->size + 7) & ~(size_t)7;
        }
        wipe(item, sizeof *item + item->size);
        give(item);
    }
    if (error) return fail(error);
    *count = n;
    *out = list;
    return 1;
}

// CryptProtectMemory: whole AES blocks, changed in place. The key lasts as
// long as the process, or is the one of the user for other processes.
static u32 memory_key(u32 scope, u8 key[32]) {
    static u8 own[32];
    static volatile int state; // 0 new, 1 in work, 2 ready
    if (scope) return WxeUserKey(key, scope == 2 ? USER : SESSION) ? 1312 : 0;
    int none = 0;
    if (__atomic_compare_exchange_n(&state, &none, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE))
        __atomic_store_n(&state, SystemFunction036(own, sizeof own) ? 2 : 0, __ATOMIC_RELEASE);
    while (__atomic_load_n(&state, __ATOMIC_ACQUIRE) == 1) __asm__ volatile("pause");
    if (__atomic_load_n(&state, __ATOMIC_ACQUIRE) != 2) return 1312;
    memcpy(key, own, sizeof own);
    return 0;
}
static int crypt_memory(void *data, u32 size, u32 scope, int encrypt) {
    if (!data || size % 16 || scope > 2) return fail(87); // CRYPTPROTECTMEMORY_SAME_PROCESS, CROSS_PROCESS, SAME_LOGON
    u8 key[32], iv[16] = {0};
    u32 error = memory_key(scope, key);
    if (error) return fail(error);
    if (encrypt) {
        br_aes_ct64_cbcenc_keys aes;
        br_aes_ct64_cbcenc_init(&aes, key, sizeof key);
        br_aes_ct64_cbcenc_run(&aes, iv, data, size);
        wipe(&aes, sizeof aes);
    } else {
        br_aes_ct64_cbcdec_keys aes;
        br_aes_ct64_cbcdec_init(&aes, key, sizeof key);
        br_aes_ct64_cbcdec_run(&aes, iv, data, size);
        wipe(&aes, sizeof aes);
    }
    wipe(key, sizeof key);
    return 1;
}
API CryptProtectMemory(void *data, u32 size, u32 scope) { return crypt_memory(data, size, scope, 1); }
API CryptUnprotectMemory(void *data, u32 size, u32 scope) { return crypt_memory(data, size, scope, 0); }
