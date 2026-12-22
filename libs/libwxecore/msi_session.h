// SPDX-License-Identifier: MIT
// Package-backed MSI sessions. Property changes never alter the source
// database and remain private to one live installation handle.
struct Override {
    struct Override *next;
    unsigned units;
    Unit text[];
};
IMPORT int FreeLibrary(uintptr_t);
struct ActionModule {
    struct ActionModule *next;
    uintptr_t module;
    unsigned refs;
    Unit source[128];
};
struct Session {
    struct ActionModule *modules;
    struct Stream properties;
    struct Override *changes, *directories;
    struct CostPlan *cost;
    Unit *source_file;
    unsigned storage, revision, script_mode, invoked;
};
static void free_overrides(struct Override *head) {
    while (head) {
        struct Override *next = head->next;
        discard(head);
        head = next;
    }
}

static void release_module(struct ActionModule *module) {
    if (!__atomic_sub_fetch(&module->refs, 1, __ATOMIC_ACQ_REL)) {
        FreeLibrary(module->module);
        discard(module);
    }
}

static void release_session(struct Session *session) {
    if (!session)
        return;
    while (session->modules) {
        struct ActionModule *module = session->modules;
        session->modules = module->next;
        release_module(module);
    }
    free_overrides(session->changes);
    free_overrides(session->directories);
    discard(session->cost);
    discard(session->source_file);
    discard(session->properties.p);
    discard(session);
}

#ifdef _M_IX86
static int clone_overrides(struct Override **out, const struct Override *node) {
    for (; node; node = node->next) {
        struct Override *copy = allocate(sizeof(*copy) + node->units * sizeof(Unit));
        if (!copy) return 0;
        copy->units = node->units;
        for (unsigned i = 0; i < node->units; ++i)
            copy->text[i] = node->text[i];
        *out = copy;
        out = &copy->next;
    }
    return 1;
}

// Publish a busy child handle under the same lock as the property snapshot.
// Share the decoded database (including any file cursor), never mutable
// session state. The action holds its own reference to the selected DLL.
static unsigned async_session(unsigned parent) {
    struct Session *child = allocate(sizeof(*child));
    if (!child) return 0;
    unsigned handle = 0;
    lock_slots();
    struct Slot *slot = lookup(parent, SESSION);
    if (!slot || !slot->action_running || slot->session->script_mode) goto done;
    const struct Session *src = slot->session;
    child->properties.n = src->properties.n;
    child->properties.p = allocate(src->properties.n);
    if (!child->properties.p) goto done;
    for (unsigned i = 0; i < src->properties.n; ++i)
        child->properties.p[i] = src->properties.p[i];
    if (!clone_overrides(&child->changes, src->changes) ||
        !clone_overrides(&child->directories, src->directories)) goto done;
    child->storage = src->storage;
    if (src->source_file) {
        unsigned n = 0;
        while (src->source_file[n]) ++n;
        child->source_file = allocate((n + 1) * sizeof(Unit));
        if (!child->source_file) goto done;
        for (unsigned i = 0; i <= n; ++i)
            child->source_file[i] = src->source_file[i];
    }
    handle = add_slot(SESSION, slot->db, NULL, 0);
    if (handle) {
        struct Slot *s = lookup(handle, SESSION);
        s->session = child;
        s->action_running = 1;
        s->owner = 0; // Claimed by the new thread before entering the DLL.
    }
done:
    finish(0);
    if (!handle) release_session(child);
    return handle;
}
#endif

// The caller holds a reference to a decoded database. Immediate and
// deferred sessions own separate properties and DLL state. Serialize the
// Property stream read with other users of the same file cursor.
static unsigned open_decoded_session(struct Database *db, unsigned *out) {
    struct Session *session = allocate(sizeof(*session));
    if (!session)
        return NO_MEMORY;
    lock_slots();
    if (!stream(db, L"Property", &session->properties) || !session->properties.n ||
        session->properties.n % 4 || session->properties.n > 65536 * 4) {
        release_session(session);
        return finish(OPEN_FAILED);
    }
    unsigned handle = add_slot(SESSION, db, NULL, 0);
    if (!handle) {
        release_session(session);
        return finish(NO_MEMORY);
    }
    slots[handle % SLOTS].session = session;
    *out = handle;
    return finish(0);
}

