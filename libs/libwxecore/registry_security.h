// SPDX-License-Identifier: MIT
// Access lists of keys. A key that was given one keeps it in an entry "S" next
// to its values: whether it is protected from inheritance, then the list.
// win32/key_security.h reads and judges lists, this part stores and finds them.
enum { KEY_LIST_MACHINE = 1, KEY_LIST_ABOVE = 2, KEY_LIST_PROTECTED = 4, KEY_LIST_FIXED = 8, KEY_LIST_LIMIT = 1024 };
unsigned wxe_key_users(const void *list, int child);

static int list_file(const Key *key, unsigned end, Unit *path) {
    if (end + 3 > MAX_PATH_UNITS) return TOO_LONG;
    copy(path, key->path, end * sizeof(Unit));
    // A stored key above a volatile one keeps its list on the disk.
    unsigned last = end;
    while (last > ROOT_UNITS + 1 && path[last - 1] != '\\') --last;
    if (path[last] == 'K') copy(path, disk_root, ROOT_UNITS * sizeof(Unit));
    path[end] = '\\';
    path[end + 1] = 'S';
    path[end + 2] = 0;
    return 0;
}

// The list of a key or, with `above`, the next one above it. *bytes is 0 if
// there is none and the default of the hive applies.
static int find_list(const Key *key, int above, void *out, unsigned *bytes, unsigned *facts) {
    unsigned end = 0, hive = ROOT_UNITS + 1;
    while (key->path[end]) ++end;
    while (hive < end && key->path[hive] != '\\') ++hive;
    *bytes = 0;
    *facts = key->root == USER ? 0 : KEY_LIST_MACHINE;
    if (key->system || key->package) {
        *facts |= KEY_LIST_FIXED;
        return 0;
    }
    if (above) *facts |= KEY_LIST_ABOVE;
    for (int level = 0; end > ROOT_UNITS; ++level) {
        Unit path[MAX_PATH_UNITS];
        if (level || !above) {
            int err = list_file(key, end, path);
            if (err) return err;
            if (stored(path)) {
                uint32_t record[1 + KEY_LIST_LIMIT / 4];
                unsigned size;
                if (key_get(path, 0, record, sizeof record, &size)) {
                    if (size <= 4 || size > sizeof record) return CORRUPT;
                    *bytes = size - 4;
                    copy(out, record + 1, size - 4);
                    if (level) *facts |= KEY_LIST_ABOVE;
                    else if (record[0]) *facts |= KEY_LIST_PROTECTED;
                    return 0;
                }
                unsigned error = GetLastError();
                if (error != MISSING && error != PATH_NOT_FOUND) return error ? (int)error : DENIED;
                if (end <= hive) break;
                while (key->path[--end] != '\\') {}
                continue;
            }
            Handle file = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
            if (file != (Handle)-1) {
                unsigned protection, got = 0;
                uint64_t size = 0;
                int ok = GetFileSizeEx(file, &size) && size > 4 && size <= 4 + KEY_LIST_LIMIT &&
                         ReadFile(file, &protection, 4, &got, NULL) && got == 4 &&
                         ReadFile(file, out, (unsigned)size - 4, &got, NULL) && got == size - 4;
                CloseHandle(file);
                if (!ok) return CORRUPT;
                *bytes = got;
                if (level) *facts |= KEY_LIST_ABOVE;
                else if (protection) *facts |= KEY_LIST_PROTECTED;
                return 0;
            }
            unsigned error = GetLastError();
            if (error != MISSING && error != PATH_NOT_FOUND) return error ? (int)error : DENIED;
        }
        if (end <= hive) break;
        while (key->path[--end] != '\\') {}
    }
    return 0;
}

// What an ordinary account may do in a key of the machine
static int users_rights(const Key *key, unsigned *rights) {
    uint32_t list[KEY_LIST_LIMIT / 4];
    unsigned bytes, facts;
    int err = find_list(key, 0, list, &bytes, &facts);
    if (!err) *rights = bytes ? wxe_key_users(list, !!(facts & KEY_LIST_ABOVE)) : 0x20019;
    return err;
}

int wxe_key_list(Handle h, unsigned need, int above, void *out, unsigned *bytes, unsigned *facts) {
    Key key;
    int err = resolve(h, &key, need);
    if (err) return err;
    if ((key.access & need) != need) return DENIED;
    return find_list(&key, above, out, bytes, facts);
}

int wxe_key_store(Handle h, const void *list, unsigned bytes, unsigned protection) {
    Key key;
    unsigned uid, end = 0, wrote = 0;
    int err = resolve(h, &key, 0x40000); // WRITE_DAC
    if (err) return err;
    if (!(key.access & 0x40000) || key.system || key.package || !key.path[0]) return DENIED;
    if (!principal(&uid) || (key.root != USER && !administrator(uid))) return DENIED;
    if (bytes > KEY_LIST_LIMIT) return UNSUPPORTED;
    while (key.path[end]) ++end;
    Unit path[MAX_PATH_UNITS], temp[260];
    Handle file;
    if ((err = list_file(&key, end, path))) return err;
    if (stored(path)) {
        if (!key_put(path, &protection, 4, list, bytes, 0)) return (int)GetLastError();
        changed(key.path, 8);
        return 0;
    }
    if ((err = staging_file(&key, temp, &file))) return err;
    uint32_t record[1 + KEY_LIST_LIMIT / 4];
    record[0] = protection;
    copy(record + 1, list, bytes);
    if (!WriteFile(file, record, 4 + bytes, &wrote, NULL) || wrote != 4 + bytes) err = 29;
    if (!CloseHandle(file)) err = 29;
    if (!err && !MoveFileExW(temp, path, 1)) err = DENIED;
    if (err) DeleteFileW(temp);
    else changed(key.path, 8); // REG_NOTIFY_CHANGE_SECURITY
    return err;
}
