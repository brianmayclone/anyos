// SPDX-License-Identifier: MIT
#include "win32/administrator.h"
// Package-backed MSI sessions. Property changes never alter the source
// database. Immediate actions share changes within one installation.
struct Override {
    struct Override *next;
    unsigned units;
    Unit text[];
};
IMPORT int FreeLibrary(uintptr_t);
IMPORT int DeleteFileW(const Unit *);
// Libraries such as InstallShield's read data from their own file. It stays
// in place, open without write or delete sharing, while the module is loaded.
struct ActionModule {
    struct ActionModule *next;
    uintptr_t module, file;
    Unit path[64];
    unsigned refs;
    Unit source[128];
};
// Every independently opened package and deferred action has its own map.
// Immediate actions can exchange properties through distinct session handles.
// The slot lock protects reads, edits and snapshot revisions. The last handle
// can be released on either thread after leaving that lock.
struct PropertyMap {
    unsigned refs, storage, revision;
    struct Stream defaults;
    struct Override *changes, *directories;
    Unit *source_file;
};
// Package-local cost accounting. String pool IDs are shared across the
// Component, Feature and File streams of a decoded database.
struct CostEntry {
    uint64_t bytes;
    unsigned directory, level, condition, selected;
    unsigned costed_level, conditioned; // after the Condition table, and whether a row of it held
    int feature;
};
struct CostPlan {
    unsigned count, files_ready, finished, flat_features;
    struct CostEntry entries[];
};
struct Session {
    struct PropertyMap *props;
    struct ActionModule *modules;
    struct CostPlan *cost;
    unsigned script_mode, invoked;
};

// A database handle from a session reads that session's properties. It has
// no DLL modules, cost plan or handle state of its own.
static struct Session *share_properties(struct Session *session) {
    struct Session *shared = allocate(sizeof(*shared));
    if (shared) {
        shared->props = session->props;
        __atomic_add_fetch(&shared->props->refs, 1, __ATOMIC_RELAXED);
    }
    return shared;
}

static struct Session *new_session(void) {
    struct Session *session = allocate(sizeof(*session));
    if (session) {
        session->props = allocate(sizeof(*session->props));
        if (!session->props) {
            discard(session);
            return NULL;
        }
        session->props->refs = 1;
    }
    return session;
}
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
        CloseHandle(module->file);
        DeleteFileW(module->path);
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
    struct PropertyMap *map = session->props;
    if (map && !__atomic_sub_fetch(&map->refs, 1, __ATOMIC_ACQ_REL)) {
        free_overrides(map->changes);
        free_overrides(map->directories);
        discard(map->source_file);
        discard(map->defaults.p);
        discard(map);
    }
    discard(session->cost);
    discard(session);
}

