// SPDX-License-Identifier: MIT
// InstallUISequence of a package, for an installation with full interface.
// No dialog is shown: each one counts as confirmed with its default values.
// Custom actions between them do run, for example to start the setup program
// of a runtime, and ExecuteAction performs the transaction itself.
// Properties that these actions set stay in this sequence.
static unsigned action_row(unsigned, const Unit *, const Unit *, unsigned *);
static int action_has_rows(struct Database *, const Unit *);
int API MsiEvaluateConditionW(unsigned, const Unit *);
enum { UI_ACTIONS = 256, UI_FULL = 5 };
struct UiAction {
    int sequence;
    Unit name[128], condition[512];
};

static void ui_note(const char *text, const Unit *name) {
    char line[200];
    unsigned n = 0;
    while (text[n]) { line[n] = text[n]; ++n; }
    for (unsigned i = 0; name[i] && n < sizeof line - 2; ++i) line[n++] = name[i] < 127 ? (char)name[i] : '?';
    line[n++] = '\n';
    line[n] = 0;
    OutputDebugStringA(line);
}

// NAME=value or NAME="value with ""quotes""", separated by blanks. Names are
// read as uppercase, see options.rs.
static unsigned ui_properties(unsigned session, const Unit *text) {
    if (!text)
        return 0;
    unsigned length = 0;
    while (text[length])
        if (++length > 8192)
            return 1639;
    Unit *copy = allocate((length + 1) * sizeof(Unit));
    if (!copy)
        return NO_MEMORY;
    unsigned status = 0;
    while (!status) {
        while (*text == ' ' || *text == '\t') ++text;
        if (!*text)
            break;
        unsigned n = 0;
        while (*text && *text != '=' && *text != ' ') copy[n++] = upper(*text++);
        copy[n] = 0;
        if (!n || *text++ != '=') {
            status = 1639;
            break;
        }
        Unit *value = copy + n + 1;
        int quoted = *text == '"';
        text += quoted;
        for (n = 0; *text && (quoted || (*text != ' ' && *text != '\t')); ++text) {
            if (quoted && *text == '"') {
                if (text[1] != '"')
                    break;
                ++text;
            }
            value[n++] = *text;
        }
        if (quoted && *text++ != '"') {
            status = 1639;
            break;
        }
        value[n] = 0;
        status = MsiSetPropertyW(session, copy, value);
    }
    discard(copy);
    return status;
}

static unsigned ui_read(unsigned db, struct UiAction *list, unsigned *count) {
    unsigned view = 0;
    unsigned status = MsiDatabaseOpenViewW(db, L"SELECT * FROM `InstallUISequence`", &view);
    if (!status)
        status = MsiViewExecute(view, 0);
    while (!status) {
        unsigned row = 0;
        status = MsiViewFetch(view, &row);
        if (status)
            break;
        // Negative numbers are the dialogs that report the result.
        int sequence = MsiRecordIsNull(row, 3) ? 0 : MsiRecordGetInteger(row, 3);
        if (sequence > 0 && *count == UI_ACTIONS) {
            status = NOT_SUPPORTED;
        } else if (sequence > 0) {
            struct UiAction *a = &list[(*count)++];
            unsigned n = 128, m = 512;
            a->sequence = sequence;
            status = MsiRecordGetStringW(row, 1, a->name, &n);
            if (!status)
                status = MsiRecordGetStringW(row, 2, a->condition, &m);
        }
        MsiCloseHandle(row);
    }
    MsiCloseHandle(view);
    return status == NO_MORE ? 0 : status;
}

static int ui_custom(unsigned db, const Unit *name) {
    unsigned row = 0;
    int found = !action_row(db, L"SELECT * FROM `CustomAction` WHERE `Action`=?", name, &row);
    MsiCloseHandle(row);
    return found;
}

// MsiCloseAllHandles in an action may only close what the action opened.
static void ui_keep(unsigned handle) {
#ifdef _M_IX86
    lock_slots();
    if (handle)
        slots[handle % SLOTS].owner = 0;
    finish(0);
#else
    (void)handle;
#endif
}

static unsigned install_product(const Unit *file, const Unit *properties);

static unsigned interactive_install(const Unit *file, const Unit *properties) {
    unsigned session = 0, db = 0, count = 0, result = 0;
    struct UiAction *list = NULL;
    int installed = 0;
    unsigned status = MsiOpenPackageW(file, &session);
    if (status)
        return install_product(file, properties); // Reports the exact reason.
    lock_slots();
    int sequence = action_has_rows(slots[session % SLOTS].db, L"InstallUISequence") &&
                   action_has_rows(slots[session % SLOTS].db, L"CustomAction");
    finish(0);
    ui_keep(session);
    if (sequence) {
        list = allocate(UI_ACTIONS * sizeof *list);
        db = list ? MsiGetActiveDatabase(session) : 0;
        ui_keep(db);
        status = !list || !db ? NO_MEMORY : ui_read(db, list, &count);
        if (!status)
            status = ui_properties(session, properties);
        if (!status)
            status = MsiSetPropertyW(session, L"UILevel", L"5");
    }
    for (unsigned left = count; !status && left; --left) {
        struct UiAction *next = NULL;
        for (unsigned i = 0; i < count; ++i)
            if (list[i].sequence && (!next || list[i].sequence < next->sequence))
                next = &list[i];
        next->sequence = 0;
        if (*next->condition) {
            int enabled = MsiEvaluateConditionW(session, next->condition);
            if (enabled != 1) {
                if (enabled)
                    ui_note("[wxe-msi] condition not understood: ", next->name);
                continue;
            }
        }
        if (same_property(next->name, L"ExecuteAction")) {
            result = install_product(file, properties);
            installed = 1;
            if (result && result != 3010)
                break;
        } else if (ui_custom(db, next->name)) {
            ui_note("[wxe-msi] interface action: ", next->name);
            unsigned error = MsiDoActionW(session, next->name);
            if (error == NOT_SUPPORTED)
                ui_note("[wxe-msi] unsupported action skipped: ", next->name);
            else if (error) {
                ui_note("[wxe-msi] interface action failed: ", next->name);
                status = error == 1602 ? 1602 : 1603;
            }
        } else {
            // Dialogs are unknown here. The transaction repeats and enforces
            // every standard action, such as the launch conditions.
            MsiDoActionW(session, next->name);
        }
    }
    MsiCloseHandle(db);
    MsiCloseHandle(session);
    discard(list);
    if (status)
        return status;
    return installed ? result : install_product(file, properties);
}

unsigned API MsiInstallProductW(const Unit *file, const Unit *properties) {
    if (!file || !*file)
        return INVALID;
    unsigned level = MsiSetInternalUI(0, NULL);
    return (level & 15) == UI_FULL ? interactive_install(file, properties)
                                   : install_product(file, properties);
}
