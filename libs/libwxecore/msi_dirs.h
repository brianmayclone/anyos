// SPDX-License-Identifier: MIT
// CostFinalize computes virtual Windows paths only. Never create a directory
// or authorize file publication from the client-side Directory table.
enum { DIR_MAX = 4096, DIR_NAME = 127, DIR_PATH = 260 };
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
        {L"AdminToolsFolder", L"C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Administrative Tools"},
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
        if (same_property(base, more[j].name)) return own_path(more[j].path, buf);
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
                         unsigned *map, unsigned *stack, struct Override **out,
                         const struct Override *targets) {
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
                !(j && (c == '.' || c == '@' || (c >= '0' && c <= '9'))))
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
    for (const struct Override *p = targets; p; p = p->next) {
        unsigned index = map[dir_index(p->text, map, dirs)];
        if (!index) return 267; // ERROR_DIRECTORY
        dirs[index].override = p->text + dirs[index].key_len + 1;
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

// Prepare explicit overrides only for the chosen directory and its existing
// aliases. Descendants stay derived, so a later costing pass can move them.
static unsigned dir_targets(struct Session *state, const Unit *name, const Unit *value,
                            struct Override **targets, unsigned *storage) {
    struct Override *target = *find_override(&state->props->directories, name);
    if (!target) return 267;
    const Unit *previous = target->text;
    while (*previous++)
        ;
    unsigned n = 0;
    if (!dir_absolute(value, &n)) return 267;
    unsigned slash = value[n - 1] != '\\';
    if (n + slash >= DIR_PATH) return 267;
    *storage = state->props->storage;
    for (struct Override *dir = state->props->directories; dir; dir = dir->next) {
        unsigned key = 0;
        while (dir->text[key]) ++key;
        if (compare(previous, dir->text + key + 1)) continue;
        unsigned units = key + n + slash + 2;
        struct Override *old = *find_change(state, dir->text);
        *storage += units;
        if (old) *storage -= old->units;
        if (*storage > LIMIT / 2) return NO_MEMORY;
        struct Override *p = allocate(sizeof(*p) + units * sizeof(Unit));
        if (!p) return NO_MEMORY;
        p->units = units;
        for (unsigned i = 0; i <= key; ++i) p->text[i] = dir->text[i];
        Unit *path = p->text + key + 1;
        for (unsigned i = 0; i < n; ++i) path[i] = value[i];
        if (slash) path[n] = '\\';
        path[n + slash] = 0;
        p->next = *targets;
        *targets = p;
    }
    return 0;
}

static unsigned resolve_cost_directories(unsigned session, unsigned db, struct Database *package,
                                         const Unit *name, const Unit *value) {
    struct PropertyBlock props = {0};
    unsigned result = snapshot_changes(session, &props);
    if (result) return result;
    struct View *view = allocate(sizeof(*view));
    struct Override *pending = NULL, *targets = NULL;
    unsigned storage = 0;
    if (!view) {
        discard(props.text);
        return NO_MEMORY;
    }
    // The calling action or setter pins the session and database.
    // Avoid holding the shared cursor lock during path construction.
    lock_slots();
    struct Slot *s = lookup(session, SESSION);
    struct Slot *database = lookup(db, DATABASE);
    if (!s || !s->action_running || s->db != package ||
        (!name && (!database || database->db != package))) {
        result = finish(BAD_HANDLE);
        goto done;
    }
    if (name && (result = dir_targets(s->session, name, value, &targets, &storage))) {
        finish(0);
        goto done;
    }
    if (!action_has_rows(package, L"Directory")) {
        result = finish(0);
        goto done;
    }
    struct Stream properties = s->session->props->defaults;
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
        dir_walk(package, view, &properties, &props, dirs, map, stack, &pending, targets) : NO_MEMORY;
    if (name && result == OPEN_FAILED) result = 267;
    discard(stack);
    discard(map);
    discard(dirs);
    if (!result) {
        lock_slots();
        s = lookup(session, SESSION);
        if (!s || !s->action_running || s->session->props->revision != props.revision) {
            result = 170;
        } else {
            // All validation and allocation has succeeded. Publish properties
            // and the complete resolved hierarchy under the same lock.
            if (targets) s->session->props->storage = storage;
            while (targets) {
                struct Override *p = targets;
                targets = p->next;
                struct Override **link = find_change(s->session, p->text);
                struct Override *replaced = *link;
                p->next = replaced ? replaced->next : NULL;
                *link = p;
                discard(replaced);
            }
            struct Override *old = s->session->props->directories;
            s->session->props->directories = pending;
            pending = old;
            ++s->session->props->revision;
        }
        finish(0);
    }
done:
    free_overrides(targets);
    free_overrides(pending);
    discard(props.text);
    free_view(view);
    return result;
}

static unsigned move_directory(unsigned handle, struct Database *db, const Unit *name, const Unit *value) {
    unsigned n;
    if (!value || !dir_absolute(value, &n)) return 267;
    // Check the existing destination without creating missing folders.
    // A trailing separator can hide a file from GetFileAttributesW.
    Unit path[DIR_PATH];
    if (n > 3 && value[n - 1] == '\\') --n;
    for (unsigned i = 0; i < n; ++i) path[i] = value[i];
    path[n] = 0;
    unsigned attr = GetFileAttributesW(path);
    return attr == UINT32_MAX || (attr & (16 | 1)) == 16 ? resolve_cost_directories(handle, 0, db, name, path) : 267;
}

unsigned API MsiSetTargetPathW(unsigned handle, const Unit *name, const Unit *value) {
    if (!name || !*name || !value) return INVALID;
    unsigned slot = __atomic_load_n(&action_slot, __ATOMIC_ACQUIRE);
    int immediate = slot != UINT32_MAX && (uintptr_t)FlsGetValue(slot) == handle;
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s) return finish(BAD_HANDLE);
    if (s->session->script_mode) return finish(1627);
    // A synchronous immediate DLL action already pins this exact session.
    unsigned nested = s->action_running;
    if (nested && !immediate) return finish(170);
    if (!nested) s->action_running = 1;
    finish(0);
    unsigned status = move_directory(handle, s->db, name, value);
    if (nested) return status;
    lock_slots();
    s->action_running = 0;
    return finish(status);
}

unsigned API MsiSetTargetPathA(unsigned handle, const char *name, const char *value) {
    if (!name || !*name || !value) return INVALID;
    Unit *key = NULL, *text = NULL;
    unsigned status = install_text(name, DIR_NAME, 267, &key);
    if (!status) status = install_text(value, DIR_PATH - 1, 267, &text);
    if (!status) status = MsiSetTargetPathW(handle, key, text);
    discard(text);
    discard(key);
    return status;
}
