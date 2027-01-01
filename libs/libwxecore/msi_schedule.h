// SPDX-License-Identifier: MIT
// The worker sends action names and data only. Resolve every action from the original
// package in the caller, with the caller's Windows identity and registry.
unsigned API MsiDoActionW(unsigned, const Unit *);
static void action_note(const Unit *, unsigned);
int API MsiEvaluateConditionW(unsigned, const Unit *);
static unsigned dispatch_action(unsigned, const Unit *, unsigned);
static unsigned action_row(unsigned, const Unit *, const Unit *, unsigned *);
#include "msi_program.h"

// The PE32 execution host shares its address space with the interactive
// installer. Scope the machine temporary directory to this thread and its
// descendants, leaving UI callbacks and the process environment intact.
// This TEB word (see windows/crt.rs) does not change the access token.
static unsigned enter_execution_temp(void) {
#ifdef _M_IX86
    unsigned previous;
    __asm__ volatile ("movl %%fs:0x81c,%0\n\tmovl $0x544d5031,%%fs:0x81c"
                      : "=r"(previous) : : "memory");
    return previous;
#else
    return 0;
#endif
}
static void leave_execution_temp(unsigned previous) {
#ifdef _M_IX86
    __asm__ volatile ("movl %0,%%fs:0x81c" : : "r"(previous) : "memory");
#else
    (void)previous;
#endif
}

// The first action adopts the original share-read package handle. Do
// not reopen a supplied path after the upload, or copy a large cabinet
// into the caller's heap. Sessions and active database handles each own
// their references even if an action retains a database past the call.
struct ActionSource {
    const Byte *package;
    unsigned size;
    uintptr_t *file;
    struct Database *db;
};

static unsigned action_session(struct ActionSource *source, unsigned *session) {
    if (!source->db) {
        struct Database *db = allocate(sizeof(*db));
        if (!db)
            return NO_MEMORY;
        db->refs = 1;
        db->size = source->size;
        db->bytes = allocate(source->file ? 512 : db->size);
        if (!db->bytes) {
            release_db(db);
            return NO_MEMORY;
        }
        if (source->file) {
            db->backed = 1;
            db->file = *source->file;
            *source->file = UINTPTR_MAX;
            if (!SetFilePointerEx(db->file, 0, NULL, 0)) {
                release_db(db);
                return OPEN_FAILED;
            }
            for (unsigned at = 0; at < 512;) {
                unsigned n = 0;
                if (!ReadFile(db->file, db->bytes + at, 512 - at, &n, NULL) || !n || n > 512 - at) {
                    release_db(db);
                    return OPEN_FAILED;
                }
                at += n;
            }
        } else {
            for (unsigned i = 0; i < db->size; ++i)
                db->bytes[i] = source->package[i];
        }
        if (!decode_db(db)) {
            release_db(db);
            return OPEN_FAILED;
        }
        source->db = db;
    }
    unsigned status = open_decoded_session(source->db, session);
#ifdef _M_IX86
    // Actions share the thread with the installer. MsiCloseAllHandles in an
    // action may only close what the action itself has opened.
    if (!status) {
        lock_slots();
        slots[*session % SLOTS].owner = 0;
        finish(0);
    }
#endif
    return status;
}

// The command line has to belong to a row of the original package.
static unsigned scheduled_program(unsigned session, const Unit *name, unsigned kind) {
    lock_slots();
    struct Slot *slot = lookup(session, SESSION);
    unsigned db = slot ? add_slot(DATABASE, slot->db, NULL, 0) : 0;
    finish(0);
    if (!db)
        return NO_MEMORY;
    unsigned row = 0;
    unsigned status = action_row(db, L"SELECT * FROM `CustomAction` WHERE `Action`=?", name, &row);
    if (!status && (unsigned)MsiRecordGetInteger(row, 2) != kind)
        status = NOT_SUPPORTED;
    MsiCloseHandle(row);
    MsiCloseHandle(db);
    return status;
}

static int deferred_request(unsigned read_fd, unsigned write_fd, struct ActionSource *source) {
    unsigned header[3];
    Unit name[129];
    if (!read_bytes(read_fd, header, sizeof header)) return 0;
    unsigned kind = header[0], base = kind & ~(64u | 2048u | 8192u);
    // Async is for programs only, and only with Continue.
    if ((kind & 192) == 192)
        base &= ~128u;
    int program = base == 1058 || base == 1314 || base == 1570;
    if ((base != 1025 && base != 1281 && base != 1537 && !program) || (!program && (kind & 128)) || !header[1] ||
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
    reply[0] = action_session(source, &session);
    if (!reply[0] && program) {
        reply[0] = scheduled_program(session, name, kind);
        if (!reply[0]) {
            unsigned previous = enter_execution_temp();
            reply[0] = run_program(data, !(kind & 128));
            leave_execution_temp(previous);
            reply[1] = 1;
        }
        MsiCloseHandle(session);
    } else if (!reply[0]) {
        reply[0] = MsiSetPropertyW(session, L"CustomActionData", data);
        if (!reply[0]) {
            lock_slots();
            struct Slot *slot = lookup(session, SESSION);
            if (slot) slot->session->script_mode = base == 1281 ? 17 : base == 1537 ? 18 : 16;
            finish(0);
            unsigned previous = enter_execution_temp();
            reply[0] = dispatch_action(session, name, kind);
            if (reply[0])
                action_note(name, reply[0]);
            leave_execution_temp(previous);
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

static int action_request(unsigned read_fd, unsigned write_fd, struct ActionSource *source,
                          unsigned *session) {
    unsigned header[2];
    Unit name[129];
    if (!read_bytes(read_fd, header, sizeof header) || !header[0] || header[0] > 128 ||
        header[1] > LIMIT / 2 || (*session && header[1]) ||
        !read_bytes(read_fd, name, 2 * header[0]))
        return 0;
    name[header[0]] = 0;
    if (!*session) {
        if (action_session(source, session) || receive_changes(*session, read_fd, header[1], 0))
            return 0;
    }
    unsigned previous = enter_execution_temp();
    unsigned status = MsiDoActionW(*session, name);
    leave_execution_temp(previous);
    struct PropertyBlock props = {0};
    if (!status)
        status = snapshot_changes(*session, &props);
    unsigned reply[2] = {status, status ? 0 : props.units};
    int ok = send_bytes(write_fd, (const Byte *)reply, sizeof reply) &&
             send_bytes(write_fd, (const Byte *)props.text, reply[1] * 2);
    discard(props.text);
    return ok;
}

// A condition in the middle of the sequence. Like an action, the first one
// brings the properties of the command line along.
static int condition_request(unsigned read_fd, unsigned write_fd, struct ActionSource *source,
                             unsigned *session) {
    unsigned header[2];
    if (!read_bytes(read_fd, header, sizeof header) || header[0] > 1024 || header[1] > LIMIT / 2 ||
        (*session && header[1]))
        return 0;
    Unit *text = allocate((header[0] + 1) * sizeof(Unit));
    if (!text || !read_bytes(read_fd, text, 2 * header[0]) ||
        (!*session && (action_session(source, session) || receive_changes(*session, read_fd, header[1], 0)))) {
        discard(text);
        return 0;
    }
    text[header[0]] = 0;
    unsigned result = (unsigned)MsiEvaluateConditionW(*session, text);
    discard(text);
    return send_bytes(write_fd, (const Byte *)&result, sizeof result);
}
