// SPDX-License-Identifier: MIT
// An action of the other width runs under the same caller in a separate WXE
// process: a 32-bit setup program can install a package for 64 bits.
// Only package bytes, a single export name, and bounded property data are
// sent. Wire fields never contain pointers, native paths or commands. The
// child reads a large package from the open file of its parent instead, which
// waits and always sets the position before it reads.
enum { HOST_MODE = 63, HOST_FILE = 64, HOST_CONTINUE = 128, PACKAGE_STREAM = 2, MAX_PLACES = 4 * LIMIT };
// Sizes of what follows: package, name of the function, property changes,
// resolved folders and entries of the cost plan. All of it comes from the same
// version of this library, so a plan has the same layout on both sides.
struct HostHeader {
    unsigned package, entry, changes, mode, places, plan;
};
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

// Decode a list of names and values, each with a terminating zero.
static unsigned read_list(unsigned fd, unsigned units, struct Override **out) {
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
    if (error) {
        free_overrides(head);
        head = NULL;
    }
    *out = head;
    return error;
}

// Decode a whole response before exchanging the list. A concurrently
// modified parent session must never be overwritten by a stale snapshot.
static unsigned receive_changes(unsigned h, unsigned fd, unsigned units, unsigned revision) {
    if (units > LIMIT / 2)
        return INVALID;
    struct Override *head = NULL;
    unsigned error = read_list(fd, units, &head);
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
    free_overrides(head);
    return error;
}

// The host: takes the package from its caller and runs one function.
IMPORT uintptr_t GetModuleHandleW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);

// The folders and component states that CostFinalize has settled.
static unsigned receive_costs(unsigned session, unsigned fd, unsigned places, unsigned entries) {
    struct Override *directories = NULL;
    unsigned status = places ? read_list(fd, places, &directories) : 0;
    if (status)
        return status;
    lock_slots();
    struct Slot *slot = lookup(session, SESSION);
    const unsigned size = entries * sizeof(struct CostEntry);
    if (entries && entries != slot->db->pool.n / 4)
        status = INVALID;
    struct CostPlan *plan = !status && entries ? allocate(sizeof(*plan) + size) : NULL;
    slot->session->cost = plan;
    slot->session->props->directories = directories;
    finish(0);
    if (entries && !status)
        status = !plan ? NO_MEMORY : read_bytes(fd, plan, sizeof(*plan) + size) && plan->count == entries ? 0 : 1603;
    return status;
}

unsigned API WxeMsiActionHost(void) {
    struct HostHeader header;
    if (!read_bytes(0, &header, sizeof header) || header.package < 512 ||
        header.package > (header.mode & HOST_FILE ? 1024u : 32u) * LIMIT || !header.entry ||
        header.entry > 255 || header.changes > LIMIT / 2 || header.places > MAX_PLACES)
        return INVALID;
    char entry[256];
    if (!read_bytes(0, entry, header.entry))
        return 1603;
    entry[header.entry] = 0;
    struct Database *db = allocate(sizeof(*db));
    if (!db)
        return NO_MEMORY;
    db->refs = 1;
    db->size = header.package;
    db->backed = (header.mode & HOST_FILE) != 0;
    db->file = PACKAGE_STREAM;
    db->bytes = allocate(db->backed ? 512 : db->size);
    if (!db->bytes || (db->backed && !SetFilePointerEx(db->file, 0, NULL, 0)) ||
        !read_bytes(db->backed ? PACKAGE_STREAM : 0, db->bytes, db->backed ? 512 : db->size)) {
        release_db(db);
        return 1603;
    }
    unsigned session = 0;
    unsigned status = open_session(db, &session);
    if (!status)
        status = receive_changes(session, 0, header.changes, 0);
    if (!status)
        status = receive_costs(session, 0, header.places, header.plan);
    const unsigned script = header.mode & HOST_MODE;
    if (!status && script) {
        lock_slots();
        struct Slot *slot = lookup(session, SESSION);
        if (slot)
            slot->session->script_mode = script;
        finish(0);
    }
    unsigned invoked = 0;
    if (!status) {
        uintptr_t module = GetModuleHandleW(L"Action.dll");
        typedef unsigned(API *Callback)(unsigned);
        Callback action = module ? (Callback)GetProcAddress(module, entry) : NULL;
        invoked = action != NULL;
        const int ignore = !script && (header.mode & HOST_CONTINUE);
        status = action ? call_custom_action(action, session, ignore) : ignore ? 0 : 1603;
    }
    // An action of the script reports its result only.
    struct PropertyBlock result = {0};
    if (!status && !script)
        status = snapshot_changes(session, &result);
    MsiCloseHandle(session);
    unsigned reply[2] = {status, script ? invoked : result.units};
    int sent = send_bytes(1, (const Byte *)reply, sizeof reply) &&
               (status || script || send_bytes(1, (const Byte *)result.text, result.units * sizeof(Unit)));
    discard(result.text);
    return sent ? 0 : 1603;
}

