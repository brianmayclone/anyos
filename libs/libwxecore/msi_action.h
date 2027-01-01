// SPDX-License-Identifier: MIT
// Explicit immediate DLL actions execute in the current client process.
// Never pass a DLL path, entry point or executable to the native MSI worker.
IMPORT uintptr_t LoadLibraryW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
#ifdef _M_IX86
static unsigned WxeRandomStrong(void *dest, unsigned size) {
    return wxe_call(0x2af, (uintptr_t)dest, size, 0, 0);
}
static unsigned dispatch_action(unsigned, const Unit *, unsigned);
#else
IMPORT unsigned WxeRandomStrong(void *, unsigned);
#endif
IMPORT int FlushFileBuffers(uintptr_t);

enum { ACTION_FAILED = 1603, BAD_PLATFORM = 1633 };
typedef unsigned(API *ActionProc)(unsigned);

static unsigned action_row(unsigned db, const Unit *query, const Unit *key, unsigned *out) {
    unsigned params = MsiCreateRecord(1), view = 0;
    unsigned status = params ? MsiRecordSetStringW(params, 1, key) : NO_MEMORY;
    if (!status)
        status = MsiDatabaseOpenViewW(db, query, &view);
    if (!status)
        status = MsiViewExecute(view, params);
    if (!status) {
        status = MsiViewFetch(view, out);
        if (!status) {
            unsigned duplicate = 0;
            if (MsiViewFetch(view, &duplicate) != NO_MORE)
                status = OPEN_FAILED;
            MsiCloseHandle(duplicate);
        }
    }
    MsiCloseHandle(view);
    MsiCloseHandle(params);
    return status;
}

#include "msi_paths.h"

/// An action that asks for a deferred one adds it to the script. It travels to
/// the worker like a row of the package, with the value of the property of its
/// name, which becomes CustomActionData. NO_MORE: not a deferred action.
static unsigned schedule_action(unsigned session, const Unit *name) {
    unsigned db = MsiGetActiveDatabase(session), row = 0, count = 0;
    if (!db)
        return NO_MORE;
    unsigned status = action_row(db, L"SELECT * FROM `CustomAction` WHERE `Action`=?", name, &row);
    const unsigned kind = status ? 0 : (unsigned)MsiRecordGetInteger(row, 2);
    const int plain = !status && (MsiRecordGetFieldCount(row) < 5 || MsiRecordIsNull(row, 5));
    MsiCloseHandle(row);
    MsiCloseHandle(db);
    if (!(kind & 1024))
        return NO_MORE;
    if (!plain)
        return NOT_SUPPORTED;
    enum { HEAD = 160, MAX_DATA = 32767 - HEAD };
    Unit key[] = {ROW_MARK, 'S', 'c', 'r', 'i', 'p', 't', ROW_MARK, 0, 0, 0, 0, 0};
    Unit *text = allocate((HEAD + MAX_DATA + 1) * sizeof(Unit));
    if (!text)
        return NO_MEMORY;
    lock_slots();
    struct Slot *slot = lookup(session, SESSION);
    if (!slot || slot->session->script_mode) {
        discard(text);
        return finish(slot ? NOT_SUPPORTED : BAD_HANDLE);
    }
    for (struct Override *p = slot->session->props->changes; p; p = p->next)
        count += p->text[0] == ROW_MARK && p->text[1] == 'S';
    finish(0);
    for (unsigned i = 0, unit = 1000; i < 4; ++i, unit /= 10)
        key[8 + i] = (Unit)('0' + count / unit % 10);
    unsigned at = 0;
    while (name[at] && at < 128) {
        text[at] = name[at];
        ++at;
    }
    text[at++] = 31;
    for (unsigned unit = 10000; unit; unit /= 10)
        text[at++] = (Unit)('0' + kind / unit % 10);
    text[at++] = 31;
    unsigned n = MAX_DATA;
    status = count > 9999 ? NO_MEMORY : MsiGetPropertyW(session, name, text + at, &n);
    if (!status)
        status = store_change(session, SESSION, key, text);
    discard(text);
    return status;
}

static unsigned action_path(Unit *path) {
    // The package cannot control the staging path. Require a fresh name and
    // exclusive creation, and keep the writer open without delete/write sharing.
    static const Unit prefix[] = L"C:\\Windows\\Temp\\msi-";
    Byte nonce[16];
    if (WxeRandomStrong(nonce, sizeof nonce) != sizeof nonce)
        return 0;
    unsigned n = 0;
    while (prefix[n]) {
        path[n] = prefix[n];
        ++n;
    }
    for (unsigned i = 0; i < sizeof nonce; ++i) {
        path[n++] = "0123456789abcdef"[nonce[i] >> 4];
        path[n++] = "0123456789abcdef"[nonce[i] & 15];
    }
    path[n] = 0;
    return n;
}

