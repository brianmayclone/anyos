// SPDX-License-Identifier: MIT
// Package-backed MSI sessions. Property changes never alter the source
// database and remain private to one live installation handle.
struct Override {
    struct Override *next;
    unsigned units;
    Unit text[];
};
struct Session {
    struct Stream properties;
    struct Override *changes;
    unsigned storage;
};
static void release_session(struct Session *session) {
    if (!session)
        return;
    while (session->changes) {
        struct Override *node = session->changes;
        session->changes = node->next;
        discard(node);
    }
    discard(session->properties.p);
    discard(session);
}

unsigned API MsiOpenPackageW(const Unit *file, unsigned *out) {
    if (!out || !file || !*file)
        return INVALID;
    *out = 0;
    struct Database *db;
    unsigned result = load_storage(file, &db);
    if (result)
        return result;
    struct Session *session = allocate(sizeof(*session));
    if (!session || !decode_db(db) || !stream(db, L"Property", &session->properties) ||
        !session->properties.n || session->properties.n % 4 || session->properties.n > 65536 * 4) {
        unsigned error = session ? OPEN_FAILED : NO_MEMORY;
        release_session(session);
        release_db(db);
        return error;
    }
    lock_slots();
    unsigned handle = add_slot(SESSION, db, NULL, 0);
    release_db(db);
    if (!handle) {
        release_session(session);
        return finish(NO_MEMORY);
    }
    slots[handle % SLOTS].session = session;
    *out = handle;
    return finish(0);
}

unsigned API MsiGetActiveDatabase(unsigned handle) {
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    return finish(s ? add_slot(DATABASE, s->db, NULL, 0) : 0);
}

static struct Override **find_change(struct Session *session, const Unit *name) {
    struct Override **node = &session->changes;
    while (*node) {
        unsigned n = 0;
        while (name[n] && (*node)->text[n] == name[n])
            ++n;
        if (!name[n] && !(*node)->text[n])
            break;
        node = &(*node)->next;
    }
    return node;
}

unsigned API MsiSetPropertyW(unsigned handle, const Unit *name, const Unit *value) {
    if (!name || !*name)
        return INVALID;
    unsigned key = 0, len = 0;
    while (name[key])
        if (++key > 255)
            return INVALID;
    while (value && value[len])
        if (++len > 32767)
            return INVALID;
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s)
        return finish(BAD_HANDLE);
    struct Session *session = s->session;
    struct Override **link = find_change(session, name);
    struct Override *old = *link;
    unsigned units = key + len + 2;
    unsigned total = session->storage + units - (old ? old->units : 0);
    if (total > LIMIT / 2)
        return finish(NO_MEMORY);
    struct Override *change = allocate(sizeof(*change) + units * sizeof(Unit));
    if (!change)
        return finish(NO_MEMORY);
    change->units = units;
    for (unsigned i = 0; i < key; ++i)
        change->text[i] = name[i];
    for (unsigned i = 0; i < len; ++i)
        change->text[key + 1 + i] = value[i];
    // An empty override hides any default supplied by the Property table.
    change->next = old ? old->next : NULL;
    *link = change;
    session->storage = total;
    discard(old);
    return finish(0);
}

unsigned API MsiGetPropertyW(unsigned handle, const Unit *name, Unit *out, unsigned *size) {
    if (!name || !*name || !size)
        return INVALID;
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s)
        return finish(BAD_HANDLE);
    struct Session *session = s->session;
    struct Override *change = *find_change(session, name);
    const Unit *value = L"";
    Unit *buffer = NULL;
    if (change) {
        value = change->text;
        while (*value++)
            ;
    } else {
        struct Database *db = s->db;
        struct Stream table = session->properties;
        for (unsigned i = 0; i < table.n / 2; i += 2) {
            if (!matches(db, u16(table.p + i), name))
                continue;
            unsigned id = u16(table.p + table.n / 2 + i);
            if (id >= db->pool.n / 4)
                return finish(OPEN_FAILED);
            unsigned n = db->offsets[id + 1] - db->offsets[id];
            if (n) {
                buffer = allocate((n + 1) * sizeof(Unit));
                if (!buffer)
                    return finish(NO_MEMORY);
                if (MultiByteToWideChar(db->codepage, 0, (const char *)db->data.p + db->offsets[id],
                                        n, buffer, n) <= 0) {
                    discard(buffer);
                    return finish(1627);
                }
                value = buffer;
            }
            break;
        }
    }
    int ok = copy(value, out, size);
    discard(buffer);
    return finish(ok ? 0 : MORE_DATA);
}
