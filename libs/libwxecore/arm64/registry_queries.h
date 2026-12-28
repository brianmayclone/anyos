// SPDX-License-Identifier: MIT
// Both hives use the same cursor cache and inventory as PE32+. Return
// Win32 lengths directly, without constructing temporary NT buffers.
extern int GetFileAttributesExW(const Unit *, unsigned, void *);
static long describe_key(Handle h, Inventory *inv) {
    Key key;
    long err = root_id(h) ? resolve(h, NULL, ACCESS_QUERY, 0, &key, NULL) : lookup(h, &key);
    if (err) return err;
    if (!(key.access & ACCESS_QUERY)) return DENIED;
    if (key.temporary) {
        // WIN32_FILE_ATTRIBUTE_DATA matches the prefix of WIN32_FIND_DATAW.
        FindData entry;
        if (!GetFileAttributesExW(key.path, 0, &entry)) return GetLastError();
        copy(inv->written, entry.written, 8);
    } else {
        StoreFound entry;
        if (!store_find(key.path, &entry)) return GetLastError();
        copy(inv->written, entry.written, 8);
    }
    return inventory(&key, inv, NULL);
}

EXPORT long RegQueryInfoKeyW(Handle h, Unit *cls, unsigned *class_units, unsigned *reserved,
        unsigned *subkeys, unsigned *max_key, unsigned *max_class, unsigned *values,
        unsigned *max_name, unsigned *max_size, unsigned *security, unsigned *last_write) {
    if (reserved || (cls && !class_units)) return INVALID;
    Inventory inv = {0};
    long err = describe_key(h, &inv);
    if (err) return err;
    int short_class = cls && !*class_units;
    if (class_units) *class_units = 0;
    if (cls && !short_class) *cls = 0;
    if (subkeys) *subkeys = inv.subkeys;
    if (max_key) *max_key = inv.longest_key;
    if (max_class) *max_class = 0;
    if (values) *values = inv.values;
    if (max_name) *max_name = inv.longest_value;
    if (max_size) *max_size = inv.largest_size;
    if (security) *security = 0;
    if (last_write) copy(last_write, inv.written, 8);
    return short_class ? MORE : 0;
}

static long list_name(Handle h, Selection *pick, Unit *name, unsigned *units) {
    Handle real;
    long err = enter_list(h, pick->directory, pick->index, &real);
    if (err) return err;
    Key key;
    err = select_name(real, pick, &key);
    if (err) return err;
    if (*units <= pick->units) return MORE;
    *units = pick->units;
    copy(name, pick->name, 2 * (pick->units + 1));
    return 0;
}

EXPORT long RegEnumKeyExW(Handle h, unsigned index, Unit *name, unsigned *units,
        unsigned *reserved, Unit *cls, unsigned *class_units, unsigned *last_write) {
    if (!name || !units || reserved || (cls && !class_units)) return INVALID;
    Selection pick = {.index = index, .directory = 1};
    long err = list_name(h, &pick, name, units);
    if (err) return err;
    int short_class = cls && !*class_units;
    if (class_units) *class_units = 0;
    if (short_class) return MORE;
    if (cls) *cls = 0;
    if (last_write) {
        Handle child;
        if (!open_key(h, pick.name, ACCESS_QUERY, 0, &child, NULL)) {
            Inventory inv = {0};
            if (!describe_key(child, &inv)) later(pick.written, inv.written);
            RegCloseKey(child);
        }
        copy(last_write, pick.written, 8);
    }
    return 0;
}

EXPORT long RegEnumValueW(Handle h, unsigned index, Unit *name, unsigned *units,
        unsigned *reserved, unsigned *type, void *data, unsigned *bytes) {
    if (!name || !units || reserved || (data && !bytes)) return INVALID;
    Selection pick = {.index = index};
    long err = list_name(h, &pick, name, units);
    if (err || (!type && !bytes)) return err;
    return RegQueryValueExW(h, pick.name, NULL, type, data, bytes);
}