static uintptr_t stage_action(const Unit *path, const Byte *image, unsigned size) {
    uintptr_t file = CreateFileW(path, 0x40000000u, 1, NULL, 1, 0, 0);
    if (file == UINTPTR_MAX)
        return UINTPTR_MAX;
    unsigned done = 0;
    while (done < size) {
        unsigned written = 0;
        if (!WriteFile(file, image + done, size - done, &written, NULL) ||
            !written || written > size - done)
            break;
        done += written;
    }
    if (done == size && FlushFileBuffers(file))
        return file;
    CloseHandle(file);
    DeleteFileW(path);
    return UINTPTR_MAX;
}

static unsigned run_host(unsigned session, const char *entry, const Byte *image, unsigned size, int ignore_result) {
    Unit directory[64], host[80], dll[80];
    unsigned n = action_path(directory);
    if (!n || !CreateDirectoryW(directory, NULL))
        return ACTION_FAILED;
    for (unsigned i = 0; i < n; ++i)
        host[i] = dll[i] = directory[i];
    for (unsigned i = 0; i < sizeof(L"\\Host.exe") / sizeof(Unit); ++i)
        host[n+i] = L"\\Host.exe"[i];
    for (unsigned i = 0; i < sizeof(L"\\Action.dll") / sizeof(Unit); ++i)
        dll[n+i] = L"\\Action.dll"[i];
    unsigned result = ACTION_FAILED;
    uintptr_t binary = stage_action(dll, image, size);
    if (binary != UINTPTR_MAX) {
        uintptr_t program = stage_action(host, host_program, sizeof host_program);
        if (program != UINTPTR_MAX) {
            result = exchange_action(session, host, entry, ignore_result);
            CloseHandle(program);
            if (!DeleteFileW(host))
                result = ACTION_FAILED;
        }
        CloseHandle(binary);
        if (!DeleteFileW(dll))
            result = ACTION_FAILED;
    }
    if (!RemoveDirectoryW(directory))
        result = ACTION_FAILED;
    return result;
}

static unsigned load_action(struct ActionModule *out, const Byte *image, unsigned size,
                            unsigned session, const char *entry, int *hosted, int ignore_result) {
    if (size < 64 || u16(image) != 0x5a4d)
        return OPEN_FAILED;
    unsigned pe = u32(image + 60);
    if (pe > size - 26 || u32(image + pe) != 0x4550 || !(u16(image + pe + 22) & 0x2000))
        return OPEN_FAILED;
    const int narrow = u16(image + pe + 4) == 0x14c && u16(image + pe + 24) == 0x10b;
    if (!narrow && (u16(image + pe + 4) != 0x8664 || u16(image + pe + 24) != 0x20b))
        return BAD_PLATFORM;
    if (narrow != (sizeof(void *) == 4)) {
        *hosted = 1;
        return run_host(session, entry, image, size, ignore_result);
    }
    Unit path[64];
    unsigned n = action_path(path);
    if (!n)
        return ACTION_FAILED;
    for (unsigned i = 0; i < 5; ++i)
        path[n++] = L".dll"[i];
    uintptr_t file = stage_action(path, image, size);
    if (file == UINTPTR_MAX)
        return ACTION_FAILED;
    uintptr_t module = LoadLibraryW(path);
    // The writer would keep the library from opening its file for reading.
    CloseHandle(file);
    file = module ? CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0) : UINTPTR_MAX;
    if (file == UINTPTR_MAX) {
        if (module)
            FreeLibrary(module);
        DeleteFileW(path);
        return ACTION_FAILED;
    }
    out->module = module;
    out->file = file;
    for (unsigned i = 0; i <= n; ++i)
        out->path[i] = i < n ? path[i] : 0;
    return 0;
}

#ifdef _M_IX86
typedef unsigned (API *ActionThread)(void *);
IMPORT uintptr_t CreateThread(const unsigned *, uintptr_t, ActionThread, void *, unsigned, unsigned *);
struct AsyncAction {
    struct ActionModule *module;
    ActionProc proc;
    unsigned session, cleanup;
};

static void release_async(struct AsyncAction *work) {
    lock_slots();
    struct Slot *slot = lookup(work->session, SESSION);
    if (slot) slot->action_running = 0;
    finish(0);
    MsiCloseHandle(work->session);
    release_module(work->module);
    discard(work);
}

