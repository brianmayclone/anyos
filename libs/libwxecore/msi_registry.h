// SPDX-License-Identifier: MIT
// The registrations of Windows Installer in the registry. Packages that were
// not installed by WXE's own engine publish their components only there.
// Machine installations only: the keys are writable by administrators alone.
IMPORT long RegOpenKeyExW(uintptr_t, const Unit *, unsigned, unsigned, uintptr_t *);
IMPORT long RegQueryValueExW(uintptr_t, const Unit *, unsigned *, unsigned *, void *, unsigned *);
IMPORT long RegCloseKey(uintptr_t);
enum { SOURCE_ABSENT = 1612, FEATURE_UNITS = 39, DESCRIPTOR_UNITS = 20 + FEATURE_UNITS + 1 + 20 };

// The inverse of unpack_guid: the digits of every field in reverse order.
static void pack_guid(Unit out[33], const Unit *text) {
    static const unsigned lengths[] = {8, 4, 4, 4, 12};
    ++text;
    for (unsigned field = 0; field < 5; ++field) {
        unsigned n = lengths[field];
        for (unsigned i = 0; i < n; ++i) out[field < 3 ? n - 1 - i : (i ^ 1)] = upper(text[i]);
        out += n;
        text += n + 1;
    }
    *out = 0;
}

// One string value below HKLM. The capacity counts units, and the result
// always ends with a zero. Returns the units before the end of the data.
static unsigned machine_value(const Unit *const *parts, const Unit *name, Unit *out, unsigned capacity) {
    Unit key[260];
    unsigned n = 0;
    for (; *parts; ++parts)
        for (const Unit *p = *parts; *p; ++p) {
            if (n == 259) return 0;
            key[n++] = *p;
        }
    key[n] = 0;
    uintptr_t h;
    unsigned type = 0, bytes = 2 * (capacity - 1);
    if (RegOpenKeyExW(0x80000002u, key, 0, 1, &h)) return 0;
    long error = RegQueryValueExW(h, name, NULL, &type, out, &bytes);
    RegCloseKey(h);
    if (error || (type != 1 && type != 7) || (bytes & 1)) return 0;
    out[bytes / 2] = 0;
    return bytes / 2;
}
#define USER_DATA L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\"

// The key path of a component: a file or a directory. Registry keys and
// assemblies as key paths are not resolved.
static unsigned registered_path(const Unit *product, const Unit *component, int check, Unit *out, unsigned *size) {
    Unit packed_product[33], packed_component[33], file[1025];
    pack_guid(packed_product, product);
    pack_guid(packed_component, component);
    const Unit *const key[] = {USER_DATA L"Components\\", packed_component, NULL};
    unsigned n = machine_value(key, packed_product, file, 1025);
    if (n < 3) return UNKNOWN_COMPONENT;
    if (file[1] == '?') file[1] = ':'; // counted as a shared library
    if (file[1] != ':' || file[2] != '\\') return NOT_SUPPORTED;
    if (check && GetFileAttributesW(file) == UINT32_MAX) return MISSING_FILE;
    return copy(file, out, size) ? 0 : MORE_DATA;
}

// A descriptor names product, feature and component: twenty digits, a name,
// then '>' and twenty digits, or '<' for the only component of the feature.
// Returns the units it takes, or 0.
static unsigned read_descriptor(const Unit *text, Unit product[39], Unit feature[FEATURE_UNITS], Unit component[39]) {
    unsigned n = 0, end;
    while (n < 20 && text[n]) ++n;
    if (n < 20 || !feature_guid(product, text)) return 0;
    for (end = 20; text[end] && text[end] != '>' && text[end] != '<'; ++end) {
        if (end - 20 >= FEATURE_UNITS - 1) return 0;
        feature[end - 20] = text[end];
    }
    feature[end - 20] = 0;
    if (text[end] == '>') {
        const Unit *digits = text + ++end;
        for (n = 0; n < 20; ++n, ++end)
            if (!digits[n]) return 0;
        return feature_guid(component, digits) ? end : 0;
    }
    if (text[end] != '<') return 0;
    Unit packed[33], members[64];
    pack_guid(packed, product);
    const Unit *const key[] = {USER_DATA L"Products\\", packed, L"\\Features", NULL};
    // Long lists do not fit and have more than one component anyway.
    return machine_value(key, feature, members, 64) >= 20 && feature_guid(component, members) ? end + 1 : 0;
}