// The caller, with the program of the host for the other width.
#include "msi_host.inc"
#ifdef _M_IX86
extern uint64_t wxe_call_wide(unsigned, unsigned, uint64_t, uint64_t, unsigned);
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#define WxePipe(fds, flags) wxe_call(0x2a3, (uintptr_t)(fds), flags, 0, 0)
#define WxeDescriptor(fd, op, flags) wxe_call(0x2a4, fd, op, flags, 0)
#define WxeSpawnChild(app, args, wide, fds) (unsigned)wxe_call_wide(0x29f, (uintptr_t)(app), (uintptr_t)(args), wide, (uintptr_t)(fds))
#define WxePollChild(tid, code, detach) wxe_call(0x2a0, tid, (uintptr_t)(code), detach, 0)
#else
IMPORT unsigned WxePipe(unsigned *, unsigned);
IMPORT unsigned WxeDescriptor(uintptr_t, unsigned, unsigned);
IMPORT unsigned WxeSpawnChild(const Unit *, const Unit *, unsigned, const unsigned *);
IMPORT unsigned WxePollChild(unsigned, unsigned *, unsigned);
#endif
IMPORT void Sleep(unsigned);
IMPORT int CreateDirectoryW(const Unit *, const void *);
IMPORT int RemoveDirectoryW(const Unit *);

static unsigned exchange_action(unsigned session, const Unit *host, const char *entry, int ignore_result) {
    struct PropertyBlock props = {0};
    unsigned status = snapshot_changes(session, &props);
    if (status)
        return status;
    // The calling action pins this session until exchange_action returns.
    const struct Database *db = slots[session % SLOTS].db;
    struct Session *state = slots[session % SLOTS].session;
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
    unsigned streams[3] = {input[0], output[1], db->backed ? (unsigned)db->file : output[1]};
    unsigned tid = 0;
    // Keep parent endpoints close-on-exec. Publish only the child's
    // endpoints for the duration of the ordinary WXE child launch.
    if (!WxeDescriptor(input[0], 2, 0) && !WxeDescriptor(output[1], 2, 0) &&
        (!db->backed || !WxeDescriptor(db->file, 2, 0)))
        tid = WxeSpawnChild(host, NULL, 1, streams);
    CloseHandle(input[0]);
    CloseHandle(output[1]);
    if (db->backed)
        WxeDescriptor(db->file, 2, 1);
    const struct CostPlan *plan = state->cost;
    struct HostHeader header = {db->size, n, props.units, state->script_mode | (db->backed ? HOST_FILE : 0u),
                                0, plan ? plan->count : 0};
    if (ignore_result) header.mode |= HOST_CONTINUE;
    for (struct Override *p = state->props->directories; p; p = p->next)
        header.places += p->units;
    int sent = tid && header.places <= MAX_PLACES &&
               send_bytes(input[1], (const Byte *)&header, sizeof header) &&
               send_bytes(input[1], (const Byte *)entry, n) &&
               (db->backed || send_bytes(input[1], db->bytes, db->size)) &&
               send_bytes(input[1], (const Byte *)props.text, props.units * sizeof(Unit));
    for (struct Override *p = state->props->directories; sent && p; p = p->next)
        sent = send_bytes(input[1], (const Byte *)p->text, p->units * sizeof(Unit));
    if (sent && plan)
        sent = send_bytes(input[1], (const Byte *)plan,
                          sizeof(*plan) + plan->count * sizeof(struct CostEntry));
    CloseHandle(input[1]);
    discard(props.text);
    unsigned reply[2];
    status = 1603;
    const int answered = sent && read_bytes(output[0], reply, sizeof reply);
    if (answered && state->script_mode) {
        status = reply[0];
        state->invoked = reply[1] != 0;
    } else if (answered)
        status = reply[0] ? reply[0] : receive_changes(session, output[0], reply[1], props.revision);
    else if (sent)
        state->invoked = 1; // The action may have run in part.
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
