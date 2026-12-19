// SPDX-License-Identifier: MIT
// The worker sends names only. Resolve every action from the original
// package in the caller, with the caller's Windows identity and registry.
unsigned API MsiDoActionW(unsigned, const Unit *);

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
