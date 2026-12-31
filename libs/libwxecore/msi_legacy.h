// SPDX-License-Identifier: MIT
// Installer functions that 32-bit setup engines look up at start, although
// most of them are never called. Whatever needs data that WXE does not keep
// reports ERROR_CALL_NOT_IMPLEMENTED.
unsigned API MsiConfigureProductExA(const char *code, int level, int state, const char *properties) {
    Unit wide[39], *args = NULL;
    if (!code || MultiByteToWideChar(0, 0, code, -1, wide, 39) != 39)
        return INVALID;
    unsigned status = properties ? install_text(properties, 8192, 1639, &args) : 0;
    if (!status)
        status = MsiConfigureProductExW(wide, level, state, args);
    discard(args);
    return status;
}

unsigned API MsiFormatRecordA(unsigned session, unsigned record, char *out, unsigned *size) {
    struct Message message = {0};
    unsigned status = size ? format_record(session, record, &message) : INVALID;
    if (!status)
        status = copy_property_a(message.text ? message.text : L"", message.len, out, size);
    discard(message.text);
    return status;
}

unsigned API MsiGetLanguage(unsigned session) {
    Unit text[12];
    unsigned size = 12, value = 0;
    if (MsiGetPropertyW(session, L"ProductLanguage", text, &size))
        return 0;
    for (unsigned i = 0; i < size && text[i] >= '0' && text[i] <= '9'; ++i)
        value = value * 10 + text[i] - '0';
    return value & 0xffff;
}

// The table of a view stays open until its handle is closed.
unsigned API MsiViewClose(unsigned view) {
    lock_slots();
    return finish(lookup(view, VIEW) ? 0 : BAD_HANDLE);
}
unsigned API MsiGetLastErrorRecord(void) { return 0; }

unsigned API MsiGetComponentStateA(unsigned session, const char *name, int *installed, int *action) {
    if (!name || !*name)
        return INVALID;
    Unit *wide = NULL;
    unsigned status = install_text(name, 255, INVALID, &wide);
    if (!status)
        status = MsiGetComponentStateW(session, wide, installed, action);
    discard(wide);
    return status;
}

// Column names in the order of the query. Column types are not kept.
unsigned API MsiViewGetColumnInfo(unsigned view, int types, unsigned *out) {
    if (!out)
        return INVALID;
    *out = 0;
    if (types)
        return types == 1 ? 120 : INVALID;
    lock_slots();
    struct Slot *s = lookup(view, VIEW);
    if (!s || s->view->live)
        return finish(s ? 120 : BAD_HANDLE);
    unsigned count = s->view->fields, status = 0, handle = 0;
    struct RecordField *fields = allocate((count + 1) * sizeof(*fields));
    if (!fields)
        return finish(NO_MEMORY);
    fields[0].number = INT32_MIN;
    for (unsigned i = 0; i < count && !status; ++i) {
        fields[i + 1].number = INT32_MIN;
        fields[i + 1].changed = 1;
        status = package_text(s->db, s->view->columns[s->view->projection[i]].name,
                              &fields[i + 1].text);
    }
    if (!status && !(handle = add_slot(RECORD, NULL, NULL, 0)))
        status = NO_MEMORY;
    if (!status) {
        slots[handle % SLOTS].count = count;
        slots[handle % SLOTS].fields = fields;
        *out = handle;
        return finish(0);
    }
    for (unsigned i = 0; i <= count; ++i)
        discard(fields[i].text);
    discard(fields);
    return finish(status);
}

// Only temporary rows of the Registry table can be inserted. They belong to
// the running installation and never change the package.
unsigned API MsiViewModify(unsigned view, unsigned mode, unsigned record) {
    enum { INSERT_TEMPORARY = 7, COLUMNS = 6 };
    lock_slots();
    struct Slot *s = lookup(view, VIEW);
    if (!s || !lookup(record, RECORD))
        return finish(BAD_HANDLE);
    struct View *v = s->view;
    int usable = mode == INSERT_TEMPORARY && s->session && !v->live && v->fields == COLUMNS &&
                 v->physical == COLUMNS && matches(s->db, v->table_id, L"Registry");
    for (unsigned i = 0; usable && i < COLUMNS; ++i)
        usable = v->projection[i] == i;
    finish(0);
    if (!usable)
        return 120;
    static const Unit mark[] = {ROW_MARK, 'R', 'e', 'g', 'i', 's', 't', 'r', 'y', ROW_MARK, 0};
    enum { MARK = 10, MAX_ROW = 8192 };
    Unit name[256], *text = allocate((MAX_ROW + 1) * sizeof(Unit));
    if (!text)
        return NO_MEMORY;
    for (unsigned i = 0; i < MARK; ++i)
        name[i] = mark[i];
    unsigned n = 256 - MARK, at = 0;
    unsigned status = MsiRecordGetStringW(record, 1, name + MARK, &n);
    if (!status && !n)
        status = INVALID;
    for (unsigned i = 2; i <= COLUMNS && !status; ++i) {
        if (i > 2)
            text[at++] = 31;
        n = MAX_ROW - at;
        status = MsiRecordGetStringW(record, i, text + at, &n);
        for (unsigned j = 0; j < n && !status; ++j)
            if (text[at + j] < 32)
                status = INVALID;
        at += n;
        if (!status && at + 1 >= MAX_ROW)
            status = INVALID;
    }
    if (!status)
        status = store_change(view, VIEW, name, text);
    discard(text);
    return status;
}

