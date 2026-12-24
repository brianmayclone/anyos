// SPDX-License-Identifier: MIT
// LocalSettings.Values for desktop applications. HKCU supplies the current
// principal. The package family comes only from the verified launch metadata.
#pragma once
long __stdcall RegCreateKeyExW(uintptr_t, const u16 *, u32, u16 *, u32, u32, void *, uintptr_t *, u32 *);
long __stdcall RegCloseKey(uintptr_t);
long __stdcall RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long __stdcall RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
long __stdcall RegDeleteValueW(uintptr_t, const u16 *);
long __stdcall RegQueryInfoKeyW(uintptr_t, u16 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *);
typedef struct { Object base; uintptr_t key; } Settings;
static u32 local_status(long error) {
    return error == 2 ? BOUNDS : error ? 0x80070000u | (u16)error : 0;
}
static u32 __stdcall app_current(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 family[65];
    u32 n = 65;
    int err = GetCurrentPackageFamilyName(&n, family);
    if (err) return local_status(err);
    u32 split = package_family_split(family);
    if (!split || split + 15 != n) return BAD_ARG;
    u16 path[128] = L"Software\\WXE\\LocalSettings\\";
    u32 pos = 0;
    while (path[pos]) ++pos;
    __builtin_memcpy(path + pos, family, n * 2);
    Settings *s = malloc(sizeof *s);
    if (!s) return NOMEM;
    err = RegCreateKeyExW(0x80000001u, path, 0, NULL, 0, 3, NULL, &s->key, NULL);
    if (err) {
        free(s);
        return local_status(err);
    }
    s->base = (Object){methods(APP_DATA), 1, APP_DATA, NULL, NULL};
    *out = s;
    return 0;
}
static u32 __stdcall local_settings(Object *o, void **out) {
    return make(LOCAL_SETTINGS, o, NULL, out);
}
static u32 __stdcall settings_name(Object *o, void **out) {
    (void)o;
    return out ? WindowsCreateString(L"Local", 5, out) : POINTER;
}
static u32 __stdcall local_zero(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 __stdcall settings_values(Object *o, void **out) {
    return make(LOCAL_VALUES, o->snapshot, NULL, out);
}
static uintptr_t settings_key(Object *o) { return ((Settings *)o->snapshot)->key; }
// Registry names are folded. Encode the original UTF-16 units to keep case
// and separators distinct. Limit entries to one WXE registry component.
static u32 setting_name(void *key, u16 *name) {
    u32 n;
    const u16 *text = WindowsGetStringRawBuffer(key, &n);
    if (!text || !n || n > 62) return BAD_ARG;
    for (u32 i = 0; i < n; ++i)
        for (u32 j = 0; j < 4; ++j)
            *name++ = "0123456789ABCDEF"[(text[i] >> (j * 4)) & 15];
    *name = 0;
    return 0;
}
static u32 __stdcall settings_has(Object *o, void *key, u8 *out) {
    if (!out) return POINTER;
    *out = 0;
    u16 name[249];
    u32 status = setting_name(key, name), bytes = 0;
    if (status) return status;
    long err = RegQueryValueExW(settings_key(o), name, NULL, NULL, NULL, &bytes);
    *out = !err;
    return err == 2 ? 0 : local_status(err);
}
static u32 __stdcall settings_count(Object *o, u32 *out) {
    if (!out) return POINTER;
    return local_status(RegQueryInfoKeyW(settings_key(o), NULL, NULL, NULL, NULL, NULL, NULL,
                                         out, NULL, NULL, NULL, NULL));
}
static u32 __stdcall settings_remove(Object *o, void *key) {
    u16 name[249];
    u32 status = setting_name(key, name);
    return status ? status : local_status(RegDeleteValueW(settings_key(o), name));
}
// One REG_BINARY record per scalar. Leading byte stores PropertyType.
static const u8 scalar_size[] = {0, 1, 2, 2, 4, 4, 8, 8, 4, 8, 2, 1, 0, 0, 8, 8, 16, 8, 8, 16};
static u32 __stdcall settings_insert(Object *o, void *key, Object *value, u8 *replaced) {
    if (!replaced) return POINTER;
    *replaced = 0;
    if (!value || value->table != methods(BOXED_VALUE)) return BAD_ARG;
    Box *box = (Box *)value;
    if (!box->type || box->type >= sizeof scalar_size || box->type == 13) return BAD_ARG;
    u16 name[249];
    u32 status = setting_name(key, name);
    if (status) return status;
    u8 existing;
    status = settings_has(o, key, &existing);
    if (status) return status;
    u32 n = 0;
    const void *data = box->data;
    if (box->type == BOX_STRING) {
        data = WindowsGetStringRawBuffer(box->string, &n);
        if (n > 4096) return BAD_ARG;
        n *= 2;
    } else n = scalar_size[box->type];
    u8 *record = malloc(1 + n);
    if (!record) return NOMEM;
    record[0] = box->type;
    if (n) __builtin_memcpy(record + 1, data, n);
    long err = RegSetValueExW(settings_key(o), name, 0, 3, record, 1 + n);
    free(record);
    if (!err) *replaced = existing;
    return local_status(err);
}
static u32 __stdcall settings_lookup(Object *o, void *key, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    u16 name[249];
    u32 status = setting_name(key, name);
    if (status) return status;
    u32 size = 8193, kind = 0;
    u8 *data = malloc(size + 1);
    if (!data) return NOMEM;
    long err = RegQueryValueExW(settings_key(o), name, NULL, &kind, data + 1, &size);
    status = local_status(err);
    if (!status) {
        status = 0x8007000d;
        if (kind == 3 && size && size <= 8193) {
            u32 type = data[1];
            if (type == BOX_STRING && size % 2 == 1) {
                void *str;
                status = WindowsCreateString((u16 *)(data + 2), size / 2, &str);
                if (!status) {
                    status = box_string(NULL, str, out);
                    WindowsDeleteString(str);
                }
            } else if (type < sizeof scalar_size && scalar_size[type] && size == 1u + scalar_size[type]) {
                status = box_value(type, data + 2, size - 1, out);
            }
        }
    }
    free(data);
    return status;
}
static u32 __stdcall settings_unsupported(Object *o) { (void)o; return NOT_IMPL; }
static u32 __stdcall unsupported_delete(Object *o, void *key) {
    (void)o; (void)key; return NOT_IMPL;
}
static u32 __stdcall unsupported_quota(Object *o, uint64_t *out) {
    (void)o;
    if (out) *out = 0;
    return NOT_IMPL;
}