// ExitThread also runs FLS callbacks if the DLL exits without returning.
static void API async_cleanup(void *arg) {
    struct AsyncAction *work = arg;
    FlsFree(work->cleanup);
    MsiCloseAllHandles();
    release_async(work);
}

static unsigned API async_entry(void *arg) {
    struct AsyncAction *work = arg;
    lock_slots();
    lookup(work->session, SESSION)->owner = GetCurrentThreadId();
    finish(0);
    if (!FlsSetValue(work->cleanup, work)) {
        async_cleanup(work);
        return ACTION_FAILED;
    }
    return call_custom_action(work->proc, work->session, 0);
}

static unsigned start_async(unsigned session, struct ActionModule *module, ActionProc proc) {
    struct AsyncAction *work = allocate(sizeof(*work));
    if (!work) return NO_MEMORY;
    work->session = async_session(session);
    if (!work->session) {
        discard(work);
        return NO_MEMORY;
    }
    work->module = module;
    work->proc = proc;
    __atomic_add_fetch(&module->refs, 1, __ATOMIC_RELAXED);
    work->cleanup = FlsAlloc(async_cleanup);
    if (work->cleanup == UINT32_MAX) {
        release_async(work);
        return NO_MEMORY;
    }
    uintptr_t thread = CreateThread(NULL, 0, async_entry, work, 0, NULL);
    if (!thread) {
        FlsFree(work->cleanup);
        release_async(work);
        return ACTION_FAILED;
    }
    // Async + Continue: the thread owns work, even if it already exited.
    CloseHandle(thread);
    return 0;
}
#endif

static unsigned run_dll_action(unsigned session, struct Session *state, unsigned db, unsigned row,
                               unsigned type) {
    const int ignore_result = type == (1 | 0x40) || type == (1 | 0x100 | 0x40);
    unsigned binary = 0;
    Unit source[128], target[256];
    char entry[256];
    unsigned n = 128;
    unsigned result = MsiRecordGetStringW(row, 3, source, &n);
    if (!result && !n)
        result = OPEN_FAILED;
    n = 256;
    if (!result)
        result = MsiRecordGetStringW(row, 4, target, &n);
    if (!result) {
        if (!n)
            result = OPEN_FAILED;
        for (unsigned i = 0; i < n; ++i) {
            if (target[i] < 33 || target[i] > 126)
                result = OPEN_FAILED;
            entry[i] = (char)target[i];
        }
        entry[n] = 0;
    }
    // Keep a single DLL instance per Binary row for this installation.
    // The exclusive action flag keeps the session alive without holding
    // the slot lock across DllMain or custom calls into MSI.
    struct ActionModule *module = state->modules;
    if (!result) {
        while (module && !same_property(module->source, source))
            module = module->next;
    }
    if (!result && !module) {
        result = action_row(db, L"SELECT `Data` FROM `Binary` WHERE `Name`=?", source, &binary);
        if (!result)
            result = MsiRecordReadStream(binary, 1, NULL, &n);
        if (!result && (!n || n > 16 * LIMIT))
            result = OPEN_FAILED;
        if (!result) {
            module = allocate(sizeof(*module));
            Byte *payload = allocate(n);
            int hosted = 0;
            if (!module || !payload)
                result = NO_MEMORY;
            else
                result = MsiRecordReadStream(binary, 1, payload, &n);
            if (!result)
                result = load_action(module, payload, n, session, entry, &hosted, ignore_result);
            discard(payload);
            if (hosted) {
                MsiCloseHandle(binary);
                discard(module);
                return result;
            }
            if (result)
                discard(module);
            else {
                for (unsigned i = 0; source[i]; ++i)
                    module->source[i] = source[i];
                module->refs = 1;
                module->next = state->modules;
                state->modules = module;
            }
        }
    }
    MsiCloseHandle(binary);
    if (!result) {
        ActionProc action = (ActionProc)GetProcAddress(module->module, entry);
        if (action) state->invoked = 1;
#ifdef _M_IX86
        if (action && type == (1 | 0x40 | 0x80))
            return start_async(session, module, action);
#endif
        // Continue also covers a function that the DLL lacks. Citrix ships one.
        if (!action) return ignore_result ? 0 : ACTION_FAILED;
        result = call_custom_action(action, session, ignore_result);
    }
    return result;
}

static unsigned move_directory(unsigned session, struct Database *db, const Unit *name, const Unit *value);

