// SPDX-License-Identifier: MIT
// CostFinalize computes virtual Windows paths only. Never create a directory
// or authorize file publication from the client-side Directory table.
enum { DIR_MAX = 4096, DIR_NAME = 72, DIR_PATH = 260 };
struct CostDirectory {
    Unit key[DIR_NAME + 1];
    unsigned key_len, parent, leaf, preset, state;
    const Unit *override, *result;
};

static int dir_text(const struct Database *db, unsigned id, Unit *dst, unsigned capacity) {
    if (!id || id >= db->pool.n / 4)
        return 0;
    unsigned start = db->offsets[id], bytes = db->offsets[id + 1] - start;
    if (!bytes || bytes > 4 * (capacity - 1))
        return 0;
    const Byte *src = db->data.p + start;
    unsigned n = 0;
    while (n < bytes && n + 1 < capacity && src[n] && src[n] < 128) {
        dst[n] = src[n];
        ++n;
    }
    if (n < bytes) {
        int count = MultiByteToWideChar(db->codepage, 0, (const char *)src, bytes, dst, capacity - 1);
        if (count <= 0 || (unsigned)count >= capacity)
            return 0;
        n = count;
        for (unsigned i = 0; i < n; ++i)
            if (!dst[i]) return 0;
    }
    dst[n] = 0;
    return (int)n;
}

// A target or source part is either ".", a single name or short|long.
// Validate both halves before choosing the long target spelling.
static int dir_leaf(const Unit *s, unsigned n) {
    if (!n || n > 255 || s[0] == ' ' || s[n - 1] == ' ' || s[n - 1] == '.')
        return 0;
    for (unsigned i = 0; i < n; ++i) {
        Unit c = s[i];
        if (c < 32 || c == '/' || c == '\\' || c == ':' || c == '?' || c == '*' ||
            c == '|' || c == '<' || c == '>' || c == '"')
            return 0;
    }
    unsigned stem = 0;
    while (stem < n && s[stem] != '.') ++stem;
    if (stem == 3 || stem == 4) {
        Unit a = upper(s[0]), b = upper(s[1]), c = upper(s[2]);
        if (stem == 3 && ((a == 'C' && b == 'O' && c == 'N') ||
                          (a == 'N' && b == 'U' && c == 'L') ||
                          (a == 'A' && b == 'U' && c == 'X') ||
                          (a == 'P' && b == 'R' && c == 'N')))
            return 0;
        if (stem == 4 && s[3] >= '0' && s[3] <= '9' &&
            ((a == 'C' && b == 'O' && c == 'M') || (a == 'L' && b == 'P' && c == 'T')))
            return 0;
    }
    return 1;
}

static const Unit *dir_spelling(Unit *field) {
    if (field[0] == '.' && !field[1])
        return field + 1;
    unsigned n = 0;
    while (field[n] && field[n] != '|') ++n;
    if (!dir_leaf(field, n))
        return NULL;
    if (field[n]) {
        if (n > 12) return NULL;
        field += n + 1;
        n = 0;
        while (field[n]) ++n;
        if (!dir_leaf(field, n)) return NULL;
    }
    return field;
}

static const Unit *dir_target(Unit *field) {
    for (unsigned i = 0; field[i]; ++i) {
        if (field[i] == ':') {
            field[i] = 0;
            if (!dir_spelling(field + i + 1)) return NULL;
            break;
        }
    }
    return dir_spelling(field);
}