static unsigned open_session(struct Database *db, unsigned *out) {
    unsigned status = decode_db(db) ? open_decoded_session(db, out) : OPEN_FAILED;
    lock_slots();
    release_db(db);
    return finish(status);
}

IMPORT unsigned GetFullPathNameW(const Unit *, unsigned, Unit *, Unit **);
unsigned API MsiOpenPackageW(const Unit *file, unsigned *out) {
    if (!out || !file || !*file)
        return INVALID;
    *out = 0;
    struct Database *db;
    unsigned result = load_storage(file, &db);
    if (result)
        return result;
    unsigned handle;
    result = open_session(db, &handle);
    if (result)
        return result;
    // Keep a private absolute path. Later working-directory or property
    // changes must not redirect a source availability check.
    Unit *path = allocate(32768 * sizeof(Unit));
    if (!path) {
        MsiCloseHandle(handle);
        return NO_MEMORY;
    }
    unsigned n = GetFullPathNameW(file, 32768, path, NULL);
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s || !n || n >= 32768)
        discard(path);
    else
        s->session->source_file = path;
    *out = handle;
    return finish(s ? 0 : BAD_HANDLE);
}

unsigned API MsiGetActiveDatabase(unsigned handle) {
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    return finish(s && !s->session->script_mode ? add_slot(DATABASE, s->db, NULL, 0) : 0);
}

int API MsiGetMode(unsigned handle, int mode) {
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    return finish(s && mode >= 16 && mode <= 18 && s->session->script_mode == (unsigned)mode);
}

