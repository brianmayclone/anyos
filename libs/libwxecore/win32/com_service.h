// SPDX-License-Identifier: MIT
// Start only a registered WXE service through the caller's SCM permissions.
// Never interpret registry data as an executable path or an anyOS service.
#pragma once
uintptr_t API OpenSCManagerW(const uint16_t *, const uint16_t *, u32);
uintptr_t API OpenServiceW(uintptr_t, const uint16_t *, u32);
int API StartServiceW(uintptr_t, u32, const uint16_t **);
int API CloseServiceHandle(uintptr_t);
int API QueryServiceStatus(uintptr_t, u32 *);
#ifdef _M_IX86
u32 API GetLastError(void);
#else
__declspec(dllimport) u32 GetLastError(void);
__declspec(dllimport) u32 GetTickCount(void);
__declspec(dllimport) void Sleep(u32);
#endif
int wxe_pump_activation(void);

static long class_string_in(u32 view, const uint16_t *key, const uint16_t *name, uint16_t *out, u32 cap) {
    u32 bytes = cap * 2;
    long err = RegGetValueW(0x80000000u, key, name, 2 | view, NULL, out, &bytes);
    if (err) return err;
    if (!bytes || bytes > cap * 2 || bytes % 2 || out[bytes/2-1]) return 13;
    for (u32 i = 0; i + 1 < bytes/2; ++i)
        if (!out[i]) return 13;
    return 0;
}

static long class_string(const uint16_t *key, const uint16_t *name, uint16_t *out, u32 cap) {
    return class_string_in(0, key, name, out, cap);
}

static u32 activation_error(u32 code) {
    return code ? 0x80070000u | (code & 0xffffu) : 0x80080005u;
}

typedef u32 (*ClassSource)(const Guid *, const Guid *, void **);
static u32 service_class(const Guid *cls, const Guid *iid, void **out, ClassSource get) {
    u32 hr = get(cls, iid, out);
    if (hr != (u32)CLASS_NOT_REG) return hr;
    uint16_t key[46] = L"CLSID\\", app[39], path[46] = L"AppID\\";
    uint16_t name[257], param[512];
    Guid id;
    if (StringFromGUID2(cls->bytes, key + 6, 39) != 39) return INVALID_ARG;
    long e = class_string(key, L"AppID", app, 39);
    if (e) return e == 2 || e == 3 ? hr : activation_error(e);
    if (parse_class(app, &id) || StringFromGUID2(id.bytes, path + 6, 39) != 39)
        return activation_error(13); // ERROR_INVALID_DATA
    e = class_string(path, L"LocalService", name, 257);
    if (e) return e == 2 || e == 3 ? hr : activation_error(e);
    if (!*name) return activation_error(13);
    e = class_string(path, L"ServiceParameters", param, 512);
    if (e && e != 2 && e != 3) return activation_error(e);
    const uint16_t *arg = e || !param[0] ? NULL : param;
    u32 apt, owner;
    hr = caller(&apt, &owner);
    if (hr) return hr;
    uintptr_t scm = OpenSCManagerW(NULL, NULL, 1);
    if (!scm) return activation_error(GetLastError());
    uintptr_t service = OpenServiceW(scm, name, 0x14);
    if (!service) hr = activation_error(GetLastError());
    CloseServiceHandle(scm);
    if (!service) return hr;
    u32 error = StartServiceW(service, !!arg, arg ? &arg : NULL) ? 0 : GetLastError();
    if (error && error != 1056) {
        hr = activation_error(error);
    } else {
        u32 start = GetTickCount(), status[7];
        for (;;) {
            u32 current_apt, current_owner;
            hr = caller(&current_apt, &current_owner);
            if (hr) break;
            if (current_apt != apt || current_owner != owner) {
                hr = DENIED;
                break;
            }
            hr = get(cls, iid, out);
            if (hr != (u32)CLASS_NOT_REG) break;
            if (!QueryServiceStatus(service, status)) {
                hr = activation_error(GetLastError());
                break;
            }
            if (status[1] == 1 || GetTickCount() - start >= 5000) {
                hr = 0x80080005u; // CO_E_SERVER_EXEC_FAILURE
                break;
            }
            wxe_pump_activation();
            Sleep(10);
        }
    }
    CloseServiceHandle(service);
    return hr;
}
