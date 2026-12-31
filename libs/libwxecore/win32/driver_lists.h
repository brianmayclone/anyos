// The drivers of a package that fit a device, and their installation. A program of
// anyOS checks and stores the package, see driver_install.c. Included by setup_inf.c.
uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
int __stdcall FindNextFileW(uintptr_t, void *);
int __stdcall FindClose(uintptr_t);
// 1, or 0 with the last error
int wxe_install_driver(const u16 *inf);

// Windows 10 as WXE names it. Drivers for a later build do not fit.
enum { WINDOWS_MAJOR = 10, WINDOWS_BUILD = 19045 };
// How new the Windows of a section is, such as NTamd64.10.0...17763, or -1
static int64_t platform_rank(const char *name) {
    static const char kind[] = "ntamd64";
    unsigned n = 0;
    u32 part[5] = {0};
    for (; n < 7; ++n)
        if (inf_lower(name[n]) != (unsigned)kind[n]) return -1;
    for (unsigned i = 0; name[n] == '.'; ++i) {
        if (i == 5) return -1;
        for (++n; name[n] >= '0' && name[n] <= '9'; ++n) part[i] = part[i] * 10 + name[n] - '0';
    }
    // The third number is for servers alone, except 1.
    if (name[n] || part[0] > WINDOWS_MAJOR || part[4] > WINDOWS_BUILD || part[2] > 1) return -1;
    return (int64_t)part[0] << 40 | (int64_t)part[1] << 32 | part[4];
}
// FILETIME of a day such as 11/28/2026
static uint64_t day_time(const char *text) {
    u32 part[3] = {0};
    for (unsigned i = 0; i < 3; ++text) {
        if (*text >= '0' && *text <= '9') part[i] = part[i] * 10 + *text - '0';
        else if (*text) ++i;
        else break;
    }
    int month = part[0], year = part[2];
    if (month < 1 || month > 12 || year < 1601 || year > 9999) return 0;
    year -= month <= 2;
    int era = year / 400, of_era = year - era * 400;
    int of_year = (153 * (month + (month > 2 ? -3 : 9)) + 2) / 5 + part[1] - 1;
    int days = era * 146097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 584694;
    return days < 0 ? 0 : (uint64_t)days * 864000000000ull;
}
static uint64_t version_number(const char *text) {
    uint64_t all = 0;
    u32 part = 0, count = 0;
    for (;; ++text) {
        if (*text >= '0' && *text <= '9') {
            part = part * 10 + *text - '0';
            continue;
        }
        all = all << 16 | (part & 0xffff);
        part = 0;
        if (++count == 4) return all;
        if (!*text) return all << 16 * (4 - count);
    }
}
static void to_wide(const char *text, u16 *out, u32 size) {
    if (!MultiByteToWideChar(0, 0, text, -1, out, size)) out[0] = 0;
}
// The place of an id in the list of the device, lower fits better, or -1
static int id_rank(const u16 *ids, const char *id) {
    for (int rank = 0; *ids; ids += wide_length(ids) + 1, ++rank) {
        u32 i = 0;
        while (id[i] && wide_lower(ids[i]) == inf_lower((u8)id[i])) ++i;
        if (!id[i] && !ids[i]) return rank;
    }
    return -1;
}
static void drivers_of_section(SetupInf *h, const char *section, const u16 *ids, const DriverInfo *common,
                               const u16 *inf, Device *d) {
    InfContext line;
    for (int more = SetupFindFirstLineA(h, section, NULL, &line); more; more = SetupFindNextLine(&line, &line)) {
        char *text;
        int rank = -1, count = inf_get(&line, UINT32_MAX, &text);
        for (int i = 2; i <= count && rank < 0; ++i)
            if (inf_get(&line, i, &text) >= 0 && text) rank = id_rank(ids, text);
        if (rank < 0) continue;
        Driver *one = malloc(sizeof *one);
        if (!one) return;
        __builtin_memset(one, 0, sizeof *one);
        one->info = *common;
        one->rank = rank;
        __builtin_memcpy(one->inf, inf, (wide_length(inf) + 1) * 2);
        if (inf_get(&line, 0, &text) >= 0 && text) to_wide(text, one->info.name, 256);
        if (inf_get(&line, 1, &text) >= 0 && text) to_wide(text, one->section, 256);
        u32 used = 0;
        for (int i = 2; i <= count; ++i) {
            if (inf_get(&line, i, &text) < 0 || !text || used + inf_length(text) + 2 > 1024) break;
            to_wide(text, one->ids + used, 1023 - used);
            used += wide_length(one->ids + used) + 1;
        }
        // The best one first
        Driver **at = &d->drivers;
        while (*at && ((*at)->rank < rank || ((*at)->rank == rank && (*at)->info.date >= common->date))) at = &(*at)->next;
        one->next = *at;
        *at = one;
        one->info.reserved = (uintptr_t)one;
    }
}
static void drivers_of_file(const u16 *inf, u32 type, const u16 *ids, Device *d) {
    SetupInf *h = SetupOpenInfFileW(inf, NULL, 2, NULL);
    if ((void *)h == INVALID) return;
    DriverInfo common = {.size = sizeof common, .type = type};
    InfContext line;
    char *text, name[INF_PATH];
    if (SetupFindFirstLineA(h, "Version", "Provider", &line) && inf_get(&line, 1, &text) >= 0 && text)
        to_wide(text, common.provider, 256);
    if (SetupFindFirstLineA(h, "Version", "DriverVer", &line)) {
        if (inf_get(&line, 1, &text) >= 0 && text) common.date = day_time(text);
        if (inf_get(&line, 2, &text) >= 0 && text) common.version = version_number(text);
    }
    for (int more = SetupFindFirstLineA(h, "Manufacturer", NULL, &line); more; more = SetupFindNextLine(&line, &line)) {
        int64_t best = -1;
        int count = inf_get(&line, 1, &text);
        if (count < 1 || !text || inf_length(text) > INF_PATH - 100) continue;
        unsigned n = inf_length(text);
        __builtin_memcpy(name, text, n + 1);
        if (inf_get(&line, 0, &text) >= 0 && text) to_wide(text, common.maker, 256);
        for (int i = 2; i <= count; ++i) {
            if (inf_get(&line, i, &text) < 0 || !text || inf_length(text) > 98) continue;
            int64_t rank = platform_rank(text);
            if (rank <= best) continue;
            best = rank;
            name[n] = '.';
            __builtin_memcpy(name + n + 1, text, inf_length(text) + 1);
        }
        if (best >= 0) drivers_of_section(h, name, ids, &common, inf, d);
    }
    SetupCloseInfFile(h);
}