static struct Override **find_override(struct Override **node, const Unit *name) {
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

static struct Override **find_change(struct Session *session, const Unit *name) {
    return find_override(&session->changes, name);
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
    if (session->script_mode) return finish(NOT_SUPPORTED);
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
    ++session->revision;
    discard(old);
    return finish(0);
}

static int same_property(const Unit *a, const Unit *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return *a == *b;
}

#include "folder_paths.h"

// Match the logical directories used by MSI costing, without creating
// folders or requiring the targets to be present in a new user profile.
static const Unit *standard_property(const Unit *name, Unit *dir) {
    static const struct {
        const Unit *name;
        unsigned folder;
    } directories[] = {
        {L"WindowsFolder", 36}, {L"SystemFolder", 41}, {L"System64Folder", 37},
        {L"ProgramFilesFolder", 42}, {L"ProgramFiles64Folder", 38},
        {L"CommonFilesFolder", 44}, {L"CommonFiles64Folder", 43},
        {L"CommonAppDataFolder", 35}, {L"AppDataFolder", 26}, {L"LocalAppDataFolder", 28},
        {L"DesktopFolder", 16}, {L"PersonalFolder", 5}, {L"FontsFolder", 20},
        {L"ProgramMenuFolder", 2}, {L"StartMenuFolder", 11}
    };
    if (same_property(name, L"WindowsVolume"))
        return L"C:\\";
    if (same_property(name, L"VersionNT") || same_property(name, L"VersionNT64"))
        return L"603";
    for (unsigned i = 0; i < sizeof directories / sizeof directories[0]; ++i) {
        if (!same_property(name, directories[i].name))
            continue;
        const Unit *path = native_folder_path(directories[i].folder);
        unsigned n = 0;
        while (path && path[n] && n < 258) {
            dir[n] = path[n];
            ++n;
        }
        if (!n || path[n])
            return NULL;
        dir[n++] = 92;
        dir[n] = 0;
        return dir;
    }
    return NULL;
}

// Keep identity-derived MSI properties consistent with sequence::privileged.
// Missing principal data must never grant administrative status.
#ifdef _M_IX86
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#else
IMPORT int WxeCurrentPrincipal(unsigned *);
#endif
static int session_admin(void) {
    unsigned principal = UINT32_MAX;
#ifdef _M_IX86
    if (!wxe_call(0x2aa, (uintptr_t)&principal, 0, 0, 0))
        return 0;
#else
    if (!WxeCurrentPrincipal(&principal))
        return 0;
#endif
    return (principal & 0xffffu) == 0;
}

unsigned API MsiGetPropertyW(unsigned handle, const Unit *name, Unit *out, unsigned *size) {
    if (!name || !*name || !size)
        return INVALID;
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s)
        return finish(BAD_HANDLE);
    struct Session *session = s->session;
    if (session->script_mode && !same_property(name, L"CustomActionData") &&
        !(session->script_mode != 18 && same_property(name, L"ProductCode"))) {
        // No Windows SID is available. Do not expose package defaults,
        // native environment data or properties from the immediate session.
        return finish(copy(L"", out, size) ? 0 : MORE_DATA);
    }
    if (same_property(name, L"AdminUser") || same_property(name, L"Privileged"))
        return finish(copy(session_admin() ? L"1" : L"", out, size) ? 0 : MORE_DATA);
    struct Override *change = *find_change(session, name);
    if (!change)
        change = *find_override(&session->directories, name);
    const Unit *value = L"";
    Unit *buffer = NULL;
    Unit directory[260];
    const Unit *standard = change ? NULL : standard_property(name, directory);
    if (change) {
        value = change->text;
        while (*value++)
            ;
    } else if (session->source_file && same_property(name, L"OriginalDatabase")) {
        value = session->source_file;
    } else if (standard) {
        value = standard;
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

IMPORT int WideCharToMultiByte(unsigned, unsigned, const Unit *, int, char *, int,
                               const char *, int *);

static unsigned copy_property_a(const Unit *value, unsigned units, char *out, unsigned *size) {
    int bytes = WideCharToMultiByte(0, 0, value, units + 1, NULL, 0, NULL, NULL);
    if (bytes <= 0)
        return 1627;
    unsigned cap = out ? *size : 0;
    *size = bytes - 1;
    if (!out)
        return 0;
    if (cap < (unsigned)bytes)
        return MORE_DATA;
    return WideCharToMultiByte(0, 0, value, units + 1, out, bytes, NULL, NULL) ? 0 : 1627;
}

// Use only the normalized Directory snapshot produced by CostFinalize.
// A same-named property may contain an unvalidated or relative override.
unsigned API MsiGetTargetPathW(unsigned handle, const Unit *name, Unit *out, unsigned *size) {
    if (!name || !*name || !size)
        return INVALID;
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s)
        return finish(BAD_HANDLE);
    if (s->session->script_mode)
        return finish(1627);
    struct Override *dir = *find_override(&s->session->directories, name);
    if (!dir)
        return finish(267); // ERROR_DIRECTORY
    const Unit *path = dir->text;
    while (*path++)
        ;
    return finish(copy(path, out, size) ? 0 : MORE_DATA);
}

typedef unsigned (API *SessionRead)(unsigned, const Unit *, Unit *, unsigned *);
static unsigned read_session_a(SessionRead read_w, unsigned handle, const char *name,
                               char *out, unsigned *size) {
    if (!name || !*name || !size)
        return INVALID;
    unsigned n = 0;
    while (name[n])
        if (++n > 1024)
            return INVALID;
    Unit key[256];
    int units = MultiByteToWideChar(0, 0, name, n, key, 255);
    if (units <= 0)
        return INVALID;
    key[units] = 0;
    unsigned required = 0;
    unsigned status = read_w(handle, key, NULL, &required);
    if (status)
        return status;
    Unit *value = allocate((required + 1) * sizeof(Unit));
    if (!value)
        return NO_MEMORY;
    ++required;
    status = read_w(handle, key, value, &required);
    if (!status)
        status = copy_property_a(value, required, out, size);
    discard(value);
    return status;
}

unsigned API MsiGetPropertyA(unsigned handle, const char *name, char *out, unsigned *size) {
    return read_session_a(MsiGetPropertyW, handle, name, out, size);
}

unsigned API MsiGetTargetPathA(unsigned handle, const char *name, char *out, unsigned *size) {
    return read_session_a(MsiGetTargetPathW, handle, name, out, size);
}

#ifdef _M_X64
// _Columns is stored by column, not necessarily in primary-key order.
// Resolve the ordinals first. Field zero stores the table name.
unsigned API MsiDatabaseGetPrimaryKeysW(unsigned h, const Unit *name, unsigned *out) {
    if (!out || !name || !*name)
        return INVALID;
    *out = 0;
    lock_slots();
    struct Slot *s = lookup(h, DATABASE);
    if (!s)
        return finish(BAD_HANDLE);
    struct Database *db = s->db;
    unsigned id = table_id(db, name);
    if (!id)
        return finish(1628); // ERROR_INVALID_TABLE
    unsigned keys[MAX_FIELDS + 1] = {0};
    unsigned rows = db->columns.n / 8, count = 0;
    keys[0] = id;
    for (unsigned i = 0; i < rows; ++i) {
        const Byte *row = db->columns.p + i * 2;
        if (u16(row) != id || !(u16(row + rows * 6) & 0x2000))
            continue;
        unsigned col = u16(row + rows * 2) ^ 0x8000;
        unsigned key = u16(row + rows * 4);
        if (!col || col > MAX_FIELDS || keys[col] || !key || key >= db->pool.n / 4)
            return finish(OPEN_FAILED);
        keys[col] = key;
        ++count;
    }
    if (!count)
        return finish(1628);
    struct RecordField *fields = allocate((count + 1) * sizeof(*fields));
    if (!fields)
        return finish(NO_MEMORY);
    unsigned status = 0, field = 0;
    for (unsigned i = 0; i <= MAX_FIELDS; ++i) {
        unsigned key = keys[i];
        if (!key)
            continue;
        unsigned start = db->offsets[key];
        unsigned len = db->offsets[key + 1] - start;
        Unit *text = allocate((len + 1) * sizeof(Unit));
        fields[field++] = (struct RecordField){text, INT32_MIN, 1};
        if (!text || !len || MultiByteToWideChar(db->codepage, 0, (const char *)db->data.p + start,
                                                  len, text, len) <= 0) {
            status = text ? OPEN_FAILED : NO_MEMORY;
            break;
        }
    }
    if (!status) {
        *out = add_slot(RECORD, NULL, NULL, 0);
        if (*out) {
            struct Slot *record = &slots[*out % SLOTS];
            record->count = count;
            record->fields = fields;
            return finish(0);
        }
        status = NO_MEMORY;
    }
    for (unsigned i = 0; i < field; ++i)
        discard(fields[i].text);
    discard(fields);
    return finish(status);
}
// OpenPackage sessions have no costed transaction yet. Installed state
// is product-specific, while the requested action remains undetermined.
int API MsiGetComponentStateW(unsigned handle, const Unit *name, int *installed, int *action) {
    if (!name || !*name || !installed || !action)
        return INVALID;
    *installed = STATE_UNKNOWN;
    *action = STATE_UNKNOWN;
    unsigned db = MsiGetActiveDatabase(handle);
    if (!db)
        return BAD_HANDLE;
    unsigned params = MsiCreateRecord(1), view = 0, row = 0;
    unsigned result = params ? MsiRecordSetStringW(params, 1, name) : NO_MEMORY;
    if (!result)
        result = MsiDatabaseOpenViewW(db,
                    L"SELECT `ComponentId` FROM `Component` WHERE `Component`=?", &view);
    if (!result)
        result = MsiViewExecute(view, params);
    if (!result) {
        result = MsiViewFetch(view, &row);
        if (result == NO_MORE)
            result = UNKNOWN_COMPONENT;
    }
    Unit component[39], product[39];
    unsigned n = 39;
    if (!result)
        result = MsiRecordGetStringW(row, 1, component, &n);
    if (!result && n) {
        n = 39;
        result = MsiGetPropertyW(handle, L"ProductCode", product, &n);
        if (!result) {
            int state = MsiGetComponentPathW(product, component, NULL, NULL);
            if (state == STATE_INVALID || state == STATE_BAD_CONFIG)
                result = BAD_CONFIG;
            else
                *installed = state == STATE_UNKNOWN ? STATE_ABSENT : state;
        }
    } else if (!result) {
        // Components without an identifier are never registered.
        *installed = STATE_ABSENT;
    }
    MsiCloseHandle(row);
    MsiCloseHandle(view);
    MsiCloseHandle(params);
    MsiCloseHandle(db);
    return result;
}
#endif
