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
