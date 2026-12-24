// SPDX-License-Identifier: MIT
// PE32+ Windows Management Instrumentation for programs that read what the
// computer consists of: WbemLocator, ROOT\CIMV2 and SELECT queries on the
// common Win32 classes. The values come from the firmware tables, the
// processor and the system. Changing objects, events and methods are not
// supported and say so.
#include "dispatcher.h"
typedef uint8_t u8;
typedef uint64_t u64;
DISPATCH_IMPORT void *calloc(size_t, size_t);
DISPATCH_IMPORT void free(void *);
u32 GetSystemFirmwareTable(u32, u32, void *, u32);
u32 GetActiveProcessorCount(u16);
int EnumDisplayDevicesW(const u16 *, u32, void *, u32);
int GetPhysicallyInstalledSystemMemory(u64 *);
DISPATCH_IMPORT int GlobalMemoryStatusEx(void *);
DISPATCH_IMPORT int GetComputerNameW(u16 *, u32 *);
DISPATCH_IMPORT int RtlGetVersion(void *);
DISPATCH_IMPORT u16 *SysAllocString(const u16 *);
DISPATCH_IMPORT void *SafeArrayCreateVector(u16, int, u32);
DISPATCH_IMPORT int SafeArrayPutElement(void *, int *, void *);

enum { POINTER = 0x80004003u, NO_INTERFACE = 0x80004002u, NO_AGGREGATION = 0x80040110u, OOM = 0x80041006u,
       NOT_FOUND = 0x80041002u, INVALID = 0x80041008u, UNSUPPORTED = 0x8004100cu, BAD_NAMESPACE = 0x8004100eu,
       BAD_CLASS = 0x80041010u, BAD_QUERY = 0x80041017u, NO_MORE = 0x40005u };
typedef struct { u32 a; u16 b, c; u8 d[8]; } Guid;
#define COM_ID(n) {n, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}
static const Guid unknown = COM_ID(0), class_factory = COM_ID(1), client_security = COM_ID(0x13d);
static const Guid locator_class = {0x4590f811, 0x1d3a, 0x11d0, {0x89, 0x1f, 0, 0xaa, 0, 0x4b, 0x2e, 0x24}};
static const Guid locator_id = {0xdc12a687, 0x737f, 0x11cf, {0x88, 0x4d, 0, 0xaa, 0, 0x4b, 0x2e, 0x24}};
static const Guid services_id = {0x9556dc99, 0x828c, 0x11cf, {0xa3, 0x7e, 0, 0xaa, 0, 0x32, 0x40, 0xc7}};
static const Guid enum_id = {0x027947e1, 0xd731, 0x11ce, {0xa3, 0x57, 0, 0, 0, 0, 0, 1}};
static const Guid object_id = {0xdc12a681, 0x737f, 0x11cf, {0x88, 0x4d, 0, 0xaa, 0, 0x4b, 0x2e, 0x24}};
static int same(const Guid *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *a); }