int WIN(SetupDiBuildDriverInfoList, 12) SetupDiBuildDriverInfoList(uintptr_t handle, DeviceInfo *info, u32 type) {
    enum { SINGLE = 0x10000, IS_FOLDER = 0x10, COMPATIBLE = 2 };
    u16 ids[1024] = {0};
    Device *d = set_part(handle, info);
    if (!d) return 0;
    if (type != 1 && type != COMPATIBLE) return inf_fail(E_PARAM);
    drivers_free(d);
    // Both lists of the device behind each other
    u32 size = 1000, more = 1000;
    if (info && !node_value(d->node, L"HardwareID", NULL, ids, &size)) {
        u32 at = 0;
        while (ids[at]) at += wide_length(ids + at) + 1;
        if (node_value(d->node, L"CompatibleIDs", NULL, ids + at, &more)) ids[at] = 0;
    }
    if (!info) return 1;
    u16 path[INF_PATH * 2];
    const u16 *wanted = *d->params.path ? d->params.path : L"C:\\Windows\\INF";
    u32 kind = GetFileAttributesW(wanted);
    if (kind == UINT32_MAX) return inf_fail(2);
    if (!(kind & IS_FOLDER)) return drivers_of_file(wanted, type, ids, d), 1;
    if (d->params.flags & SINGLE) return inf_fail(E_PARAM);
    u16 *leaf = wide_join(path, wanted);
    if (leaf[-1] != '\\') *leaf++ = '\\';
    wide_join(leaf, L"*.inf");
    struct { u32 attributes, rest[10]; u16 name[260], other[14]; u32 end[4]; } found;
    uintptr_t search = FindFirstFileW(path, &found);
    if (search == UINTPTR_MAX) return 1;
    do {
        if ((found.attributes & IS_FOLDER) || leaf - path + wide_length(found.name) >= INF_PATH) continue;
        wide_join(leaf, found.name);
        drivers_of_file(path, type, ids, d);
    } while (FindNextFileW(search, &found));
    FindClose(search);
    return 1;
}
int WIN(SetupDiDestroyDriverInfoList, 12) SetupDiDestroyDriverInfoList(uintptr_t handle, DeviceInfo *info, u32 type) {
    (void)type;
    Device *d = set_part(handle, info);
    if (d) drivers_free(d);
    return d != NULL;
}
enum { DRIVER_OLD = offsetof(DriverInfo, date) };
static int driver_out(const Driver *one, DriverInfo *out) {
    if (!out || (out->size != sizeof *out && out->size != DRIVER_OLD)) return inf_fail(E_PARAM);
    u32 size = out->size;
    __builtin_memcpy(out, &one->info, size);
    out->size = size;
    return 1;
}
int WIN(SetupDiEnumDriverInfoW, 20)
    SetupDiEnumDriverInfoW(uintptr_t handle, DeviceInfo *info, u32 type, u32 index, DriverInfo *out) {
    (void)type;
    Device *d = set_part(handle, info);
    if (!d) return 0;
    Driver *one = d->drivers;
    while (one && index--) one = one->next;
    return one ? driver_out(one, out) : inf_fail(E_END);
}
static Driver *driver_of(const Device *d, const DriverInfo *info) {
    for (Driver *one = d->drivers; info && one; one = one->next)
        if (info->reserved == (uintptr_t)one) return one;
    // A program may name one by its texts alone.
    for (Driver *one = d->drivers; info && one; one = one->next)
        if (wide_equal(info->name, one->info.name) && wide_equal(info->provider, one->info.provider)) return one;
    return NULL;
}
int WIN(SetupDiSetSelectedDriverW, 12) SetupDiSetSelectedDriverW(uintptr_t handle, DeviceInfo *info, DriverInfo *in) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    Driver *one = driver_of(d, in);
    if (in && !one) return inf_fail(E_PARAM);
    d->selected = one;
    return 1;
}
int WIN(SetupDiGetSelectedDriverW, 12) SetupDiGetSelectedDriverW(uintptr_t handle, DeviceInfo *info, DriverInfo *out) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    return d->selected ? driver_out(d->selected, out) : inf_fail(E_NO_DRIVER_SELECTED);
}
int WIN(SetupDiGetDriverInfoDetailW, 24)
    SetupDiGetDriverInfoDetailW(uintptr_t handle, DeviceInfo *info, DriverInfo *in, uint8_t *out, u32 size, u32 *required) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    Driver *one = driver_of(d, in);
    if (!one) return inf_fail(E_PARAM);
    u32 ids = 0;
    while (one->ids[ids]) ids += wide_length(one->ids + ids) + 1;
    u32 first = wide_length(one->ids) + 1, start = offsetof(DriverDetail, hardware), all = start + (ids + 1) * 2;
    if (required) *required = all;
    if (!out) return size ? inf_fail(E_PARAM) : inf_fail(E_SMALL);
    DriverDetail *to = (DriverDetail *)out;
    if (size < sizeof *to || to->size != sizeof *to) return inf_fail(E_PARAM);
    __builtin_memset(out + 4, 0, start - 4);
    __builtin_memcpy(out + DETAIL_DATE, &one->info.date, 8);
    u32 more[2] = {ids > first ? first : 0, ids > first ? ids - first + 1 : 0};
    __builtin_memcpy(out + DETAIL_COMPATIBLE, more, 8);
    __builtin_memcpy(to->section, one->section, sizeof to->section);
    __builtin_memcpy(to->inf, one->inf, sizeof to->inf);
    __builtin_memcpy(to->name, one->info.name, sizeof to->name);
    to->hardware[0] = 0;
    if (size < all) return inf_fail(E_SMALL);
    __builtin_memcpy(out + start, one->ids, (ids + 1) * 2);
    return 1;
}
static int device_install(uintptr_t handle, DeviceInfo *info) {
    Device *d = set_device(handle, info);
    if (!d) return 0;
    return d->selected ? wxe_install_driver(d->selected->inf) : inf_fail(E_NO_DRIVER_SELECTED);
}
int WIN(SetupDiInstallDevice, 8) SetupDiInstallDevice(uintptr_t handle, DeviceInfo *info) {
    return device_install(handle, info);
}
int WIN(SetupDiCallClassInstaller, 12) SetupDiCallClassInstaller(u32 work, uintptr_t handle, DeviceInfo *info) {
    enum { INSTALL = 2, FILES = 0x15, BEST = 0x17, ALLOW = 0x18, INTERFACES = 0x20, COINSTALLERS = 0x22 };
    Device *d = set_part(handle, info);
    if (!d) return 0;
    switch (work) {
        case INSTALL: return device_install(handle, info);
        case BEST:
            d->selected = d->drivers;
            return d->selected ? 1 : inf_fail(0xe0000228u); // ERROR_NO_COMPAT_DRIVERS
        // The files come with the package itself, and it brings no code for setups.
        case FILES: case ALLOW: case INTERFACES: case COINSTALLERS: return 1;
        default: return inf_fail(E_DO_DEFAULT);
    }
}
