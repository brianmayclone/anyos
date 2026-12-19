// SPDX-License-Identifier: MIT
// The worker sends action names and data only. Resolve every action from the original
// package in the caller, with the caller's Windows identity and registry.
unsigned API MsiDoActionW(unsigned, const Unit *);
static unsigned dispatch_action(unsigned, const Unit *, unsigned);

static int deferred_request(unsigned read_fd, unsigned write_fd, const Byte *package,
                            unsigned size) {
    unsigned header[3];
    Unit name[129];
    if (!read_bytes(read_fd, header, sizeof header)) return 0;
    unsigned kind = header[0], base = kind & ~(64u | 2048u | 8192u);
    if ((base != 1025 && base != 1281 && base != 1537) || !header[1] ||
        header[1] > 128 || header[2] > 32767 || !read_bytes(read_fd, name, header[1] * 2))
        return 0;
    name[header[1]] = 0;
    Unit *data = allocate((header[2] + 1) * sizeof(Unit));
    if (!data || !read_bytes(read_fd, data, header[2] * 2)) {
        discard(data);
        return 0;
    }
    data[header[2]] = 0;
    unsigned reply[2] = {NO_MEMORY, 0}, session = 0;
    struct Database *db = allocate(sizeof(*db));
    if (db) {
        db->refs = 1;
        db->size = size;
        db->bytes = allocate(size);
        if (!db->bytes) {
            release_db(db);
        } else {
            for (unsigned i = 0; i < size; ++i) db->bytes[i] = package[i];
            reply[0] = open_session(db, &session);
        }
    }
    if (!reply[0]) {
        reply[0] = MsiSetPropertyW(session, L"CustomActionData", data);
        if (!reply[0]) {
            lock_slots();
            struct Slot *slot = lookup(session, SESSION);
            if (slot) slot->session->script_mode = base == 1281 ? 17 : base == 1537 ? 18 : 16;
            finish(0);
            reply[0] = dispatch_action(session, name, kind);
            lock_slots();
            slot = lookup(session, SESSION);
            if (slot) reply[1] = slot->session->invoked;
            finish(0);
        }
        MsiCloseHandle(session);
    }
    discard(data);
    return send_bytes(write_fd, (const Byte *)reply, sizeof reply);
}

static int action_request(unsigned read_fd, unsigned write_fd, const Byte *package,
                          unsigned size, unsigned *session) {
    unsigned header[2];
    Unit name[129];
    if (!read_bytes(read_fd, header, sizeof header) || !header[0] || header[0] > 128 ||
        header[1] > LIMIT / 2 || (*session && header[1]) ||
        !read_bytes(read_fd, name, 2 * header[0]))
        return 0;
    name[header[0]] = 0;
    if (!*session) {
        struct Database *db = allocate(sizeof(*db));
        if (!db)
            return 0;
        db->refs = 1;
        db->size = size;
        db->bytes = allocate(size);
        if (!db->bytes) {
            release_db(db);
            return 0;
        }
        for (unsigned i = 0; i < size; ++i)
            db->bytes[i] = package[i];
        if (open_session(db, session) || receive_changes(*session, read_fd, header[1], 0))
            return 0;
    }
    unsigned status = MsiDoActionW(*session, name);
    struct PropertyBlock props = {0};
    if (!status)
        status = snapshot_changes(*session, &props);
    unsigned reply[2] = {status, status ? 0 : props.units};
    int ok = send_bytes(write_fd, (const Byte *)reply, sizeof reply) &&
             send_bytes(write_fd, (const Byte *)props.text, reply[1] * 2);
    discard(props.text);
    return ok;
}