#ifdef _M_IX86
// The originating action pins the database and property map until the
// child owns both references. Only the child handle remains busy after launch.
static unsigned async_session(unsigned parent) {
    struct Session *child = allocate(sizeof(*child));
    if (!child) return 0;
    unsigned handle = 0;
    lock_slots();
    struct Slot *slot = lookup(parent, SESSION);
    if (!slot || !slot->action_running || slot->session->script_mode) goto done;
    handle = add_slot(SESSION, slot->db, NULL, 0);
    if (handle) {
        struct Slot *s = lookup(handle, SESSION);
        child->props = slot->session->props;
        __atomic_add_fetch(&child->props->refs, 1, __ATOMIC_RELAXED);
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
    struct Session *session = new_session();
    if (!session)
        return NO_MEMORY;
    lock_slots();
    if (!stream(db, L"Property", &session->props->defaults) || !session->props->defaults.n ||
        session->props->defaults.n % 4 || session->props->defaults.n > 65536 * 4) {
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

// The session owns the path from here on.
static unsigned take_source(unsigned handle, Unit *path, unsigned *out) {
    if (!path) {
        MsiCloseHandle(handle);
        return NO_MEMORY;
    }
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s)
        discard(path);
    else
        s->session->props->source_file = path;
    *out = handle;
    return finish(s ? 0 : BAD_HANDLE);
}

// "#n" names the package of the open database with the handle n.
static unsigned open_shared_package(const Unit *digits, unsigned *out) {
    unsigned handle = 0;
    for (; *digits >= '0' && *digits <= '9'; ++digits) {
        if (handle > (UINT32_MAX - 9) / 10)
            return BAD_HANDLE;
        handle = handle * 10 + *digits - '0';
    }
    if (*digits)
        return INVALID;
    lock_slots();
    struct Slot *s = lookup(handle, DATABASE);
    struct Database *db = s ? s->db : NULL;
    if (!db)
        return finish(BAD_HANDLE);
    ++db->refs;
    finish(0);
    unsigned status = open_decoded_session(db, &handle);
    // The package of a running installation has no file of its own here.
    const int named = !status && db->path;
    Unit *path = named ? absolute_path(db->path) : NULL;
    if (!status && !named)
        *out = handle;
    lock_slots();
    release_db(db);
    finish(0);
    return named ? take_source(handle, path, out) : status;
}

unsigned API MsiOpenPackageW(const Unit *file, unsigned *out) {
    if (!out || !file || !*file)
        return INVALID;
    *out = 0;
    if (*file == '#')
        return open_shared_package(file + 1, out);
    struct Database *db;
    unsigned result = load_storage(file, &db);
    if (result)
        return result;
    unsigned handle;
    result = open_session(db, &handle);
    if (result)
        return result;
    return take_source(handle, absolute_path(file), out);
}

// The state of the computer changes nothing about opening a package here.
unsigned API MsiOpenPackageExW(const Unit *file, unsigned options, unsigned *out) {
    return options > 1 ? INVALID : MsiOpenPackageW(file, out);
}

unsigned API MsiGetActiveDatabase(unsigned handle) {
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    if (!s || s->session->script_mode)
        return finish(0);
    struct Session *shared = share_properties(s->session);
    unsigned db = shared ? add_slot(DATABASE, s->db, NULL, 0) : 0;
    if (db)
        slots[db % SLOTS].session = shared;
    else
        release_session(shared);
    return finish(db);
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
    return find_override(&session->props->changes, name);
}

// Rows that an action adds to the Registry table of the running
// installation travel with the property changes. The mark keeps them apart
// from every name that a package or a caller can use.
enum { ROW_MARK = 1 };

static unsigned store_change(unsigned handle, unsigned kind, const Unit *name, const Unit *value) {
    unsigned key = 0, len = 0;
    while (name[key])
        if (++key > 255)
            return INVALID;
    while (value && value[len])
        if (++len > 32767)
            return INVALID;
    lock_slots();
    struct Slot *s = lookup(handle, kind);
    if (!s || !s->session)
        return finish(BAD_HANDLE);
    struct Session *session = s->session;
    if (session->script_mode) return finish(NOT_SUPPORTED);
    struct Override **link = find_change(session, name);
    struct Override *old = *link;
    if (old && *name == ROW_MARK)
        return finish(1627); // The primary key exists already.
    unsigned units = key + len + 2;
    unsigned total = session->props->storage + units - (old ? old->units : 0);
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
    session->props->storage = total;
    ++session->props->revision;
    discard(old);
    return finish(0);
}

unsigned API MsiSetPropertyW(unsigned handle, const Unit *name, const Unit *value) {
    return name && *name && *name != ROW_MARK ? store_change(handle, SESSION, name, value) : INVALID;
}

static int same_property(const Unit *a, const Unit *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return *a == *b;
}

#ifdef _M_IX86
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#endif
#include "folder_paths.h"

// Match the logical directories used by MSI costing, without creating
// folders or requiring the targets to be present in a new user profile.
static const struct {
    const Unit *name;
    unsigned folder;
} property_folders[] = {
    {L"WindowsFolder", 36}, {L"SystemFolder", 41}, {L"System64Folder", 37},
    {L"ProgramFilesFolder", 42}, {L"ProgramFiles64Folder", 38},
    {L"CommonFilesFolder", 44}, {L"CommonFiles64Folder", 43},
    {L"CommonAppDataFolder", 35}, {L"AppDataFolder", 26}, {L"LocalAppDataFolder", 28},
    {L"DesktopFolder", 25}, {L"PersonalFolder", 5}, {L"FontsFolder", 20},
    {L"ProgramMenuFolder", 23}, {L"StartMenuFolder", 22}
};
// The family of the processor in decimal digits.
static const Unit *processor_level(Unit *text) {
    unsigned a = 1, b, c = 0, d;
    __asm__ volatile("cpuid" : "+a"(a), "=b"(b), "+c"(c), "=d"(d));
    unsigned family = a >> 8 & 15, n = 0;
    if (family == 15) family += a >> 20 & 255;
    for (unsigned unit = 100; unit; unit /= 10)
        if (n || family >= unit || unit == 1) text[n++] = (Unit)('0' + family / unit % 10);
    text[n] = 0;
    return text;
}
static const Unit *standard_property(const Unit *name, Unit *dir) {
    if (same_property(name, L"WindowsVolume"))
        return L"C:\\";
    if (same_property(name, L"VersionNT") || same_property(name, L"VersionNT64"))
        return L"603";
    if (same_property(name, L"Msix64") || same_property(name, L"MsiAMD64"))
        return processor_level(dir);
    for (unsigned i = 0; i < sizeof property_folders / sizeof property_folders[0]; ++i) {
        if (!same_property(name, property_folders[i].name))
            continue;
        Unit own[260];
        const Unit *path = own_path(native_folder_path(property_folders[i].folder), own);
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
    return administrator(principal);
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
        change = *find_override(&session->props->directories, name);
    const Unit *value = L"";
    Unit *buffer = NULL;
    Unit directory[260];
    const Unit *standard = change ? NULL : standard_property(name, directory);
    if (change) {
        value = change->text;
        while (*value++)
            ;
    } else if (session->props->source_file && same_property(name, L"OriginalDatabase")) {
        value = session->props->source_file;
    } else if (standard) {
        value = standard;
    } else {
        struct Database *db = s->db;
        struct Stream table = session->props->defaults;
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
    struct Override *dir = *find_override(&s->session->props->directories, name);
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
#endif
static int cost_state(unsigned handle, const Unit *name);
// Installed state is product-specific. The requested action is undetermined
// until the session has finished costing.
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
    if (!result)
        *action = cost_state(handle, name);
    MsiCloseHandle(row);
    MsiCloseHandle(view);
    MsiCloseHandle(params);
    MsiCloseHandle(db);
    return result;
}
