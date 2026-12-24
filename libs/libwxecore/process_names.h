// SPDX-License-Identifier: MIT
// Paths of programs and their libraries, shared by PE32 and PE32+. The
// includer provides names_own_process, kernel_process, close_process and NAMES_API.
static unsigned module_path(uintptr_t process, uintptr_t module, void *out, unsigned cap, int wide) {
    if (!out || !cap)
        return refuse(87);
    if (!names_own_process(process)) {
        if (!process) return refuse(6);
        uintptr_t own = kernel_process(process);
        if (cap > 0xffff) cap = 0xffff;
        // A library is named by its base at the start of a buffer of our own.
        uint16_t path[1024];
        uint64_t base = module;
        __builtin_memcpy(path, &base, sizeof base);
        unsigned count = !own ? 0 : module ? WxeProcessQuery(own, (wide ? 7 : 8) | 1024 << 8, path)
                                           : WxeProcessQuery(own, (wide ? 5 : 6) | cap << 8, out);
        if (module && count) {
            if (count > cap) count = cap;
            unsigned text = count < cap ? count : cap - 1;
            __builtin_memcpy(out, path, wide ? 2 * text : text);
            if (wide) ((uint16_t *)out)[text] = 0;
            else ((char *)out)[text] = 0;
        }
        if (own && own != process) close_process(own);
        if (count >= cap) SetLastError(122);
        return count;
    }
    unsigned count = wide ? GetModuleFileNameW(module, out, cap) : GetModuleFileNameA(module, out, cap);
    if (!count)
        return refuse(6);
    if (count >= cap)
        SetLastError(122);
    return count;
}

NAMES_API(K32GetModuleFileNameExW, 16) unsigned K32GetModuleFileNameExW(uintptr_t process, uintptr_t module, uint16_t *out, unsigned cap) {
    return module_path(process, module, out, cap, 1);
}
NAMES_API(K32GetModuleFileNameExA, 16) unsigned K32GetModuleFileNameExA(uintptr_t process, uintptr_t module, char *out, unsigned cap) {
    return module_path(process, module, out, cap, 0);
}

// The loader reports an absolute DOS path for images inside WXE's sole
// C: volume and an absolute anyOS path for binaries launched outside it.
// Keep the two device namespaces distinct and preserve the executable name.
static unsigned device_path(uintptr_t process, void *out, unsigned cap, int wide) {
    unsigned n = module_path(process, 0, out, cap, wide);
    if (!n)
        return 0;
    uint16_t *w = out;
    unsigned char *a = out;
    unsigned first = wide ? w[0] : a[0];
    unsigned skip = 0;
    const char *device = "\\Device\\AnyOSRoot";
    if (first != '/') {
        if (n < 3 || (first != 'C' && first != 'c') ||
            (wide ? w[1] : a[1]) != ':' || (wide ? w[2] : a[2]) != '\\')
            return refuse(n >= cap ? 122 : 161);
        device = "\\Device\\HarddiskVolume1";
        skip = 2;
    }
    unsigned prefix = 0;
    while (device[prefix]) ++prefix;
    if (prefix >= cap || n - skip >= cap - prefix) {
        if (wide) w[0] = 0;
        else a[0] = 0;
        return refuse(122);
    }
    // Shift the suffix, including the terminator, backwards in place.
    for (unsigned i = n + 1; i > skip; ) {
        --i;
        unsigned j = i - skip + prefix;
        if (wide) w[j] = w[i] == '/' ? '\\' : w[i];
        else a[j] = a[i] == '/' ? '\\' : a[i];
    }
    for (unsigned i = 0; i < prefix; ++i) {
        if (wide) w[i] = device[i];
        else a[i] = device[i];
    }
    return prefix + n - skip;
}

NAMES_API(K32GetProcessImageFileNameW, 12) unsigned K32GetProcessImageFileNameW(uintptr_t process, uint16_t *out, unsigned cap) {
    return device_path(process, out, cap, 1);
}
NAMES_API(K32GetProcessImageFileNameA, 12) unsigned K32GetProcessImageFileNameA(uintptr_t process, char *out, unsigned cap) {
    return device_path(process, out, cap, 0);
}

static int image_path(uintptr_t process, unsigned flags, void *out, unsigned *size, int wide) {
    if (!size || !out || flags > 1)
        return refuse(87);
    unsigned count = flags ? device_path(process, out, *size, wide)
                           : module_path(process, 0, out, *size, wide);
    if (!count || count >= *size)
        return 0;
    *size = count;
    return 1;
}

NAMES_API(QueryFullProcessImageNameW, 16) int QueryFullProcessImageNameW(uintptr_t process, unsigned flags, uint16_t *out, unsigned *size) {
    return image_path(process, flags, out, size, 1);
}
NAMES_API(QueryFullProcessImageNameA, 16) int QueryFullProcessImageNameA(uintptr_t process, unsigned flags, char *out, unsigned *size) {
    return image_path(process, flags, out, size, 0);
}