static const Unit *dir_standard(const Unit *key, Unit *buf) {
    // Match the WXE shell and the transaction's virtual folder aliases.
    static const struct { const Unit *name, *path; } more[] = {
        {L"System16Folder", L"C:\\Windows\\System"},
        {L"TempFolder", L"C:\\Users\\Default\\AppData\\Local\\Temp"},
        {L"AdminToolsFolder", L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Administrative Tools"},
        {L"StartupFolder", L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup"},
        {L"SendToFolder", L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\SendTo"},
        {L"TemplateFolder", L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Templates"},
        {L"FavoritesFolder", L"C:\\Users\\Default\\Favorites"},
        {L"MyPicturesFolder", L"C:\\Users\\Default\\Pictures"},
        {L"USERPROFILE", L"C:\\Users\\Default"},
        {L"ALLUSERSPROFILE", L"C:\\ProgramData"},
        {L"GlobalAssemblyCache", L"C:\\Windows\\assembly"}
    };
    Unit base[DIR_NAME + 1];
    unsigned i = 0;
    while (key[i] && key[i] != '.') {
        base[i] = key[i];
        ++i;
    }
    base[i] = 0;
    // Merge-module identifiers append a GUID with underscore separators.
    while (key[i]) {
        if (key[i++] != '.') return NULL;
        for (unsigned j = 0; j < 36; ++j) {
            Unit c = upper(key[i++]);
            int sep = j == 8 || j == 13 || j == 18 || j == 23;
            if (sep ? c != '_' : !((c >= '0' && c <= '9') || (c >= 'A' && c <= 'F')))
                return NULL;
        }
    }
    for (unsigned j = 0; j < sizeof more / sizeof more[0]; ++j)
        if (same_property(base, more[j].name)) return more[j].path;
    return standard_property(base, buf);
}

static int dir_absolute(const Unit *path, unsigned *length) {
    if (upper(path[0]) < 'A' || upper(path[0]) > 'Z' || path[1] != ':' || path[2] != '\\')
        return 0;
    unsigned start = 3, i = 3;
    while (i < DIR_PATH && path[i]) {
        if (path[i] == '\\') {
            if (!dir_leaf(path + start, i - start)) return 0;
            start = i + 1;
        }
        ++i;
    }
    if (i == DIR_PATH || (i != start && !dir_leaf(path + start, i - start))) return 0;
    *length = i;
    return 1;
}

static unsigned dir_build(struct Database *db, struct CostDirectory *dir,
                          const Unit *parent, struct Override **out, unsigned *budget) {
    Unit field[256], standard[DIR_PATH], preset[DIR_PATH];
    if (!dir_text(db, dir->leaf, field, 256))
        return OPEN_FAILED;
    const Unit *suffix = dir_target(field);
    if (!suffix)
        return OPEN_FAILED;
    const Unit *path = dir->override;
    if (!path || !*path) path = dir_standard(dir->key, standard);
    if (!path && !dir->override && dir->preset) {
        if (!dir_text(db, dir->preset, preset, DIR_PATH))
            return OPEN_FAILED;
        path = preset;
    }
    if (!parent || path) suffix = L"";
    if (!path) path = parent ? parent : L"C:\\";
    unsigned n = 0, m = 0;
    while (suffix[m]) ++m;
    if (!dir_absolute(path, &n))
        return OPEN_FAILED;
    unsigned slash = path[n - 1] != '\\';
    unsigned length = n + slash + m + (m != 0);
    if (length >= DIR_PATH)
        return OPEN_FAILED;
    unsigned units = dir->key_len + 2 + length;
    if (units > *budget)
        return NO_MEMORY;
    struct Override *node = allocate(sizeof(*node) + units * sizeof(Unit));
    if (!node)
        return NO_MEMORY;
    *budget -= units;
    node->units = units;
    node->next = *out;
    *out = node;
    for (unsigned i = 0; i <= dir->key_len; ++i)
        node->text[i] = dir->key[i];
    Unit *value = node->text + dir->key_len + 1;
    for (unsigned i = 0; i < n; ++i)
        value[i] = path[i];
    if (slash) value[n++] = '\\';
    for (unsigned i = 0; i < m; ++i)
        value[n++] = suffix[i];
    if (m) value[n++] = '\\';
    value[n] = 0;
    dir->result = value;
    return 0;
}

// A bounded index on the exact identifier spelling. A repeated key must
// be rejected even if a damaged package uses a different string-pool ID.
static unsigned dir_index(const Unit *key, unsigned *map, struct CostDirectory *dirs) {
    unsigned hash = 0;
    for (unsigned i = 0; key[i]; ++i) hash = hash * 31 + key[i];
    hash %= DIR_MAX * 2;
    while (map[hash] && !same_property(dirs[map[hash]].key, key))
        hash = (hash + 1) % (DIR_MAX * 2);
    return hash;
}

static unsigned dir_walk(struct Database *db, const struct View *v, const struct Stream *properties,
                         const struct PropertyBlock *props, struct CostDirectory *dirs,
                         unsigned *map, unsigned *stack, struct Override **out) {
    Unit key[DIR_NAME + 1];
    unsigned n = v->rows, root = 0;
    for (unsigned i = 1; i <= n; ++i) {
        struct CostDirectory *d = &dirs[i];
        const Byte *row = v->data.p + 2 * (i - 1);
        d->key_len = dir_text(db, u16(row), d->key, DIR_NAME + 1);
        if (!d->key_len) return OPEN_FAILED;
        for (unsigned j = 0; j < d->key_len; ++j) {
            Unit c = upper(d->key[j]);
            if (c != '_' && !(c >= 'A' && c <= 'Z') &&
                !(j && (c == '.' || (c >= '0' && c <= '9'))))
                return OPEN_FAILED;
        }
        unsigned slot = dir_index(d->key, map, dirs);
        if (map[slot]) return OPEN_FAILED;
        map[slot] = i;
        if (same_property(d->key, L"TARGETDIR")) root = i;
        d->parent = u16(row + 2 * n);
        d->leaf = u16(row + 4 * n);
    }
    if (!root) return OPEN_FAILED;
    for (unsigned i = 1; i <= n; ++i) {
        struct CostDirectory *d = &dirs[i];
        if (!d->parent) {
            if (i != root) return OPEN_FAILED;
            continue;
        }
        if (!dir_text(db, d->parent, key, DIR_NAME + 1)) return OPEN_FAILED;
        d->parent = map[dir_index(key, map, dirs)];
        if (!d->parent) return OPEN_FAILED;
        if (i == root) {
            if (d->parent != i) return OPEN_FAILED;
            d->parent = 0;
        }
    }

    // Property table defaults apply only to matching Directory keys. The
    // generated values from a previous costing pass are never overrides.
    for (unsigned i = 0; i < properties->n / 2; i += 2) {
        unsigned id = u16(properties->p + i);
        if (!dir_text(db, id, key, DIR_NAME + 1)) continue;
        unsigned index = map[dir_index(key, map, dirs)];
        if (index) {
            if (dirs[index].preset) return OPEN_FAILED;
            dirs[index].preset = u16(properties->p + properties->n / 2 + i);
        }
    }
    const Unit *drive = NULL;
    for (unsigned i = 0; i < props->units;) {
        const Unit *name = props->text + i;
        while (i < props->units && props->text[i]) ++i;
        if (i == props->units) return OPEN_FAILED;
        const Unit *value = props->text + ++i;
        while (i < props->units && props->text[i]) ++i;
        if (i == props->units) return OPEN_FAILED;
        ++i;
        if (same_property(name, L"ROOTDRIVE")) drive = value;
        unsigned index = map[dir_index(name, map, dirs)];
        if (index) dirs[index].override = value;
    }
    if (drive && *drive && !dirs[root].override && !dirs[root].preset)
        dirs[root].override = drive;

    // Iterative ancestry walk validates even overridden subtrees. A cycle,
    // a missing parent or an invalid name discards the whole provisional list.
    unsigned budget = LIMIT / 2;
    for (unsigned i = 1; i <= n; ++i) {
        unsigned count = 0, at = i;
        while (at && !dirs[at].state) {
            dirs[at].state = 1;
            stack[count++] = at;
            at = dirs[at].parent;
        }
        if (at && dirs[at].state == 1) return OPEN_FAILED;
        while (count) {
            struct CostDirectory *d = &dirs[stack[--count]];
            unsigned result = dir_build(db, d, dirs[d->parent].result, out, &budget);
            if (result) return result;
            d->state = 2;
        }
    }
    return 0;
}

static unsigned resolve_cost_directories(unsigned session, unsigned db, struct Database *package) {
    struct PropertyBlock props = {0};
    unsigned result = snapshot_changes(session, &props);
    if (result) return result;
    struct View *view = allocate(sizeof(*view));
    struct Override *pending = NULL;
    if (!view) {
        discard(props.text);
        return NO_MEMORY;
    }
    // dispatch_action pins the session, property stream and database.
    // Avoid holding the shared cursor lock during path construction.
    lock_slots();
    struct Slot *s = lookup(session, SESSION);
    struct Slot *database = lookup(db, DATABASE);
    if (!s || !s->action_running || !database || s->db != package || database->db != package) {
        result = finish(BAD_HANDLE);
        goto done;
    }
    if (!action_has_rows(package, L"Directory")) {
        result = finish(0);
        goto done;
    }
    struct Stream properties = s->session->properties;
    if (!open_table(package, view, L"Directory") || view->fields != 3 ||
        !view->rows || view->rows > DIR_MAX ||
        !cost_column(package, view, 0, L"Directory", 2, 1) ||
        !cost_column(package, view, 1, L"Directory_Parent", 2, 1) ||
        !cost_column(package, view, 2, L"DefaultDir", 2, 1) ||
        view->columns[0].binary || view->columns[1].binary || view->columns[2].binary ||
        !view->columns[0].primary || view->columns[1].primary || view->columns[2].primary) {
        result = finish(OPEN_FAILED);
        goto done;
    }
    finish(0);
    struct CostDirectory *dirs = allocate((view->rows + 1) * sizeof(*dirs));
    unsigned *map = allocate(2 * DIR_MAX * sizeof(*map));
    unsigned *stack = allocate(view->rows * sizeof(*stack));
    result = dirs && map && stack ?
        dir_walk(package, view, &properties, &props, dirs, map, stack, &pending) : NO_MEMORY;
    discard(stack);
    discard(map);
    discard(dirs);
    if (!result) {
        lock_slots();
        s = lookup(session, SESSION);
        if (!s || !s->action_running || s->session->revision != props.revision) {
            result = 170;
        } else {
            struct Override *old = s->session->directories;
            s->session->directories = pending;
            pending = old;
            ++s->session->revision;
        }
        finish(0);
    }
done:
    free_overrides(pending);
    discard(props.text);
    free_view(view);
    return result;
}