static u16 lower(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int equal(const u16 *a, const u16 *b) {
    while (*a && lower(*a) == lower(*b)) ++a, ++b;
    return lower(*a) == lower(*b);
}

// CIM types. Automation has no unsigned 64-bit value, so those are text.
enum { SINT32 = 3, STRING = 8, BOOLEAN = 11, UINT8 = 17, UINT16 = 18, UINT32 = 19, UINT64 = 21, TABLE = 0x2000 | UINT8 };
enum { TEXT = 96, PROPERTIES = 28, ROWS = 64 };
typedef struct { const u16 *name; u32 type; u64 number; u16 text[TEXT]; } Property;
typedef struct Item Item;
enum { FACTORY, LOCATOR, SERVICES, ENUMERATOR, OBJECT };
struct Item {
    const void *const *v, *const *security;
    u32 refs, kind, count, at, error;
    union {
        Item *rows[ROWS];
        struct { const u16 *class; Property p[PROPERTIES]; } object;
    };
};
static const void *const *const tables[];
static const void *const security_table[];
static Item *make(u32 kind) {
    Item *i = calloc(1, sizeof *i);
    if (!i) return 0;
    i->v = tables[kind];
    i->security = security_table;
    i->refs = 1;
    i->kind = kind;
    return i;
}
static u32 add_ref(Item *i) { return __atomic_add_fetch(&i->refs, 1, __ATOMIC_RELAXED); }
static u32 release(Item *i) {
    u32 n = __atomic_sub_fetch(&i->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    if (i->kind == ENUMERATOR)
        for (u32 r = 0; r < i->count; ++r) release(i->rows[r]);
    free(i);
    return 0;
}
static u32 query(Item *i, const Guid *iid, void **out) {
    static const Guid *const own[] = {&class_factory, &locator_id, &services_id, &enum_id, &object_id};
    if (!out) return POINTER;
    *out = 0;
    if (!iid) return INVALID;
    if (same(iid, &unknown) || same(iid, own[i->kind])) *out = i;
    else if (same(iid, &client_security) && (i->kind == SERVICES || i->kind == ENUMERATOR)) *out = &i->security;
    else return NO_INTERFACE;
    add_ref(i);
    return 0;
}
static u32 unsupported(void) { return UNSUPPORTED; }

// Provider and caller are the same process, so every blanket is satisfied.
static Item *secured(void *face) { return (Item *)((u8 *)face - offsetof(Item, security)); }
static u32 security_query(void *f, const Guid *iid, void **out) { return query(secured(f), iid, out); }
static u32 security_add(void *f) { return add_ref(secured(f)); }
static u32 security_release(void *f) { return release(secured(f)); }
static u32 security_set(void *f, void *proxy, u32 authn, u32 authz, u16 *name, u32 level, u32 imp, void *auth, u32 caps) {
    (void)f, (void)authn, (void)authz, (void)name, (void)level, (void)imp, (void)auth, (void)caps;
    return proxy ? 0 : 0x80070057u;
}
static const void *const security_table[] = {security_query, security_add, security_release, unsupported, security_set,
                                             unsupported};
__declspec(dllexport) u32 CoSetProxyBlanket(void *proxy, u32 authn, u32 authz, u16 *name, u32 level, u32 imp,
                                            void *auth, u32 caps) {
    if (!proxy) return 0x80070057u;
    void *face;
    u32 hr = ((u32(*)(void *, const Guid *, void **))(*(void ***)proxy)[0])(proxy, &client_security, &face);
    if (hr) return hr;
    void **v = *(void ***)face;
    hr = ((u32(*)(void *, void *, u32, u32, u16 *, u32, u32, void *, u32))v[4])(face, proxy, authn, authz, name, level,
                                                                              imp, auth, caps);
    ((u32(*)(void *))v[2])(face);
    return hr;
}

// Properties

static Property *add(Item *o, const u16 *name, u32 type) {
    if (o->count == PROPERTIES) return 0;
    Property *p = &o->object.p[o->count++];
    p->name = name;
    p->type = type;
    return p;
}
static void number(Item *o, const u16 *name, u32 type, u64 value) {
    Property *p = add(o, name, type);
    if (p) p->number = value;
}
static void text(Item *o, const u16 *name, const u16 *value) {
    Property *p = add(o, name, STRING);
    if (!p || !value) return;
    p->number = 1; // zero stands for NULL
    for (u32 i = 0; i < TEXT - 1 && value[i]; ++i) p->text[i] = value[i];
}
static u32 decimal(u64 value, u16 *out) {
    u16 digits[20];
    u32 n = 0, at = 0;
    do digits[n++] = (u16)('0' + value % 10);
    while (value /= 10);
    while (n) out[at++] = digits[--n];
    out[at] = 0;
    return at;
}
typedef struct { u16 type, reserved[3]; union { int i; short b; void *p; u64 raw; }; u64 more; } Variant;
static u32 give_table(Variant *out);
static u32 give(const Property *p, Variant *out, int *type, int *flavor) {
    if (type) *type = (int)p->type;
    if (flavor) *flavor = 0; // WBEM_FLAVOR_ORIGIN_LOCAL
    if (!out) return 0;
    *out = (Variant){0};
    u16 digits[24];
    const u16 *value = p->text;
    switch (p->type) {
    case BOOLEAN: out->type = 11; out->b = p->number ? -1 : 0; return 0;
    case SINT32: case UINT16: case UINT32: out->type = 3; out->i = (int)p->number; return 0;
    case UINT8: out->type = 17; out->i = (int)(p->number & 255); return 0;
    case TABLE: return give_table(out);
    case UINT64: decimal(p->number, digits); value = digits; break;
    default: if (!p->number) { out->type = 1; return 0; }
    }
    if (!(out->p = SysAllocString(value))) return OOM;
    out->type = 8;
    return 0;
}
static u32 object_get(Item *o, const u16 *name, int flags, Variant *out, int *type, int *flavor) {
    if (!name || flags) return INVALID;
    for (u32 i = 0; i < o->count; ++i)
        if (equal(o->object.p[i].name, name)) return give(&o->object.p[i], out, type, flavor);
    if (equal(name, L"__CLASS")) {
        Property p = {.name = name, .type = STRING, .number = 1};
        for (u32 i = 0; o->object.class[i]; ++i) p.text[i] = o->object.class[i];
        return give(&p, out, type, flavor);
    }
    return NOT_FOUND;
}
static u32 object_names(Item *o, const u16 *qualifier, int flags, void *value, void **out) {
    (void)flags, (void)value;
    if (!out) return INVALID;
    *out = 0;
    if (qualifier) return UNSUPPORTED;
    void *list = SafeArrayCreateVector(8, 0, o->count);
    if (!list) return OOM;
    for (int i = 0; i < (int)o->count; ++i) {
        extern __declspec(dllimport) void SysFreeString(u16 *);
        u16 *name = SysAllocString(o->object.p[i].name);
        SafeArrayPutElement(list, &i, name); // copies the string
        SysFreeString(name);
    }
    *out = list;
    return 0;
}
static u32 object_begin(Item *o, int flags) {
    (void)flags;
    o->at = 0;
    return 0;
}
static u32 object_next(Item *o, int flags, u16 **name, Variant *out, int *type, int *flavor) {
    (void)flags;
    if (name) *name = 0;
    if (o->at >= o->count) return NO_MORE;
    const Property *p = &o->object.p[o->at++];
    if (name && !(*name = SysAllocString(p->name))) return OOM;
    return give(p, out, type, flavor);
}
static u32 object_end(Item *o) { return object_begin(o, 0); }

// Firmware tables

#include "smbios.h"
typedef SmbiosRecord Record;
#define record smbios_record
#define field smbios_field
static u8 *firmware(u32 *size) {
    u32 need = GetSystemFirmwareTable(0x52534d42, 0, 0, 0);
    u8 *data = need > 8 ? calloc(need, 1) : 0;
    if (data && GetSystemFirmwareTable(0x52534d42, 0, data, need) != need) {
        free(data);
        data = 0;
    }
    *size = data ? need : 0;
    return data;
}
static void firmware_text(Item *o, const u16 *name, Record r, u32 at) {
    u16 wide[TEXT];
    u32 n = smbios_text(r, at, wide, TEXT);
    text(o, name, n ? wide : 0);
}

// Classes. Each function fills row number `row` and returns zero after the last.

static int os_row(Item *o, u32 row) {
    if (row) return 0;
    struct { u32 size, major, minor, build, platform; u16 pack[128]; } v = {.size = sizeof v};
    RtlGetVersion(&v);
    u16 version[40], build[12];
    u32 n = decimal(v.major, version);
    version[n++] = '.';
    n += decimal(v.minor, version + n);
    version[n++] = '.';
    decimal(v.build, version + n);
    decimal(v.build, build);
    const u16 *name = v.build >= 22000 ? L"Microsoft Windows 11 Pro" : L"Microsoft Windows 10 Pro";
    text(o, L"Caption", name);
    text(o, L"Name", name);
    text(o, L"Version", version);
    text(o, L"BuildNumber", build);
    text(o, L"OSArchitecture", L"64-bit");
    text(o, L"Manufacturer", L"Microsoft Corporation");
    text(o, L"CSDVersion", v.pack[0] ? v.pack : 0);
    text(o, L"SystemDirectory", L"C:\\Windows\\system32");
    text(o, L"WindowsDirectory", L"C:\\Windows");
    number(o, L"OperatingSystemSKU", UINT32, 48);
    number(o, L"ProductType", UINT32, 1);
    number(o, L"ServicePackMajorVersion", UINT16, 0);
    struct { u32 size, load; u64 total, free, rest[5]; } m = {.size = sizeof m};
    if (GlobalMemoryStatusEx(&m)) {
        number(o, L"TotalVisibleMemorySize", UINT64, m.total / 1024);
        number(o, L"FreePhysicalMemory", UINT64, m.free / 1024);
    }
    return 1;
}
static const u8 *tables_data;
static u32 tables_size;
// The bytes behind the head as an array.
static u32 give_table(Variant *out) {
    void *bytes = SafeArrayCreateVector(UINT8, 0, tables_size - SMBIOS_HEAD);
    if (!bytes) return OOM;
    for (int i = 0; i < (int)(tables_size - SMBIOS_HEAD); ++i) SafeArrayPutElement(bytes, &i, (void *)(tables_data + SMBIOS_HEAD + i));
    out->type = TABLE;
    out->p = bytes;
    return 0;
}
static int find_record(u32 type, u32 index, Record *r) { return record(tables_data, tables_size, type, index, r); }

static int system_row(Item *o, u32 row) {
    if (row) return 0;
    Record r;
    u16 name[64];
    u32 cap = 64;
    text(o, L"Name", GetComputerNameW(name, &cap) ? name : 0);
    if (find_record(1, 0, &r)) {
        firmware_text(o, L"Manufacturer", r, 4);
        firmware_text(o, L"Model", r, 5);
        firmware_text(o, L"SystemSKUNumber", r, 0x19);
        firmware_text(o, L"SystemFamily", r, 0x1a);
    }
    struct { u32 size, load; u64 total, rest[6]; } m = {.size = sizeof m};
    if (GlobalMemoryStatusEx(&m)) number(o, L"TotalPhysicalMemory", UINT64, m.total);
    u32 packages = 0;
    while (find_record(4, packages, &r)) ++packages;
    number(o, L"NumberOfProcessors", UINT32, packages ? packages : 1);
    number(o, L"NumberOfLogicalProcessors", UINT32, GetActiveProcessorCount(0xffff));
    text(o, L"SystemType", L"x64-based PC");
    return 1;
}
static int product_row(Item *o, u32 row) {
    Record r;
    if (row || !find_record(1, 0, &r)) return 0;
    firmware_text(o, L"Vendor", r, 4);
    firmware_text(o, L"Name", r, 5);
    firmware_text(o, L"Version", r, 6);
    return 1;
}
static int board_row(Item *o, u32 row) {
    Record r;
    if (!find_record(2, row, &r)) return 0;
    firmware_text(o, L"Manufacturer", r, 4);
    firmware_text(o, L"Product", r, 5);
    firmware_text(o, L"Version", r, 6);
    text(o, L"Name", L"Base Board");
    return 1;
}
static int bios_row(Item *o, u32 row) {
    Record r;
    if (row || !find_record(0, 0, &r)) return 0;
    firmware_text(o, L"Manufacturer", r, 4);
    firmware_text(o, L"SMBIOSBIOSVersion", r, 5);
    firmware_text(o, L"Name", r, 5);
    firmware_text(o, L"Version", r, 5);
    number(o, L"SMBIOSMajorVersion", UINT16, tables_data[1]);
    number(o, L"SMBIOSMinorVersion", UINT16, tables_data[2]);
    return 1;
}
static int memory_row(Item *o, u32 row) {
    Record r;
    u32 size = 0;
    for (u32 i = 0;; ++i) { // empty sockets have no Win32_PhysicalMemory
        if (!find_record(17, i, &r)) return 0;
        size = field(r, 0xc, 2);
        if (size && size != 0xffff && !row--) break;
    }
    u64 bytes = size == 0x7fff ? (u64)(field(r, 0x1c, 4) & INT32_MAX) << 20
              : size & 0x8000 ? (u64)(size & 0x7fff) << 10 : (u64)size << 20;
    number(o, L"Capacity", UINT64, bytes);
    number(o, L"Speed", UINT32, field(r, 0x15, 2));
    number(o, L"ConfiguredClockSpeed", UINT32, field(r, 0x20, 2));
    number(o, L"SMBIOSMemoryType", UINT32, field(r, 0x12, 1));
    number(o, L"FormFactor", UINT16, field(r, 0xe, 1));
    number(o, L"DataWidth", UINT16, field(r, 0xa, 2));
    number(o, L"TotalWidth", UINT16, field(r, 8, 2));
    firmware_text(o, L"DeviceLocator", r, 0x10);
    firmware_text(o, L"BankLabel", r, 0x11);
    firmware_text(o, L"Manufacturer", r, 0x17);
    firmware_text(o, L"PartNumber", r, 0x1a);
    text(o, L"Name", L"Physical Memory");
    return 1;
}
static void cpuid(u32 leaf, u32 out[4]) {
    __asm__ volatile("cpuid" : "=a"(out[0]), "=b"(out[1]), "=c"(out[2]), "=d"(out[3]) : "a"(leaf), "c"(0));
}
static int processor_row(Item *o, u32 row) {
    Record r;
    int known = find_record(4, row, &r);
    if (!known && row) return 0;
    u32 word[13] = {0}, leaf[4];
    u16 wide[49] = {0};
    cpuid(0x80000000u, leaf);
    if (leaf[0] >= 0x80000004u) {
        for (u32 i = 0; i < 3; ++i) cpuid(0x80000002u + i, word + 4 * i);
        for (u32 i = 0; i < 48; ++i) wide[i] = ((u8 *)word)[i];
    }
    text(o, L"Name", wide[0] ? wide : 0);
    cpuid(0, leaf);
    const u32 vendor[3] = {leaf[1], leaf[3], leaf[2]};
    for (u32 i = 0; i < 12; ++i) wide[i] = ((const u8 *)vendor)[i];
    wide[12] = 0;
    text(o, L"Manufacturer", wide);
    number(o, L"Architecture", UINT16, 9);
    number(o, L"AddressWidth", UINT16, 64);
    u32 logical = GetActiveProcessorCount(0xffff), packages = 0;
    Record other;
    while (find_record(4, packages, &other)) ++packages;
    if (packages > 1) logical /= packages;
    u32 cores = known ? field(r, 0x23, 1) : 0;
    if (cores == 255 && field(r, 0x2a, 2)) cores = field(r, 0x2a, 2);
    number(o, L"NumberOfCores", UINT32, cores && cores <= logical ? cores : logical);
    number(o, L"NumberOfLogicalProcessors", UINT32, logical);
    if (known) {
        firmware_text(o, L"SocketDesignation", r, 4);
        number(o, L"MaxClockSpeed", UINT32, field(r, 0x14, 2));
        number(o, L"CurrentClockSpeed", UINT32, field(r, 0x16, 2));
    }
    return 1;
}
static int video_row(Item *o, u32 row) {
    struct { u32 size; u16 name[32], text[128]; u32 flags; u16 id[128], key[128]; } d = {.size = sizeof d};
    if (!EnumDisplayDevicesW(0, row, &d, 0)) return 0;
    text(o, L"Name", d.text);
    text(o, L"Caption", d.text);
    text(o, L"Description", d.text);
    text(o, L"PNPDeviceID", d.id[0] ? d.id : 0);
    text(o, L"DriverVersion", 0);
    return 1;
}
// The namespace of the drivers
static int raw_row(Item *o, u32 row) {
    if (row || !tables_data) return 0;
    text(o, L"InstanceName", L"SMBiosData");
    number(o, L"Active", BOOLEAN, 1);
    number(o, L"Used20CallingMethod", BOOLEAN, tables_data[0]);
    number(o, L"SmbiosMajorVersion", UINT8, tables_data[1]);
    number(o, L"SmbiosMinorVersion", UINT8, tables_data[2]);
    number(o, L"DmiRevision", UINT8, tables_data[3]);
    number(o, L"Size", UINT32, tables_size - SMBIOS_HEAD);
    number(o, L"SMBiosData", TABLE, 1);
    return 1;
}
static int no_row(Item *o, u32 row) {
    (void)o, (void)row;
    return 0;
}
static const struct { const u16 *name; int (*row)(Item *, u32); int drivers; } classes[] = {
    {L"Win32_OperatingSystem", os_row}, {L"Win32_ComputerSystem", system_row}, {L"Win32_Processor", processor_row},
    {L"Win32_ComputerSystemProduct", product_row}, {L"Win32_BaseBoard", board_row}, {L"Win32_BIOS", bios_row},
    {L"Win32_PhysicalMemory", memory_row}, {L"Win32_VideoController", video_row}, {L"Win32_Battery", no_row},
    {L"MSSmBios_RawSMBiosTables", raw_row, 1},
};

static u32 instances(const u16 *name, Item *list) {
    u32 kind = 0, hr = 0;
    while (kind < sizeof classes / sizeof *classes && !equal(classes[kind].name, name)) ++kind;
    // list->at: the namespace, see enumerate
    if (kind == sizeof classes / sizeof *classes || classes[kind].drivers != (int)list->at) return BAD_CLASS;
    static void *lock;
    DISPATCH_IMPORT void AcquireSRWLockExclusive(void *);
    DISPATCH_IMPORT void ReleaseSRWLockExclusive(void *);
    AcquireSRWLockExclusive(&lock);
    if (!tables_data) tables_data = firmware(&tables_size);
    ReleaseSRWLockExclusive(&lock);
    for (u32 row = 0; list->count < ROWS; ++row) {
        Item *o = make(OBJECT);
        if (!o) {
            hr = OOM;
            break;
        }
        o->object.class = classes[kind].name;
        if (!classes[kind].row(o, row)) {
            release(o);
            break;
        }
        list->rows[list->count++] = o;
    }
    return hr;
}

// Queries: SELECT list FROM class [WHERE name = value [AND ...]]

static const u16 *word(const u16 *p, u16 *out, u32 cap) {
    u32 n = 0;
    while (*p == ' ' || (*p >= 9 && *p <= 13)) ++p;
    if (*p == '\'' || *p == '"') {
        u16 quote = *p++;
        while (*p && *p != quote && n < cap - 1) {
            if (*p == '\\' && p[1]) ++p;
            out[n++] = *p++;
        }
        if (*p == quote) ++p;
    } else if (*p == '=' || *p == '<' || *p == '>' || *p == '!') {
        while ((*p == '=' || *p == '<' || *p == '>' || *p == '!') && n < cap - 1) out[n++] = *p++;
    } else if (*p == ',' || *p == '*') out[n++] = *p++;
    else
        while (*p > ' ' && *p != ',' && *p != '=' && *p != '<' && *p != '>' && *p != '!' && n < cap - 1) out[n++] = *p++;
    out[n] = 0;
    return p;
}
static int matches(const Item *o, const u16 *name, const u16 *value) {
    for (u32 i = 0; i < o->count; ++i) {
        const Property *p = &o->object.p[i];
        if (!equal(p->name, name)) continue;
        u16 digits[24];
        if (p->type == STRING) return p->number && equal(p->text, value);
        if (p->type == BOOLEAN) return equal(value, p->number ? L"TRUE" : L"FALSE");
        decimal(p->number, digits);
        return equal(digits, value);
    }
    return -1;
}
static u32 run(const u16 *q, Item *list) {
    u16 token[TEXT], name[TEXT], relation[4];
    q = word(q, token, TEXT);
    if (!equal(token, L"SELECT")) return BAD_QUERY;
    // Every property is delivered, also those that were not asked for.
    do {
        q = word(q, token, TEXT);
        if (!token[0]) return BAD_QUERY;
    } while (!equal(token, L"FROM"));
    q = word(q, token, TEXT);
    u32 hr = token[0] ? instances(token, list) : BAD_QUERY;
    if (hr) return hr;
    q = word(q, token, TEXT);
    if (!token[0]) return 0;
    if (!equal(token, L"WHERE")) return BAD_QUERY;
    do {
        q = word(q, name, TEXT);
        q = word(q, relation, 4);
        q = word(q, token, TEXT);
        int unequal = equal(relation, L"<>") || equal(relation, L"!=");
        if (!name[0] || (!unequal && !equal(relation, L"="))) return BAD_QUERY;
        u32 kept = 0;
        for (u32 i = 0; i < list->count; ++i) {
            int found = matches(list->rows[i], name, token);
            if (found >= 0 && found != unequal) list->rows[kept++] = list->rows[i];
            else release(list->rows[i]);
        }
        list->count = kept;
        q = word(q, token, TEXT);
    } while (equal(token, L"AND"));
    return token[0] ? BAD_QUERY : 0;
}

static u32 enumerate(Item *services, const u16 *source, int is_query, int flags, Item **out) {
    if (!out) return INVALID;
    *out = 0;
    if (!source) return INVALID;
    Item *list = make(ENUMERATOR);
    if (!list) return OOM;
    list->at = services->at;
    u32 hr = is_query ? run(source, list) : instances(source, list);
    // WBEM_FLAG_RETURN_IMMEDIATELY reports a failure with the first object.
    if (hr && !(flags & 0x10)) {
        release(list);
        return hr;
    }
    list->error = hr;
    list->at = 0;
    *out = list;
    return 0;
}
static u32 services_query(Item *s, const u16 *language, const u16 *text, int flags, void *context, Item **out) {
    (void)context;
    if (!language || !text) return INVALID;
    if (!equal(language, L"WQL")) return 0x80041018u; // WBEM_E_INVALID_QUERY_TYPE
    return enumerate(s, text, 1, flags, out);
}
static u32 services_instances(Item *s, const u16 *class, int flags, void *context, Item **out) {
    (void)context;
    return enumerate(s, class, 0, flags, out);
}
static u32 enum_reset(Item *e) {
    e->at = 0;
    return 0;
}
static u32 enum_next(Item *e, int timeout, u32 count, Item **out, u32 *returned) {
    (void)timeout;
    if (returned) *returned = 0;
    if (!out || !returned) return INVALID;
    for (u32 i = 0; i < count; ++i) out[i] = 0;
    if (e->error) return e->error;
    u32 n = 0;
    for (; n < count && e->at < e->count; ++n) {
        out[n] = e->rows[e->at++];
        add_ref(out[n]);
    }
    *returned = n;
    return n == count ? 0 : 1; // WBEM_S_FALSE
}
static u32 enum_skip(Item *e, int timeout, u32 count) {
    (void)timeout;
    u32 left = e->count - e->at;
    e->at += count < left ? count : left;
    return count <= left ? 0 : 1;
}
static u32 enum_clone(Item *e, Item **out) {
    if (!out) return INVALID;
    if (!(*out = make(ENUMERATOR))) return OOM;
    for (u32 i = 0; i < e->count; ++i) add_ref((*out)->rows[i] = e->rows[i]);
    (*out)->count = e->count;
    (*out)->at = e->at;
    (*out)->error = e->error;
    return 0;
}

static u32 connect(Item *l, const u16 *space, const u16 *user, const u16 *password, const u16 *locale, int flags,
                   const u16 *authority, void *context, Item **out) {
    (void)l, (void)user, (void)password, (void)locale, (void)flags, (void)authority, (void)context;
    if (!space || !out) return INVALID;
    *out = 0;
    while ((space[0] == '\\' || space[0] == '/') && (space[1] == '\\' || space[1] == '/')) {
        // Only this computer: \\.\namespace
        if (space[2] != '.' || (space[3] != '\\' && space[3] != '/')) return 0x800706bau; // server unavailable
        space += 4;
    }
    u16 name[24];
    u32 n = 0;
    for (; space[n] && n < 23; ++n) name[n] = space[n] == '/' ? '\\' : space[n];
    name[n] = 0;
    // Drivers publish their classes in ROOT\WMI. Here it
    // has the firmware tables only.
    int drivers = equal(name, L"ROOT\\WMI");
    if (!drivers && !equal(name, L"ROOT\\CIMV2")) return BAD_NAMESPACE;
    if (!(*out = make(SERVICES))) return OOM;
    (*out)->at = (u32)drivers;
    return 0;
}

static u32 create(Item *f, void *outer, const Guid *iid, void **out) {
    (void)f;
    if (out) *out = 0;
    if (outer) return NO_AGGREGATION;
    Item *l = make(LOCATOR);
    if (!l) return 0x8007000eu;
    u32 hr = query(l, iid, out);
    release(l);
    return hr;
}
static u32 lock_server(Item *f, int on) {
    (void)f, (void)on;
    return 0;
}
#define NO unsupported
static const void *const factory_table[] = {query, add_ref, release, create, lock_server};
static const void *const locator_table[] = {query, add_ref, release, connect};
static const void *const services_table[] = {query, add_ref, release, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO,
                                             NO, NO, NO, NO, NO, services_instances, NO, services_query, NO, NO, NO,
                                             NO, NO};
static const void *const enum_table[] = {query, add_ref, release, enum_reset, enum_next, NO, enum_clone, enum_skip};
static const void *const object_table[] = {query, add_ref, release, NO, object_get, NO, NO, object_names,
                                           object_begin, object_next, object_end, NO, NO, NO, NO, NO, NO, NO, NO,
                                           NO, NO, NO, NO, NO, NO, NO, NO};
static const void *const *const tables[] = {factory_table, locator_table, services_table, enum_table, object_table};

int wxe_wbem_class(const void *id) { return same(id, &locator_class); }
u32 wxe_wbem_factory(const void *iid, void **out) {
    Item *f = make(FACTORY);
    if (!f) return 0x8007000eu;
    u32 hr = query(f, iid, out);
    release(f);
    return hr;
}
