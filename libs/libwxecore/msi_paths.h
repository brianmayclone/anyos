// SPDX-License-Identifier: MIT
// [#file], [!file] and [$component] in formatted text: the places that
// CostFinalize has given to the files and components of the package.

static unsigned component_directory(unsigned session, unsigned db, const Unit *component, struct Message *m) {
    unsigned row = 0, n = 128;
    Unit directory[128], path[260];
    unsigned status = action_row(db, L"SELECT * FROM `Component` WHERE `Component`=?", component, &row);
    if (!status)
        status = MsiRecordGetStringW(row, 3, directory, &n);
    MsiCloseHandle(row);
    n = 260;
    if (!status)
        status = MsiGetTargetPathW(session, directory, path, &n);
    if (!status && (extend(m, n) != 0))
        return NO_MEMORY;
    for (unsigned i = 0; !status && i < n; ++i)
        append_unit(m, path[i]);
    return status;
}

// Text without a value stays empty, as before CostFinalize.
static unsigned append_place(struct Message *m, unsigned session, const Unit *key) {
    const unsigned db = MsiGetActiveDatabase(session);
    if (!db)
        return 0;
    unsigned status, row = 0, n = 128;
    if (*key == '$') status = component_directory(session, db, key + 1, m);
    else {
        Unit component[128], name[280];
        status = action_row(db, L"SELECT * FROM `File` WHERE `File`=?", key + 1, &row);
        if (!status)
            status = MsiRecordGetStringW(row, 2, component, &n);
        n = 280;
        if (!status)
            status = MsiRecordGetStringW(row, 3, name, &n);
        MsiCloseHandle(row);
        if (!status)
            status = component_directory(session, db, component, m);
        // "short|long"
        const Unit *leaf = name;
        for (unsigned i = 0; !status && i < n; ++i)
            if (name[i] == '|') leaf = name + i + 1;
        for (; !status && *leaf; ++leaf)
            if (append_unit(m, *leaf)) status = NO_MEMORY;
    }
    MsiCloseHandle(db);
    return status == NO_MEMORY ? status : 0;
}
