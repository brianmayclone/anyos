// SPDX-License-Identifier: MIT
// Explicit immediate DLL actions execute in the current client process.
// Never pass a DLL path, entry point or executable to the native MSI worker.
IMPORT uintptr_t LoadLibraryW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT unsigned WxeRandomStrong(void *, unsigned);
IMPORT int FlushFileBuffers(uintptr_t);
IMPORT int DeleteFileW(const Unit *);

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

static unsigned load_action(struct ActionModule *out, const Byte *image, unsigned size) {
    if (size < 64 || u16(image) != 0x5a4d)
        return OPEN_FAILED;
    unsigned pe = u32(image + 60);
    if (pe > size - 26 || u32(image + pe) != 0x4550 || !(u16(image + pe + 22) & 0x2000))
        return OPEN_FAILED;
    if (u16(image + pe + 4) != 0x8664 || u16(image + pe + 24) != 0x20b)
        return BAD_PLATFORM;
    // The package cannot control the staging path. Require a fresh name and
    // exclusive creation, and keep the writer open without delete/write sharing.
    static const Unit prefix[] = L"C:\\Windows\\Temp\\msi-";
    Unit path[64];
    Byte nonce[16];
    if (WxeRandomStrong(nonce, sizeof nonce) != sizeof nonce)
        return ACTION_FAILED;
    unsigned n = 0;
    while (prefix[n]) {
        path[n] = prefix[n];
        ++n;
    }
    for (unsigned i = 0; i < sizeof nonce; ++i) {
        path[n++] = "0123456789abcdef"[nonce[i] >> 4];
        path[n++] = "0123456789abcdef"[nonce[i] & 15];
    }
    for (unsigned i = 0; i < 5; ++i)
        path[n++] = L".dll"[i];
    uintptr_t file = CreateFileW(path, 0x40000000u, 1, NULL, 1, 0, 0);
    if (file == UINTPTR_MAX)
        return ACTION_FAILED;
    unsigned done = 0;
    while (done < size) {
        unsigned written = 0;
        if (!WriteFile(file, image + done, size - done, &written, NULL) ||
            !written || written > size - done)
            break;
        done += written;
    }
    uintptr_t module = done == size && FlushFileBuffers(file) ? LoadLibraryW(path) : 0;
    CloseHandle(file);
    if (!DeleteFileW(path) || !module) {
        if (module)
            FreeLibrary(module);
        return ACTION_FAILED;
    }
    out->module = module;
    return 0;
}

unsigned API MsiDoActionW(unsigned session, const Unit *name) {
    if (!name || !*name)
        return NOT_SUPPORTED;
    lock_slots();
    struct Slot *slot = lookup(session, SESSION);
    if (!slot || slot->action_running)
        return finish(slot ? 170 : BAD_HANDLE);
    unsigned db = add_slot(DATABASE, slot->db, NULL, 0);
    if (!db)
        return finish(NO_MEMORY);
    slot->action_running = 1;
    struct Session *state = slot->session;
    finish(0);
    unsigned row = 0, binary = 0;
    unsigned result = action_row(db, L"SELECT * FROM `CustomAction` WHERE `Action`=?", name, &row);
    if (result == NO_MORE)
        result = NOT_SUPPORTED;
    // Type 1 only. Reject deferred, asynchronous and impersonation flags.
    if (!result && (MsiRecordGetInteger(row, 2) != 1 ||
                    (MsiRecordGetFieldCount(row) > 4 && !MsiRecordIsNull(row, 5))))
        result = NOT_SUPPORTED;
    Unit source[128], target[256];
    char entry[256];
    unsigned n = 128;
    if (!result)
        result = MsiRecordGetStringW(row, 3, source, &n);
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
            if (!module || !payload)
                result = NO_MEMORY;
            else
                result = MsiRecordReadStream(binary, 1, payload, &n);
            if (!result)
                result = load_action(module, payload, n);
            discard(payload);
            if (result)
                discard(module);
            else {
                for (unsigned i = 0; source[i]; ++i)
                    module->source[i] = source[i];
                module->next = state->modules;
                state->modules = module;
            }
        }
    }
    MsiCloseHandle(binary);
    MsiCloseHandle(row);
    MsiCloseHandle(db);
    if (!result) {
        ActionProc action = (ActionProc)GetProcAddress(module->module, entry);
        result = action ? action(session) : ACTION_FAILED;
    }
    lock_slots();
    slot->action_running = 0;
    return finish(result);
}