// Sets a property, or the place of a directory of the package `db`.
static unsigned run_property_action(unsigned session, unsigned row, struct Database *db) {
    Unit name[256];
    unsigned n = 256;
    unsigned status = MsiRecordGetStringW(row, 3, name, &n);
    if (status || !n)
        return status ? status : INVALID;
    struct Message pattern = {0}, output = {0};
    status = append_field(&pattern, row, 4);
    if (!status)
        status = expand_properties(&output, session, pattern.text);
    if (!status)
        status = db ? move_directory(session, db, name, output.text) : MsiSetPropertyW(session, name, output.text);
    discard(output.text);
    discard(pattern.text);
    return status;
}

// Setup programs rarely tell which action has failed.
static void action_note(const Unit *name, unsigned status) {
    char line[200];
    unsigned n = 0;
    for (const char *text = "[wxe-msi] action "; *text; ++text)
        line[n++] = *text;
    for (unsigned i = 0; name && name[i] && i < 128; ++i)
        line[n++] = name[i] < 127 ? (char)name[i] : '?';
    for (const char *text = " failed: "; *text; ++text)
        line[n++] = *text;
    for (unsigned unit = 1000000000; unit; unit /= 10)
        if (status >= unit || unit == 1)
            line[n++] = (char)('0' + status / unit % 10);
    line[n++] = '\n';
    line[n] = 0;
    OutputDebugStringA(line);
}

unsigned API MsiDoActionW(unsigned session, const Unit *name) {
    const unsigned status = dispatch_action(session, name, 0);
    if (status)
        action_note(name, status);
    return status;
}

// Some packages declare optional tables without storing any rows. Check
// the catalog and stream directory first, without materializing the table.
static int action_has_rows(struct Database *db, const Unit *table) {
    if (!table_id(db, table))
        return 0;
    for (unsigned off = 128; off < db->dir.n; off += 128) {
        const Byte *e = db->dir.p + off;
        if (e[66] == 2 && stream_name(e, table, 1))
            return u32(e + 120) || u32(e + 124);
    }
    return 0;
}

static unsigned launch_conditions(unsigned session, unsigned db) {
    unsigned view = 0;
    unsigned status = MsiDatabaseOpenViewW(db, L"SELECT * FROM `LaunchCondition`", &view);
    if (!status)
        status = MsiViewExecute(view, 0);
    while (!status) {
        unsigned row = 0;
        status = MsiViewFetch(view, &row);
        if (status == NO_MORE) {
            status = 0;
            break;
        }
        if (status)
            break;
        Unit expression[256];
        unsigned count = 256;
        status = MsiRecordGetStringW(row, 1, expression, &count);
        if (!status && MsiEvaluateConditionW(session, expression) != 1) {
            Unit description[256];
            count = 256;
            unsigned message = MsiCreateRecord(0);
            if (message && !MsiRecordGetStringW(row, 2, description, &count) &&
                !MsiRecordSetStringW(message, 0, description))
                MsiProcessMessage(session, 0x01000000, message);
            MsiCloseHandle(message);
            status = ACTION_FAILED;
        }
        MsiCloseHandle(row);
    }
    MsiCloseHandle(view);
    return status;
}

#include "msi_cost.h"

static unsigned resolve_source(unsigned session, const Unit *file) {
    if (!file)
        return 1612;
    unsigned attr = GetFileAttributesW(file);
    if (attr == UINT32_MAX || (attr & 16))
        return 1612;
    unsigned end = 0;
    for (unsigned i = 0; file[i]; ++i)
        if (file[i] == 92 || file[i] == '/')
            end = i + 1;
    if (!end)
        return 1612;
    Unit *directory = allocate((end + 1) * sizeof(Unit));
    if (!directory)
        return NO_MEMORY;
    for (unsigned i = 0; i < end; ++i)
        directory[i] = file[i] == '/' ? 92 : file[i];
    unsigned result = MsiSetPropertyW(session, L"SourceDir", directory);
    discard(directory);
    return result;
}

