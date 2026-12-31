// SPDX-License-Identifier: MIT
// AddService and DelService rows of an INF. A driver of the Windows kernel gets
// its entry like on Windows without the device. It never runs: the service
// manager refuses to start it and does not load anything by itself.
#pragma once
uintptr_t __stdcall OpenSCManagerW(const u16 *, const u16 *, u32);
uintptr_t __stdcall OpenServiceW(uintptr_t, const u16 *, u32);
uintptr_t __stdcall CreateServiceW(uintptr_t, const u16 *, const u16 *, u32, u32, u32, u32, const u16 *, const u16 *,
                                   u32 *, const u16 *, const u16 *, const u16 *);
int __stdcall ChangeServiceConfigW(uintptr_t, u32, u32, u32, const u16 *, const u16 *, u32 *, const u16 *, const u16 *,
                                   const u16 *, const u16 *);
int __stdcall DeleteService(uintptr_t);
int __stdcall CloseServiceHandle(uintptr_t);

typedef struct { u32 type, start, error; u16 binary[INF_PATH], display[INF_PATH], group[INF_PATH]; } InfService;

static int inf_service_text(SetupInf *h, const char *section, const char *key, u16 *out) {
    const char *value = inf_value(&h->inf, section, key, 0, h->value);
    *out = 0;
    return !value || MultiByteToWideChar(0, 0, value, -1, out, INF_PATH);
}
static int inf_service_number(SetupInf *h, const char *section, const char *key, u32 *out) {
    const char *value = inf_value(&h->inf, section, key, 0, h->value);
    return value && inf_number(value, out);
}

static u32 inf_service_read(SetupInf *h, const char *section, InfService *s) {
    if (!inf_section(&h->inf, section)) return ERR_SECTION;
    // Without support, so nothing of the section is installed
    static const char *const refused[] = {"AddReg", "DelReg", "BitReg", "Dependencies", "StartName"};
    for (unsigned i = 0; i < sizeof refused / sizeof *refused; ++i)
        if (inf_value(&h->inf, section, refused[i], 0, h->value) && *h->value) return 50;
    if (!inf_service_number(h, section, "ServiceType", &s->type) || !inf_service_number(h, section, "StartType", &s->start) ||
        !inf_service_number(h, section, "ErrorControl", &s->error) || !inf_service_text(h, section, "ServiceBinary", s->binary) ||
        !*s->binary || !inf_service_text(h, section, "DisplayName", s->display) ||
        !inf_service_text(h, section, "LoadOrderGroup", s->group))
        return 13;
    return s->type == 1 || s->type == 2 || s->type == 16 ? 0 : 50;
}

static u32 inf_service_add(uintptr_t manager, const u16 *name, const InfService *s) {
    enum { CHANGE = 2, EXISTS = 1073 };
    uintptr_t service = CreateServiceW(manager, name, s->display, CHANGE, s->type, s->start, s->error, s->binary, s->group,
                                       NULL, NULL, NULL, NULL);
    if (!service) {
        if (GetLastError() != EXISTS) return GetLastError();
        service = OpenServiceW(manager, name, CHANGE);
        if (!service) return GetLastError();
        if (!ChangeServiceConfigW(service, s->type, s->start, s->error, s->binary, s->group, NULL, NULL, NULL, NULL, s->display)) {
            u32 error = GetLastError();
            CloseServiceHandle(service);
            return error;
        }
    }
    CloseServiceHandle(service);
    return 0;
}

static u32 inf_service_delete(uintptr_t manager, const u16 *name) {
    enum { DELETE = 0x10000, MISSING = 1060 };
    uintptr_t service = OpenServiceW(manager, name, DELETE);
    u32 error = service && DeleteService(service) ? 0 : GetLastError();
    if (service) CloseServiceHandle(service);
    return error == MISSING ? 0 : error;
}

// All rows of a section. Without `apply` they are only read.
u32 wxe_inf_services(SetupInf *h, const char *section, int apply) {
    InfSection *s = inf_section(&h->inf, section);
    if (!s) return 0;
    uintptr_t manager = apply ? OpenSCManagerW(NULL, NULL, 2) : 0;
    if (apply && !manager) return GetLastError();
    u32 error = 0;
    for (unsigned i = s->start; i < s->end && !error; ++i) {
        char *key, *rest = inf_line(&h->inf, i, &key), *field;
        int add = key && inf_equal(key, "AddService");
        if (!add && !(key && inf_equal(key, "DelService"))) {
            error = key ? 50 : 13;
            break;
        }
        // Name, flags and the section with the settings
        char from[INF_PATH] = "";
        u16 name[INF_PATH] = {0};
        for (unsigned f = 0; rest && !error; ++f) {
            field = inf_field(&rest);
            if (!field || !inf_expand(&h->inf, field, h->value) || inf_length(h->value) >= INF_PATH) error = 13;
            else if (!f) MultiByteToWideChar(0, 0, h->value, -1, name, INF_PATH);
            else if (f == 2) __builtin_memcpy(from, h->value, inf_length(h->value) + 1);
        }
        // An empty name stands for a device without a service.
        if (error || (add && !*name)) continue;
        if (!*name) error = 13;
        else if (add) {
            InfService service;
            error = inf_service_read(h, from, &service);
            if (!error && apply) error = inf_service_add(manager, name, &service);
        } else if (apply)
            error = inf_service_delete(manager, name);
    }
    if (manager) CloseServiceHandle(manager);
    return error;
}
