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

unsigned API MsiRecordDataSize(unsigned record, unsigned field) {
    unsigned size = 0;
    if (MsiRecordIsNull(record, field))
        return 0;
    if (MsiRecordGetInteger(record, field) != INT32_MIN)
        return 4;
    return MsiRecordGetStringW(record, field, NULL, &size) ? 0 : size;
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

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
#define REFUSE(name, ...) unsigned API name(__VA_ARGS__) { return 120; }
#define W32 unsigned
REFUSE(MsiDatabaseApplyTransformA, W32 a, const char *b, W32 c)
REFUSE(MsiGetComponentStateA, W32 a, const char *b, W32 *c, W32 *d)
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
REFUSE(MsiViewModify, W32 a, W32 b, W32 c)
REFUSE(MsiViewGetColumnInfo, W32 a, W32 b, W32 *c)
REFUSE(MsiEnableLogA, W32 a, const char *b, W32 c)
REFUSE(MsiSetFeatureAttributesA, W32 a, const char *b, W32 c)
#undef W32
#undef REFUSE
#pragma clang diagnostic pop
