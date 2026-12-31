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
int __stdcall QueryServiceConfigW(uintptr_t, void *, u32, u32 *);
int __stdcall ControlService(uintptr_t, u32, void *);
int __stdcall CloseServiceHandle(uintptr_t);

typedef struct { u32 type, start, error; u16 binary[INF_PATH], display[INF_PATH], group[INF_PATH]; } InfService;

static unsigned inf_units(const u16 *text) {
    unsigned n = 0;
    while (text[n]) ++n;
    return n;
}

static u32 inf_service_read(SetupInf *h, const char *section, InfService *s) {
    static const char *const keys[] = {"ServiceType", "StartType", "ErrorControl", "ServiceBinary", "DisplayName", "LoadOrderGroup"};
    InfSection *rows = inf_section(&h->inf, section);
    if (!rows) return ERR_SECTION;
    __builtin_memset(s, 0, sizeof *s);
    unsigned seen = 0;
    // A row that is not known here, such as AddReg or Security, refuses the
    // section before anything of it is installed.
    for (unsigned i = rows->start; i < rows->end; ++i) {
        char *name, *rest = inf_line(&h->inf, i, &name);
        if (!name || !inf_expand(&h->inf, name, h->value)) return 13;
        unsigned k = 0;
        while (k < 6 && !inf_equal(h->value, keys[k])) ++k;
        if (k == 6) return 50;
        char *field = inf_field(&rest);
        if (seen & 1u << k || rest || !field || !inf_expand(&h->inf, field, h->value)) return 13;
        seen |= 1u << k;
        if (k < 3) {
            if (!inf_number(h->value, k == 0 ? &s->type : k == 1 ? &s->start : &s->error)) return 13;
        } else if (!MultiByteToWideChar(0, 0, h->value, -1, k == 3 ? s->binary : k == 4 ? s->display : s->group, INF_PATH))
            return 13;
    }
    if ((seen & 15) != 15 || !*s->binary) return 13;
    if (s->type != 1 && s->type != 2 && s->type != 16) return 50;
    // The limits of the service manager. Only a driver starts with the system.
    return s->start > 4 || (s->start < 2 && s->type == 16) || s->error > 3 || inf_units(s->display) > 256 ||
           inf_units(s->group) > 256 ? 87 : 0;
}

// Whether the service manager will take this entry: a valid name, and one that
// is there already must be of the same kind.
static u32 inf_service_check(uintptr_t manager, const u16 *name, const InfService *s) {
    enum { QUERY = 1, CHANGE = 2, MISSING = 1060, KEPT = 8192 };
    for (const u16 *p = name; *p; ++p)
        if (*p == '/' || *p == '\\') return 123;
    if (inf_units(name) > 256) return 123;
    uintptr_t service = OpenServiceW(manager, name, s ? QUERY | CHANGE : QUERY);
    if (!service) return GetLastError() == MISSING ? 0 : GetLastError();
    u32 need = 0, error = 0, *old = s ? malloc(KEPT) : NULL;
    if (s && !old) error = 8;
    else if (s && !QueryServiceConfigW(service, old, KEPT, &need)) error = GetLastError();
    else if (s && (*old == 16) != (s->type == 16)) error = 87;
    free(old);
    CloseServiceHandle(service);
    return error;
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

static u32 inf_service_delete(uintptr_t manager, const u16 *name, int stop) {
    enum { DELETE = 0x10000, STOP = 0x20, MISSING = 1060 };
    u32 state[7];
    uintptr_t service = OpenServiceW(manager, name, DELETE | (stop ? STOP : 0));
    if (service && stop) ControlService(service, 1, state); // One that does not run answers with an error.
    u32 error = service && DeleteService(service) ? 0 : GetLastError();
    if (service) CloseServiceHandle(service);
    return error == MISSING ? 0 : error;
}

// The name in an AddService row, or 0.
static int inf_service_name(SetupInf *h, unsigned row, char out[INF_PATH]) {
    char *key, *rest = inf_line(&h->inf, row, &key), *field;
    if (!key || !inf_equal(key, "AddService") || !(field = inf_field(&rest)) || !inf_expand(&h->inf, field, h->value) ||
        !*h->value || inf_length(h->value) >= INF_PATH)
        return 0;
    __builtin_memcpy(out, h->value, inf_length(h->value) + 1);
    return 1;
}
// Whether an earlier row describes the same service. The second one could
// contradict the first after that has been installed.
static int inf_service_twice(SetupInf *h, const InfSection *s, unsigned row) {
    char name[INF_PATH], earlier[INF_PATH];
    if (!inf_service_name(h, row, name)) return 0;
    for (unsigned i = s->start; i < row; ++i)
        if (inf_service_name(h, i, earlier) && inf_equal(name, earlier)) return 1;
    return 0;
}

// All rows of a section. Without `apply` nothing changes, but the rows and the
// rights of the caller are checked as far as possible.
u32 wxe_inf_services(SetupInf *h, const char *section, int apply) {
    enum { CONNECT_AND_CREATE = 3, ASSOCIATE = 2, STOP_FIRST = 0x200 };
    InfSection *s = inf_section(&h->inf, section);
    if (!s) return 0;
    uintptr_t manager = 0;
    u32 error = 0;
    for (unsigned i = s->start; i < s->end && !error; ++i) {
        char *key, *rest = inf_line(&h->inf, i, &key), *field;
        int add = key && inf_equal(key, "AddService");
        if (!add && !(key && inf_equal(key, "DelService"))) {
            error = key ? 50 : 13;
            break;
        }
        // Name, flags and the section with the settings. More fields would
        // register a source of the event log.
        char from[INF_PATH] = "";
        u16 name[INF_PATH] = {0};
        u32 flags = 0;
        for (unsigned f = 0; rest && !error; ++f) {
            field = inf_field(&rest);
            if (!field || !inf_expand(&h->inf, field, h->value) || inf_length(h->value) >= INF_PATH) error = 13;
            else if (!f) error = MultiByteToWideChar(0, 0, h->value, -1, name, INF_PATH) ? 0 : 13;
            else if (f == 1) error = !*h->value || inf_number(h->value, &flags) ? 0 : 13;
            else if (f == 2 && add) __builtin_memcpy(from, h->value, inf_length(h->value) + 1);
            else if (*h->value) error = 50;
        }
        if (!error && flags & ~(u32)(add ? ASSOCIATE : STOP_FIRST)) error = 50;
        // An empty name stands for a device without a service.
        if (error || (add && !*name)) continue;
        if (!*name) error = 13;
        else if (add && inf_service_twice(h, s, i)) error = 50;
        InfService service;
        if (!error && add) error = inf_service_read(h, from, &service);
        if (!error && !manager && !(manager = OpenSCManagerW(NULL, NULL, CONNECT_AND_CREATE))) error = GetLastError();
        if (!error) error = inf_service_check(manager, name, add ? &service : NULL);
        if (error || !apply) continue;
        error = add ? inf_service_add(manager, name, &service) : inf_service_delete(manager, name, flags & STOP_FIRST);
    }
    if (manager) CloseServiceHandle(manager);
    return error;
}