static unsigned validate_ui_action(unsigned session, unsigned db, struct Database *package,
                                   struct Session *state, const Unit *name) {
    if (same_property(name, L"ResolveSource"))
        return resolve_source(session, state->props->source_file);
    if (same_property(name, L"CostInitialize"))
        return cost_initialize(session, package, state);
    if (same_property(name, L"FileCost") || same_property(name, L"CostFinalize")) {
        unsigned result = MsiSetPropertyW(session, L"CostingComplete", L"0");
        if (!result)
            result = MsiSetPropertyW(session, L"PrimaryVolumeSpaceRequired", NULL);
        if (result)
            return result;
        if (same_property(name, L"FileCost"))
            return file_cost(package, state->cost);
        return cost_finalize(session, db, package, state->cost);
    }
    if (same_property(name, L"AppSearch"))
        return session_search(session);
    if (same_property(name, L"LaunchConditions"))
        return action_has_rows(package, L"LaunchCondition") ? launch_conditions(session, db) : 0;
    if (same_property(name, L"FindRelatedProducts") || same_property(name, L"MigrateFeatureStates"))
        return action_has_rows(package, L"Upgrade") ? NOT_SUPPORTED : 0;
    if (same_property(name, L"IsolateComponents"))
        return action_has_rows(package, L"IsolatedComponent") ? NOT_SUPPORTED : 0;
    if (same_property(name, L"ValidateProductID")) {
        unsigned size = 0;
        unsigned result = MsiGetPropertyW(session, L"ProductID", NULL, &size);
        if (result || size)
            return result;
        // An unvalidated key never creates a ProductID. Packages without
        // a key may prompt later, as specified for ValidateProductID.
        result = MsiGetPropertyW(session, L"PIDKEY", NULL, &size);
        return result ? result : size ? NOT_SUPPORTED : 0;
    }
    return NO_MORE;
}

static unsigned dispatch_action(unsigned session, const Unit *name, unsigned kind) {
    if (!name || !*name)
        return NOT_SUPPORTED;
    if (!kind) {
        const unsigned scheduled = schedule_action(session, name);
        if (scheduled != NO_MORE)
            return scheduled;
    }
    // An action may run others of its session, on its own thread.
    const int inside = !kind && inside_action(session);
    lock_slots();
    struct Slot *slot = lookup(session, SESSION);
    if (!slot || (slot->action_running && !inside) || (slot->session->script_mode != 0) != (kind != 0))
        return finish(slot ? 170 : BAD_HANDLE);
    const unsigned outer = slot->action_running;
    unsigned db = add_slot(DATABASE, slot->db, NULL, 0);
    if (!db)
        return finish(NO_MEMORY);
    slot->action_running = 1;
    struct Session *state = slot->session;
    finish(0);
    unsigned status = kind ? NO_MORE : validate_ui_action(session, db, slot->db, state, name);
    if (status != NO_MORE) {
        MsiCloseHandle(db);
        lock_slots();
        slot->action_running = outer;
        return finish(status);
    }
    unsigned row = 0;
    unsigned result = action_row(db, L"SELECT * FROM `CustomAction` WHERE `Action`=?", name, &row);
    if (result == NO_MORE)
        result = NOT_SUPPORTED;
    // The private transaction callback must match the exact scheduled row.
    if (!result && MsiRecordGetFieldCount(row) > 4 && !MsiRecordIsNull(row, 5))
        result = NOT_SUPPORTED;
    if (!result && kind) {
        result = (unsigned)MsiRecordGetInteger(row, 2) == kind
            ? run_dll_action(session, state, db, row, kind) : NOT_SUPPORTED;
    } else if (!result) {
        // FirstSequence, OncePerProcess and ClientRepeat tell in which of the
        // sequences an action runs. There is only one, and an explicit call
        // runs it in any case. NoImpersonate concerns only the script, and
        // HideTarget only the log.
        unsigned type = (unsigned)MsiRecordGetInteger(row, 2) & ~(0x300u | 0x800 | 0x2000);
        switch (type) {
#ifdef _M_IX86
        case 1 | 0x40 | 0x80: // DLL, Continue, Async
#endif
        case 1:
        case 1 | 0x40: // Continue, whether the function fails or is missing.
            result = run_dll_action(session, state, db, row, type);
            break;
        case 19: // The condition for ending the installation holds.
            OutputDebugStringA("[wxe-msi] the package ends the installation with a message\n");
            result = ACTION_FAILED;
            break;
        case 35:
        case 51:
            result = run_property_action(session, row, type == 35 ? slot->db : NULL);
            break;
        default:
            result = NOT_SUPPORTED;
        }
    }
    MsiCloseHandle(row);
    MsiCloseHandle(db);
    lock_slots();
    slot->action_running = outer;
    return finish(result);
}

#ifdef _M_IX86
unsigned API MsiDoActionA(unsigned session, const char *name) {
    if (!name || !*name)
        return NOT_SUPPORTED;
    Unit *wide = NULL;
    unsigned status = install_text(name, 255, INVALID, &wide);
    if (!status)
        status = MsiDoActionW(session, wide);
    discard(wide);
    return status;
}
#endif
