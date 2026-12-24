// SPDX-License-Identifier: MIT
// PE32 MSI ANSI entry points use the same handles and query engine as their
// UTF-16 counterparts. CP_ACP can be multibyte, including in file names.
#ifdef _M_IX86
static unsigned open_msi_ansi(const char *file, unsigned *out, int package) {
    if (!out || !file || !*file) return INVALID;
    *out = 0;
    Unit *path = NULL;
    unsigned status = install_text(file, 32767, 1619, &path);
    if (!status)
        status = package ? MsiOpenPackageW(path, out) : MsiOpenDatabaseW(path, NULL, out);
    discard(path);
    return status;
}

unsigned API MsiOpenPackageA(const char *file, unsigned *out) {
    return open_msi_ansi(file, out, 1);
}

unsigned API MsiOpenDatabaseA(const char *file, const char *mode, unsigned *out) {
    // The persistence argument can be an integer sentinel, not a string.
    // The database engine currently supports only MSIDBOPEN_READONLY.
    if (!out || !file || !*file) return INVALID;
    *out = 0;
    if (mode) return NOT_SUPPORTED;
    return open_msi_ansi(file, out, 0);
}

unsigned API MsiDatabaseOpenViewA(unsigned db, const char *query, unsigned *out) {
    if (!out || !query) return INVALID;
    *out = 0;
    Unit *sql = NULL;
    unsigned status = install_text(query, 32767, BAD_QUERY, &sql);
    if (!status) status = MsiDatabaseOpenViewW(db, sql, out);
    discard(sql);
    return status;
}

unsigned API MsiSetPropertyA(unsigned handle, const char *name, const char *value) {
    if (!name || !*name) return INVALID;
    Unit *key = NULL, *text = NULL;
    unsigned status = install_text(name, 255, INVALID, &key);
    if (!status && value) status = install_text(value, 32767, INVALID, &text);
    if (!status) status = MsiSetPropertyW(handle, key, text);
    discard(text);
    discard(key);
    return status;
}

unsigned API MsiRecordGetStringA(unsigned record, unsigned field, char *out, unsigned *size) {
    if (!size) return INVALID;
    // The public length is measured in bytes excluding the terminator.
    // Retry once if another thread grew the record between the two reads.
    for (unsigned attempt = 0; attempt < 2; ++attempt) {
        unsigned n = 0;
        unsigned status = MsiRecordGetStringW(record, field, NULL, &n);
        if (status) return status;
        if (n >= INT32_MAX / sizeof(Unit)) return NO_MEMORY;
        Unit *wide = allocate((n + 1) * sizeof(Unit));
        if (!wide) return NO_MEMORY;
        ++n;
        status = MsiRecordGetStringW(record, field, wide, &n);
        if (status != MORE_DATA) {
            if (!status) status = copy_property_a(wide, n, out, size);
            discard(wide);
            return status;
        }
        discard(wide);
    }
    return 1627; // ERROR_FUNCTION_FAILED, no stable value to convert
}
#endif

#ifdef _M_X64
enum { COMPONENT_PATH = 1024 };
static unsigned component_path_a(unsigned status, const Unit *path, unsigned units, char *out, unsigned *size) {
    return status || !size ? status : copy_property_a(path, units, out, size);
}

unsigned API MsiProvideQualifiedComponentExA(const char *group, const char *qualifier, int mode, const char *product,
                                             unsigned reserved1, unsigned reserved2, char *out, unsigned *size) {
    Unit *id = NULL, *name = NULL, *owner = NULL, path[COMPONENT_PATH];
    unsigned units = COMPONENT_PATH, status = INVALID;
    if (group && qualifier && !(out && !size)) {
        status = install_text(group, 38, INVALID, &id);
        if (!status) status = install_text(qualifier, 255, INVALID, &name);
        if (!status && product) status = install_text(product, 38, INVALID, &owner);
        if (!status)
            status = MsiProvideQualifiedComponentExW(id, name, mode, owner, reserved1, reserved2, path, &units);
        status = component_path_a(status, path, units, out, size);
    }
    discard(id);
    discard(name);
    discard(owner);
    return status;
}

unsigned API MsiProvideQualifiedComponentA(const char *group, const char *qualifier, int mode, char *out,
                                           unsigned *size) {
    Unit *id = NULL, *name = NULL, path[COMPONENT_PATH];
    unsigned units = COMPONENT_PATH, status = INVALID;
    if (group && qualifier && !(out && !size)) {
        status = install_text(group, 38, INVALID, &id);
        if (!status) status = install_text(qualifier, 255, INVALID, &name);
        if (!status) status = MsiProvideQualifiedComponentW(id, name, mode, path, &units);
        status = component_path_a(status, path, units, out, size);
    }
    discard(id);
    discard(name);
    return status;
}

unsigned API MsiProvideComponentA(const char *product, const char *feature, const char *component, int mode,
                                  char *out, unsigned *size) {
    Unit *owner = NULL, *name = NULL, *id = NULL, path[COMPONENT_PATH];
    unsigned units = COMPONENT_PATH, status = INVALID;
    if (product && feature && component && !(out && !size)) {
        status = install_text(product, 38, INVALID, &owner);
        if (!status) status = install_text(feature, 38, INVALID, &name);
        if (!status) status = install_text(component, 38, INVALID, &id);
        if (!status) status = MsiProvideComponentW(owner, name, id, mode, path, &units);
        status = component_path_a(status, path, units, out, size);
    }
    discard(owner);
    discard(name);
    discard(id);
    return status;
}

unsigned API MsiProvideComponentFromDescriptorA(const char *descriptor, char *out, unsigned *size,
                                                unsigned *arguments) {
    // Descriptors consist of ASCII characters, so the units used are bytes.
    Unit *text = NULL, path[COMPONENT_PATH];
    unsigned units = COMPONENT_PATH;
    if (!descriptor || (out && !size)) return INVALID;
    unsigned status = install_text(descriptor, 32767, INVALID, &text);
    if (!status) status = MsiProvideComponentFromDescriptorW(text, path, &units, arguments);
    discard(text);
    return component_path_a(status, path, units, out, size);
}

unsigned API MsiGetProductCodeA(const char *component, char *product) {
    Unit *id = NULL, code[39];
    if (!component || !product) return INVALID;
    unsigned status = install_text(component, 38, INVALID, &id);
    if (!status) status = MsiGetProductCodeW(id, code);
    discard(id);
    for (unsigned i = 0; !status && i < 39; ++i) product[i] = (char)code[i];
    return status;
}

// Features of installed packages have a state, but the original package that
// a repair needs is not kept. Nothing changes, and the caller is told so.
unsigned API MsiReinstallFeatureW(const Unit *product, const Unit *feature, unsigned mode) {
    (void)mode;
    const int state = MsiQueryFeatureStateW(product, feature);
    if (state == STATE_INVALID) return INVALID;
    if (state == STATE_LOCAL || state == 1) return 1603; // ERROR_INSTALL_FAILURE
    return state == STATE_ABSENT ? 1606 /* ERROR_UNKNOWN_FEATURE */ : UNKNOWN_PRODUCT;
}
unsigned API MsiReinstallFeatureA(const char *product, const char *feature, unsigned mode) {
    Unit *code = NULL, *name = NULL;
    if (!product || !feature) return INVALID;
    unsigned status = install_text(product, 38, INVALID, &code);
    if (!status) status = install_text(feature, 38, INVALID, &name);
    if (!status) status = MsiReinstallFeatureW(code, name, mode);
    discard(code);
    discard(name);
    return status;
}
#endif