unsigned API MsiEnumProductsA(unsigned index, char *out) {
    Unit wide[39];
    if (!out)
        return INVALID;
    unsigned status = MsiEnumProductsW(index, wide);
    for (unsigned i = 0; !status && i < 39; ++i)
        out[i] = (char)wide[i];
    return status;
}

unsigned API MsiEnumRelatedProductsA(const char *upgrade, unsigned reserved, unsigned index, char *out) {
    Unit code[39], wide[39];
    if (!upgrade || !out || MultiByteToWideChar(0, 0, upgrade, -1, code, 39) != 39)
        return INVALID;
    unsigned status = MsiEnumRelatedProductsW(code, reserved, index, wide);
    for (unsigned i = 0; !status && i < 39; ++i)
        out[i] = (char)wide[i];
    return status;
}

int API MsiGetComponentPathA(const char *product, const char *component, char *out, unsigned *size) {
    Unit code[39], id[39], path[261];
    unsigned n = 261;
    if (!product || !component || MultiByteToWideChar(0, 0, product, -1, code, 39) != 39 ||
        MultiByteToWideChar(0, 0, component, -1, id, 39) != 39)
        return STATE_INVALID;
    int state = MsiGetComponentPathW(code, id, out || size ? path : NULL, out || size ? &n : NULL);
    if ((out || size) && (state == 3 || state == 4)) {
        unsigned status = size ? copy_property_a(path, n, out, size) : INVALID;
        if (status)
            return status == MORE_DATA ? -3 : STATE_INVALID;
    }
    return state;
}

int API MsiLocateComponentA(const char *component, char *out, unsigned *size) {
    Unit id[39], product[39];
    if (!component || MultiByteToWideChar(0, 0, component, -1, id, 39) != 39 || !guid(id) || (out && !size))
        return STATE_INVALID;
    unsigned status = MsiGetProductCodeW(id, product);
    if (status)
        return status == UNKNOWN_COMPONENT ? STATE_UNKNOWN : STATE_BAD_CONFIG;
    char code[39];
    for (unsigned i = 0; i < 39; ++i)
        code[i] = (char)product[i];
    return MsiGetComponentPathA(code, component, out, size);
}

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
#define REFUSE(name, ...) unsigned API name(__VA_ARGS__) { return 120; }
#define W32 unsigned
REFUSE(MsiDatabaseApplyTransformA, W32 a, const char *b, W32 c)
REFUSE(MsiGetFeatureCostA, W32 a, const char *b, W32 c, W32 d, W32 *e)
REFUSE(MsiGetFeatureStateA, W32 a, const char *b, W32 *c, W32 *d)
REFUSE(MsiGetFeatureValidStatesA, W32 a, const char *b, W32 *c)
REFUSE(MsiGetSourcePathA, W32 a, const char *b, char *c, W32 *d)
REFUSE(MsiGetSummaryInformationA, W32 a, const char *b, W32 c, W32 *d)
REFUSE(MsiRecordSetStreamA, W32 a, W32 b, const char *c)
REFUSE(MsiSetComponentStateA, W32 a, const char *b, W32 c)
REFUSE(MsiSetFeatureStateA, W32 a, const char *b, W32 c)
REFUSE(MsiSetInstallLevel, W32 a, W32 b)
REFUSE(MsiVerifyDiskSpace, W32 a)
REFUSE(MsiSetMode, W32 a, W32 b, W32 c)
REFUSE(MsiSummaryInfoGetPropertyA, W32 a, W32 b, W32 *c, W32 *d, void *e, char *f, W32 *g)
REFUSE(MsiSummaryInfoGetPropertyCount, W32 a, W32 *b)
REFUSE(MsiViewGetErrorA, W32 a, char *b, W32 *c)
REFUSE(MsiEnableLogA, W32 a, const char *b, W32 c)
REFUSE(MsiSetFeatureAttributesA, W32 a, const char *b, W32 c)
#undef W32
#undef REFUSE
#pragma clang diagnostic pop