int API MsiGetComponentPathW(const Unit *product, const Unit *component, Unit *out, unsigned *size);

// Nothing is installed on demand: a component is there, or its source is not.
static unsigned provide(const Unit *product, const Unit *component, int mode, Unit *out, unsigned *size) {
    const unsigned capacity = size ? *size : 0;
    unsigned status = registered_path(product, component, mode >= -1, out, size);
    if (status == UNKNOWN_COMPONENT || status == NOT_SUPPORTED) {
        // App-V packages keep their paths relative to the package, WXE's own
        // engine has its inventory. The index has both.
        if (size) *size = capacity;
        const int state = MsiGetComponentPathW(product, component, out, size);
        if (state == STATE_MORE) return MORE_DATA;
        if (state == STATE_LOCAL) return 0;
        if (state == STATE_ABSENT) status = mode >= -1 ? MISSING_FILE : 0;
    }
    return status == MISSING_FILE && mode >= 0 ? SOURCE_ABSENT : status;
}
static int known_mode(int mode) { return mode >= -4 && mode <= 0xfff; }

unsigned API MsiProvideComponentW(const Unit *product, const Unit *feature, const Unit *component, int mode,
                                  Unit *out, unsigned *size) {
    if (!guid(product) || !feature || !guid(component) || !known_mode(mode) || (out && !size)) return INVALID;
    return provide(product, component, mode, out, size);
}

unsigned API MsiProvideComponentFromDescriptorW(const Unit *descriptor, Unit *out, unsigned *size,
                                                unsigned *arguments) {
    Unit product[39], feature[FEATURE_UNITS], component[39];
    if (!descriptor || (out && !size)) return INVALID;
    unsigned units = read_descriptor(descriptor, product, feature, component);
    if (!units) return INVALID;
    if (arguments) *arguments = units;
    return provide(product, component, 0, out, size);
}

// Several products can publish the same qualifier; the value lists one
// descriptor with optional data for each of them.
static unsigned registered_qualifier(const Unit *group, const Unit *qualifier, int mode, const Unit *wanted,
                                     Unit *out, unsigned *size) {
    enum { UNITS = 4096 };
    Unit packed[33], product[39], feature[FEATURE_UNITS], component[39];
    pack_guid(packed, group);
    const Unit *const key[] = {L"Software\\Classes\\Installer\\Components\\", packed, NULL};
    Unit *list = HeapAlloc(GetProcessHeap(), 0, 2 * UNITS);
    if (!list) return NO_MEMORY;
    unsigned units = machine_value(key, qualifier, list, UNITS), status = units ? UNKNOWN_COMPONENT : INDEX_ABSENT;
    for (unsigned at = 0; at < units && list[at];) {
        if (read_descriptor(list + at, product, feature, component) && (!wanted || !compare(wanted, product)))
            status = provide(product, component, mode, out, size);
        if (!status || status == MORE_DATA) break;
        while (list[at]) ++at;
        ++at;
    }
    HeapFree(GetProcessHeap(), 0, list);
    return status;
}

unsigned API MsiProvideQualifiedComponentW(const Unit *group, const Unit *qualifier, int mode, Unit *out,
                                           unsigned *size) {
    if (!guid(group) || !qualifier || !known_mode(mode) || (out && !size)) return INVALID;
    unsigned capacity = size ? *size : 0;
    unsigned status = registered_qualifier(group, qualifier, mode, NULL, out, size);
    if (status != INDEX_ABSENT && status != UNKNOWN_COMPONENT) return status;
    if (size) *size = capacity;
    unsigned other = MsiProvideQualifiedComponentExW(group, qualifier, mode < -1 ? mode : -1, NULL, 0, 0, out, size);
    return other == UNKNOWN_COMPONENT ? status : other;
}
#undef USER_DATA
