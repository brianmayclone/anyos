// SPDX-License-Identifier: MIT
// A PE32 action runs under the same caller in a separate WXE process.
// Only package bytes, a single export name, and bounded property data are
// sent. Wire fields never contain pointers, native paths or commands.
struct PropertyBlock {
    Unit *text;
    unsigned units, revision;
};

static unsigned snapshot_changes(unsigned h, struct PropertyBlock *block) {
    lock_slots();
    struct Slot *slot = lookup(h, SESSION);
    if (!slot)
        return finish(BAD_HANDLE);
    const struct Session *session = slot->session;
    block->revision = session->props->revision;
    block->units = session->props->storage;
    block->text = allocate((block->units + 1) * sizeof(Unit));
    if (!block->text)
        return finish(NO_MEMORY);
    unsigned offset = 0;
    for (struct Override *p = session->props->changes; p; p = p->next)
        for (unsigned j = 0; j < p->units; ++j)
            block->text[offset++] = p->text[j];
    return finish(0);
}

// Decode a whole response before exchanging the list. A concurrently
// modified parent session must never be overwritten by a stale snapshot.
static unsigned receive_changes(unsigned h, unsigned fd, unsigned units, unsigned revision) {
    if (units > LIMIT / 2)
        return INVALID;
    Unit *text = allocate((units + 1) * sizeof(Unit));
    if (!text)
        return NO_MEMORY;
    struct Override *head = NULL;
    unsigned error = read_bytes(fd, text, units * sizeof(Unit)) ? 0 : 1603;
    unsigned pos = 0;
    while (!error && pos < units) {
        unsigned start = pos;
        while (pos < units && text[pos])
            ++pos;
        if (pos == units || pos == start || pos - start > 255) {
            error = INVALID;
            break;
        }
        unsigned value = ++pos;
        while (pos < units && text[pos])
            ++pos;
        if (pos == units || pos - value > 32767) {
            error = INVALID;
            break;
        }
        unsigned count = ++pos - start;
        struct Override *node = allocate(sizeof(*node) + count * sizeof(Unit));
        if (!node) {
            error = NO_MEMORY;
            break;
        }
        node->next = head;
        node->units = count;
        for (unsigned i = 0; i < count; ++i)
            node->text[i] = text[start + i];
        head = node;
    }
    discard(text);
    if (!error) {
        lock_slots();
        struct Slot *slot = lookup(h, SESSION);
        if (!slot || slot->session->props->revision != revision)
            error = 170;
        else {
            struct Override *old = slot->session->props->changes;
            slot->session->props->changes = head;
            head = old;
            slot->session->props->storage = units;
            ++slot->session->props->revision;
        }
        finish(0);
    }
    while (head) {
        struct Override *next = head->next;
        discard(head);
        head = next;
    }
    return error;
}

#ifdef _M_IX86
IMPORT unsigned GetModuleHandleA(const char *);
IMPORT void *GetProcAddress(unsigned, const char *);

unsigned API WxeMsiActionHost(void) {
    unsigned header[3];
    if (!read_bytes(0, header, sizeof header) || header[0] < 512 || header[0] > 32 * LIMIT ||
        !header[1] || header[1] > 255 || header[2] > LIMIT / 2)
        return INVALID;
    char entry[256];
    if (!read_bytes(0, entry, header[1]))
        return 1603;
    entry[header[1]] = 0;
    struct Database *db = allocate(sizeof(*db));
    if (!db)
        return NO_MEMORY;
    db->refs = 1;
    db->size = header[0];
    db->bytes = allocate(db->size);
    if (!db->bytes || !read_bytes(0, db->bytes, db->size)) {
        release_db(db);
        return 1603;
    }
    unsigned session = 0;
    unsigned status = open_session(db, &session);
    if (!status)
        status = receive_changes(session, 0, header[2], 0);
    if (!status) {
        unsigned module = GetModuleHandleA("Action.dll");
        typedef unsigned(API *Callback)(unsigned);
        Callback action = module ? (Callback)GetProcAddress(module, entry) : NULL;
        status = action ? call_custom_action(action, session) : 1603;
    }
    struct PropertyBlock result = {0};
    if (!status)
        status = snapshot_changes(session, &result);
    MsiCloseHandle(session);
    unsigned reply[2] = {status, result.units};
    int sent = send_bytes(1, (const Byte *)reply, sizeof reply) &&
               (status || send_bytes(1, (const Byte *)result.text, result.units * sizeof(Unit)));
    discard(result.text);
    return sent ? 0 : 1603;
}
#else
#include "msi_host.inc"
IMPORT unsigned WxePipe(unsigned *, unsigned);
IMPORT unsigned WxeDescriptor(uintptr_t, unsigned, unsigned);
IMPORT unsigned WxeSpawnChild(const Unit *, const Unit *, unsigned, const unsigned *);
IMPORT unsigned WxePollChild(unsigned, unsigned *, unsigned);
IMPORT void Sleep(unsigned);
IMPORT int CreateDirectoryW(const Unit *, const void *);
IMPORT int RemoveDirectoryW(const Unit *);

static unsigned exchange_action(unsigned session, const Unit *host, const char *entry) {
    struct PropertyBlock props = {0};
    unsigned status = snapshot_changes(session, &props);
    if (status)
        return status;
    // The calling action pins this session until exchange_action returns.
    const struct Database *db = slots[session % SLOTS].db;
    if (db->backed) {
        discard(props.text);
        return NOT_SUPPORTED;
    }
    unsigned n = 0;
    while (entry[n])
        ++n;
    unsigned input[2], output[2];
    if (WxePipe(input, 0x10)) {
        discard(props.text);
        return 1603;
    }
    if (WxePipe(output, 0x10)) {
        discard(props.text);
        CloseHandle(input[0]);
        CloseHandle(input[1]);
        return 1603;
    }
    unsigned streams[3] = {input[0], output[1], output[1]};
    unsigned tid = 0;
    // Keep parent endpoints close-on-exec. Publish only the child's
    // endpoints for the duration of the ordinary WXE child launch.
    if (!WxeDescriptor(input[0], 2, 0) && !WxeDescriptor(output[1], 2, 0))
        tid = WxeSpawnChild(host, NULL, 1, streams);
    CloseHandle(input[0]);
    CloseHandle(output[1]);
    unsigned header[3] = {db->size, n, props.units};
    int sent = tid && send_bytes(input[1], (const Byte *)header, sizeof header) &&
               send_bytes(input[1], (const Byte *)entry, n) &&
               send_bytes(input[1], db->bytes, db->size) &&
               send_bytes(input[1], (const Byte *)props.text, props.units * sizeof(Unit));
    CloseHandle(input[1]);
    discard(props.text);
    unsigned reply[2];
    status = 1603;
    if (sent && read_bytes(output[0], reply, sizeof reply))
        status = reply[0] ? reply[0] : receive_changes(session, output[0], reply[1], props.revision);
    CloseHandle(output[0]);
    if (tid) {
        unsigned code = 0, state;
        while ((state = WxePollChild(tid, &code, 0)) == 2)
            Sleep(1);
        WxePollChild(tid, NULL, 1);
        if (state != 1 || code)
            status = 1603;
    }
    return status;
}
#endif
