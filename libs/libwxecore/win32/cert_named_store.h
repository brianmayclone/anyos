// SPDX-License-Identifier: MIT
// Certificate stores that programs create under a name of their own. They
// live where Windows keeps them: Software\\Microsoft\\SystemCertificates\\
// NAME\\Certificates\\SHA1, value "Blob" with records {id, 1, size, data}.
// Nothing in them is an anchor: only the built-in roots end a chain.
// Included by cert_store.h.
long __stdcall RegCreateKeyExW(uintptr_t, const u16 *, u32, u16 *, u32, u32, void *, uintptr_t *, u32 *);
long __stdcall RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long __stdcall RegEnumKeyExW(uintptr_t, u32, u16 *, u32 *, u32 *, u16 *, u32 *, void *);
long __stdcall RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long __stdcall RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
long __stdcall RegDeleteKeyW(uintptr_t, const u16 *);
enum { NAMED_STORE = 12, CERT_RECORD = 32 };

static void thumbprint(const u8 *data, u32 n, u16 out[41]) {
    u8 hash[20];
    br_sha1_context c;
    br_sha1_init(&c);
    br_sha1_update(&c, data, n);
    br_sha1_out(&c, hash);
    for (u32 i = 0; i < 40; ++i) out[i] = (u16)"0123456789ABCDEF"[hash[i / 2] >> (i & 1 ? 0 : 4) & 15];
    out[40] = 0;
}

// Take the certificate out of its records; the rest are its properties.
static u8 *read_named(uintptr_t store, const u16 *name, u32 *size) {
    uintptr_t key;
    u32 n = 0;
    u8 *blob = NULL, *result = NULL;
    if (RegOpenKeyExW(store, name, 0, 0x20019, &key)) return NULL;
    if (!RegQueryValueExW(key, L"Blob", NULL, NULL, NULL, &n) && n >= 12 && n <= 1 << 20 && (blob = malloc(n)) &&
        !RegQueryValueExW(key, L"Blob", NULL, NULL, blob, &n)) {
        for (u32 at = 0; n - at >= 12;) {
            u32 head[3];
            memcpy(head, blob + at, 12);
            at += 12;
            if (head[2] > n - at) break;
            if (head[0] == CERT_RECORD && head[2] && head[2] <= 65536) {
                if ((result = malloc(head[2]))) memcpy(result, blob + at, *size = head[2]);
                break;
            }
            at += head[2];
        }
    }
    free(blob);
    RegCloseKey(key);
    return result;
}

static uintptr_t open_named(const void *name, int wide, u32 location, u32 flags) {
    u16 path[320];
    u32 n = 0;
    for (const u16 *p = L"Software\\Microsoft\\SystemCertificates\\"; *p;) path[n++] = *p++;
    u32 first = n;
    for (u32 ch;; path[n++] = (u16)ch) {
        ch = wide ? ((const u16 *)name)[n - first] : ((const u8 *)name)[n - first];
        if (!ch) break;
        if (ch == '\\' || n - first >= 255) return error(BAD_ARGUMENT);
    }
    if (n == first) return error(BAD_ARGUMENT);
    for (const u16 *p = L"\\Certificates"; (path[n++] = *p); ++p) {}
    uintptr_t root = (uintptr_t)(intptr_t)(int32_t)(location == 1 ? 0x80000001u : 0x80000002u), key;
    int writable = !(flags & 0x8000);
    u32 access = writable ? 0x2001f : 0x20019; // READ, and WRITE
    long code = RegOpenKeyExW(root, path, 0, access, &key);
    if (code == 5 && writable && (flags & 0x1000)) { // MAXIMUM_ALLOWED
        writable = 0;
        code = RegOpenKeyExW(root, path, 0, 0x20019, &key);
    }
    if (!code && (flags & 0x2000)) { // CREATE_NEW
        RegCloseKey(key);
        return error(80);
    }
    if (code == 2 && !(flags & 0x4000)) // unless OPEN_EXISTING
        code = RegCreateKeyExW(root, path, 0, NULL, 0, access, NULL, &key, NULL);
    if (code) return error((u32)code);
    Object *obj = malloc(sizeof *obj);
    if (!obj) {
        RegCloseKey(key);
        return error(NO_MEMORY);
    }
    obj->bytes = NULL;
    uintptr_t handle;
    if (!publish(obj, &handle, NULL, NAMED_STORE)) {
        RegCloseKey(key);
        return 0;
    }
    obj->key = key;
    obj->ready = writable ? 2 : 0;
    u16 label[64];
    for (u32 i = 0; obj->count < STORE_ENTRIES; ++i) {
        u32 room = 64, size = 0;
        code = RegEnumKeyExW(key, i, label, &room, NULL, NULL, NULL, NULL);
        if (code == 234) continue; // not a thumbprint
        if (code) break;
        u8 *data = read_named(key, label, &size);
        if (data) obj->entries[obj->count++] = (Blob){size, data};
    }
    return handle;
}

static u32 save_named(Object *store, const u8 *data, u32 n) {
    u16 name[41];
    uintptr_t key;
    thumbprint(data, n, name);
    u8 *blob = malloc(n + 12);
    if (!blob) return NO_MEMORY;
    memcpy(blob, (u32[]){CERT_RECORD, 1, n}, 12);
    memcpy(blob + 12, data, n);
    long code = RegCreateKeyExW(store->key, name, 0, NULL, 0, 0x20006, NULL, &key, NULL);
    if (!code) {
        code = RegSetValueExW(key, L"Blob", 0, 3, blob, n + 12);
        RegCloseKey(key);
    }
    free(blob);
    return (u32)code;
}

static u32 remove_named(Object *store, const u8 *data, u32 n) {
    u16 name[41];
    thumbprint(data, n, name);
    long code = RegDeleteKeyW(store->key, name);
    return code == 2 ? 0 : (u32)code; // another handle was faster
}
