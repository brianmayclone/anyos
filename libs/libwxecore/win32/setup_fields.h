// The fields of INF lines, and the wide forms of the functions that open and search.
// Included by setup_inf.c.
static u32 inf_wide(const char *text, u16 *out, u32 size, u32 *required) {
    int n = MultiByteToWideChar(0, 0, text, -1, NULL, 0);
    if (required) *required = n;
    if (!out) return !size || inf_fail(87);
    if (size < (u32)n) return inf_fail(122);
    return MultiByteToWideChar(0, 0, text, -1, out, size) != 0;
}
// Field 0 is the key. A line without one has the first value there as well. The text
// stays valid until the next call for this INF. Returns the number of fields behind
// the key, or -1.
static int inf_get(const InfContext *c, u32 wanted, char **out) {
    if (!c || !inf_handle(c->inf) || c->section >= c->inf->inf.sections_used) return inf_fail(87) - 1;
    RegInf *inf = &c->inf->inf;
    InfSection *s = &inf->sections[c->section];
    if (c->line >= s->end - s->start) return inf_fail(87) - 1;
    char *key, *rest = inf_line(inf, s->start + c->line, &key);
    int count = 0;
    *out = NULL;
    if (key && !wanted) {
        if (!inf_expand(inf, key, inf->fields[0])) return inf_fail(13) - 1;
        *out = inf->fields[0];
    }
    while (rest) {
        char *field = inf_field(&rest);
        if (!field) return inf_fail(13) - 1;
        ++count;
        if ((u32)count != (wanted || key ? wanted : 1)) continue;
        if (!inf_expand(inf, field, inf->fields[0])) return inf_fail(13) - 1;
        *out = inf->fields[0];
    }
    return count;
}
u32 WIN(SetupGetFieldCount, 4) SetupGetFieldCount(const InfContext *c) {
    char *text;
    // The number has no place for an error, which needs a last error of its own.
    int n = inf_get(c, UINT32_MAX, &text);
    return n < 0 ? 0 : n;
}
int WIN(SetupGetStringFieldW, 20)
    SetupGetStringFieldW(const InfContext *c, u32 index, u16 *out, u32 size, u32 *required) {
    char *text;
    if (inf_get(c, index, &text) < 0) return 0;
    return text ? inf_wide(text, out, size, required) : inf_fail(87);
}
int WIN(SetupGetIntField, 12) SetupGetIntField(const InfContext *c, u32 index, int *out) {
    char *text;
    u32 value;
    if (!out) return inf_fail(87);
    if (inf_get(c, index, &text) < 0) return 0;
    if (!text) return inf_fail(87);
    int minus = *text == '-';
    if (!inf_number(text + (minus || *text == '+'), &value)) return inf_fail(13);
    *out = minus ? -(int)value : (int)value;
    return 1;
}
InfHandle WIN(SetupOpenInfFileW, 16) SetupOpenInfFileW(const u16 *name, const u16 *class, u32 style, u32 *line) {
    char text[INF_PATH];
    (void)class;
    if (!name) return inf_refuse(87);
    return inf_ansi(name, text) ? SetupOpenInfFileA(text, NULL, style, line) : inf_refuse(1113);
}
// Without a name the layout files of Windows are meant. Everything that a package
// needs stands in its own INF here, so there is nothing to add.
int WIN(SetupOpenAppendInfFileW, 12) SetupOpenAppendInfFileW(const u16 *name, SetupInf *h, u32 *line) {
    if (line) *line = 0;
    if (!inf_handle(h)) return inf_fail(6);
    return name ? inf_fail(2) : 1;
}
int WIN(SetupFindFirstLineW, 16)
    SetupFindFirstLineW(SetupInf *h, const u16 *section, const u16 *key, InfContext *out) {
    char part[INF_PATH], name[INF_PATH];
    if (!section || !inf_ansi(section, part) || (key && !inf_ansi(key, name))) return inf_fail(87);
    return SetupFindFirstLineA(h, part, key ? name : NULL, out);
}
int WIN(SetupFindNextMatchLineW, 12)
    SetupFindNextMatchLineW(const InfContext *in, const u16 *key, InfContext *out) {
    char name[INF_PATH];
    if (!in || !out || !inf_handle(in->inf) || (key && !inf_ansi(key, name))) return inf_fail(87);
    return inf_find(in->inf, in->section, in->line + 1, key ? name : NULL, out);
}
// The section for this kind of computer stands beside the plain one.
static int inf_actual(SetupInf *h, const char *name, char *out, const char **extension) {
    static const char *const kinds[] = {".NTamd64", ".NT", ""};
    unsigned n = inf_length(name);
    for (unsigned i = 0; i < 3; ++i) {
        unsigned more = inf_length(kinds[i]);
        if (n + more >= INF_PATH) return inf_fail(122);
        __builtin_memcpy(out, name, n);
        __builtin_memcpy(out + n, kinds[i], more + 1);
        *extension = kinds[i];
        if (inf_section(&h->inf, out)) return 1;
    }
    return 1;
}
int WIN(SetupDiGetActualSectionToInstallExW, 32)
    SetupDiGetActualSectionToInstallExW(SetupInf *h, const u16 *section, const void *platform, u16 *out, u32 size,
                                        u32 *required, u16 **extension, void *reserved) {
    char name[INF_PATH], found[INF_PATH];
    const char *kind;
    (void)platform;
    if (extension) *extension = NULL;
    if (!inf_handle(h)) return inf_fail(6);
    if (reserved || !section || !inf_ansi(section, name)) return inf_fail(87);
    if (!inf_actual(h, name, found, &kind) || !inf_wide(found, out, size, required)) return 0;
    if (extension && out && *kind) *extension = out + inf_length(name);
    return 1;
}
