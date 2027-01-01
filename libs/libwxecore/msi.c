// SPDX-License-Identifier: MIT
// Read-only WXE Installer inventory. Each API takes a bounded snapshot of
// the installed component index. A file's mere presence never registers it.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t Unit;
#ifdef _M_IX86
#define IMPORT __stdcall
#define API __stdcall
#else
#define IMPORT __declspec(dllimport)
#define API
#endif
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);
IMPORT uintptr_t CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned,
                             uintptr_t);
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int GetFileSizeEx(uintptr_t, uint64_t *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT int CloseHandle(uintptr_t);
IMPORT unsigned GetLastError(void);

// Process-local installer UI subscription. Inventory queries do not
// generate installer messages or enter the external callback.
typedef int (API *InstallHandlerA)(void *, unsigned, const char *);
typedef int (API *InstallHandlerW)(void *, unsigned, const Unit *);
typedef int (API *InstallRecordHandler)(void *, unsigned, unsigned);
static struct {
    unsigned char lock;
    InstallRecordHandler record;
    unsigned record_filter;
    void *record_context;
    InstallHandlerW handler;
    int ansi;
    unsigned filter;
    void *context;
} external_ui;

static InstallHandlerW set_external_ui(InstallHandlerW handler, unsigned filter, void *context, int ansi) {
    while (__atomic_test_and_set(&external_ui.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    InstallHandlerW previous = external_ui.handler;
    external_ui.handler = handler;
    external_ui.ansi = ansi;
    external_ui.filter = handler ? filter : 0;
    external_ui.context = handler ? context : NULL;
    __atomic_clear(&external_ui.lock, __ATOMIC_RELEASE);
    return previous;
}

InstallHandlerW API MsiSetExternalUIW(InstallHandlerW handler, unsigned filter, void *context) {
    return set_external_ui(handler, filter, context, 0);
}

InstallHandlerA API MsiSetExternalUIA(InstallHandlerA handler, unsigned filter, void *context) {
    return (InstallHandlerA)set_external_ui((InstallHandlerW)handler, filter, context, 1);
}

// A custom action cannot replace the installer's UI. Keep this marker
// local to its executing thread, including nested synchronous actions.
IMPORT unsigned FlsAlloc(void (API *)(void *));
IMPORT int FlsFree(unsigned);
IMPORT void *FlsGetValue(unsigned);
IMPORT int FlsSetValue(unsigned, void *);
static unsigned action_slot = UINT32_MAX;
// Whether this thread runs a DLL action of the session, which pins it.
static int inside_action(unsigned session) {
    unsigned slot = __atomic_load_n(&action_slot, __ATOMIC_ACQUIRE);
    return slot != UINT32_MAX && (uintptr_t)FlsGetValue(slot) == session;
}
static unsigned call_custom_action(unsigned (API *action)(unsigned), unsigned session, int ignore_result) {
    unsigned slot = __atomic_load_n(&action_slot, __ATOMIC_ACQUIRE);
    if (slot == UINT32_MAX) {
        unsigned fresh = FlsAlloc(NULL);
        if (fresh == UINT32_MAX)
            return 8;
        if (__atomic_compare_exchange_n(&action_slot, &slot, fresh, 0,
                                        __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            slot = fresh;
        else
            FlsFree(fresh);
    }
    void *previous = FlsGetValue(slot);
    if (!FlsSetValue(slot, (void *)(uintptr_t)session))
        return 8;
    unsigned result = action(session);
    FlsSetValue(slot, previous);
    return ignore_result ? 0 : result;
}

unsigned API MsiSetExternalUIRecord(InstallRecordHandler handler, unsigned filter, void *context,
                                    InstallRecordHandler *previous) {
    unsigned slot = __atomic_load_n(&action_slot, __ATOMIC_ACQUIRE);
    if (slot != UINT32_MAX && FlsGetValue(slot))
        return 120; // ERROR_CALL_NOT_IMPLEMENTED
    while (__atomic_test_and_set(&external_ui.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    InstallRecordHandler old = external_ui.record;
    external_ui.record = handler;
    external_ui.record_filter = handler ? filter : 0;
    external_ui.record_context = handler ? context : NULL;
    __atomic_clear(&external_ui.lock, __ATOMIC_RELEASE);
    if (previous)
        *previous = old;
    return 0;
}

enum {
    MISSING_FILE = 2,
    NO_MEMORY = 8,
    NOT_SUPPORTED = 50,
    INVALID = 87,
    MORE_DATA = 234,
    NO_MORE = 259,
    UNKNOWN_PRODUCT = 1605,
    UNKNOWN_COMPONENT = 1607,
    UNKNOWN_PROPERTY = 1608,
    BAD_CONFIG = 1610,
    INDEX_ABSENT = 1611,
    LIMIT = 1024 * 1024,
    STATE_BAD_CONFIG = -6,
    STATE_MORE = -3,
    STATE_INVALID = -2,
    STATE_UNKNOWN = -1,
    STATE_ABSENT = 2,
    STATE_LOCAL = 3
};
static const Unit path[] = L"C:\\Windows\\Installer\\wxe-components.tsv";

static const Unit patch_path[] = L"C:\\Windows\\Installer\\wxe-patches.tsv";

// The two inventories share the bounded UTF-16LE reader and store
// distinct records. Component rows are sorted by product code. The optional qualifier
// fields distinguish the published group from the component key GUID.
static const Unit assembly_path[] = L"C:\\Windows\\Installer\\wxe-assemblies.tsv";

struct Row {
    union { const Unit *product; const Unit *patch; const Unit *assembly; };
    union { const Unit *key; const Unit *local_package; };
    const Unit *component, *group, *qualifier, *data, *upgrade;
};
struct Index {
    Unit *text;
    struct Row *rows;
    unsigned count, borrowed;
};

static Unit upper(Unit c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static int compare(const Unit *a, const Unit *b) {
    while (*a && upper(*a) == upper(*b)) {
        a++;
        b++;
    }
    return (int)upper(*a) - (int)upper(*b);
}
static int guid(const Unit *s) {
    if (!s || *s != '{')
        return 0;
    for (unsigned i = 1; i < 37; i++) {
        Unit c = upper(s[i]);
        if (i == 9 || i == 14 || i == 19 || i == 24) {
            if (c != '-')
                return 0;
        } else if (!(c >= '0' && c <= '9') && !(c >= 'A' && c <= 'F'))
            return 0;
    }
    return s[37] == '}' && !s[38];
}
static int key_path(const Unit *s) {
    if (upper(s[0]) != 'C' || s[1] != ':' || s[2] != '\\')
        return 0;
    for (s += 3;;) {
        const Unit *part = s;
        while (*s && *s != '\\') {
            if (*s == '/' || *s == ':' || *s == '*' || *s == '?')
                return 0;
            s++;
        }
        if (s == part || s[-1] == '.' || s[-1] == ' ')
            return 0;
        if (!*s)
            return 1;
        s++;
    }
}
#ifdef _M_X64
#include "appv_msi.h"
#endif

static void release(struct Index *index) {
    if (index->borrowed) return;
    if (index->text)
        HeapFree(GetProcessHeap(), 0, index->text);
    if (index->rows)
        HeapFree(GetProcessHeap(), 0, index->rows);
}

static unsigned parse(struct Index *index, unsigned units, int kind) {
    Unit *text = index->text;
    if (!units || text[0] != 0xfeff)
        return BAD_CONFIG;
    if (units == 1)
        return 0;
    // Keep an extra unit for a missing final newline.
    if (text[units - 1] != '\n')
        text[units++] = '\n';
    unsigned rows = 0;
    for (unsigned i = 1; i < units; i++)
        if (text[i] == '\n')
            rows++;
    if (rows > 4096)
        return BAD_CONFIG;
    index->rows = HeapAlloc(GetProcessHeap(), 0, rows * sizeof(struct Row));
    if (!index->rows)
        return NO_MEMORY;

    Unit *field[7] = {text + 1};
    unsigned column = 0;
    for (unsigned i = 1; i < units; i++) {
        Unit c = text[i];
        if (c == '\r' && i + 1 < units && text[i + 1] == '\n') {
            text[i] = 0;
            continue;
        }
        if (c != '\t' && c != '\n') {
            if (c < 32)
                return BAD_CONFIG;
            continue;
        }
        text[i] = 0;
        if (c == '\t') {
            if (++column >= 7)
                return BAD_CONFIG;
            field[column] = text + i + 1;
            continue;
        }
        if (kind == 2) {
            // Assembly display name, application context, kind (0=CLR, 1=Win32), key file.
            if (column != 3 || !*field[0] || (*field[1] && !key_path(field[1])) ||
                (*field[2] != '0' && *field[2] != '1') || field[2][1] || !key_path(field[3]))
                return BAD_CONFIG;
            struct Row *row = &index->rows[index->count++];
            row->assembly = field[0];
            row->group = field[1];
            row->qualifier = field[2];
            row->key = field[3];
            column = 0;
            field[0] = text + i + 1;
            continue;
        }
        if (kind == 1) {
            if (column != 1 || !guid(field[0]) || !key_path(field[1]) ||
                (index->count && compare(index->rows[index->count - 1].patch, field[0]) >= 0))
                return BAD_CONFIG;
            struct Row *row = &index->rows[index->count++];
            row->patch = field[0];
            row->local_package = field[1];
            column = 0;
            field[0] = text + i + 1;
            continue;
        }
        if (column < 5 || !guid(field[0]) || !guid(field[1]) || !key_path(field[2]) ||
            (*field[3] ? (!guid(field[3]) || !*field[4]) : (*field[4] || *field[5])))
            return BAD_CONFIG;
        // An older six-column catalog contains no UpgradeCode. Never
        // infer a relationship from a component or qualifier group GUID.
        const Unit *upgrade = column == 6 ? field[6] : L"";
        if (*upgrade && !guid(upgrade))
            return BAD_CONFIG;
        if (index->count) {
            const struct Row *prev = &index->rows[index->count - 1];
            int order = compare(prev->product, field[0]);
            if (order > 0 || (!order && compare(prev->upgrade, upgrade)))
                return BAD_CONFIG;
        }
        struct Row *row = &index->rows[index->count++];
        row->product = field[0];
        row->component = field[1];
        row->key = field[2];
        row->group = field[3];
        row->qualifier = field[4];
        row->data = field[5];
        row->upgrade = upgrade;
        column = 0;
        field[0] = text + i + 1;
    }
    return 0;
}

static unsigned load_inventory(struct Index *index, int kind) {
    index->text = NULL;
    index->rows = NULL;
    index->count = 0;
    index->borrowed = 0;
    const Unit *inventory = kind == 2 ? assembly_path : kind == 1 ? patch_path : path;
    uintptr_t f = CreateFileW(inventory, 0x80000000u, 1, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX) {
        unsigned error = GetLastError();
        if (error == MISSING_FILE || error == 3) {
#ifdef _M_X64
            if (!kind) load_package_components(index);
#endif
            return 0;
        }
        return error ? error : BAD_CONFIG;
    }
    unsigned status = BAD_CONFIG;
    uint64_t size;
    if (!GetFileSizeEx(f, &size) || size > LIMIT || (size & 1))
        goto done;
    index->text = HeapAlloc(GetProcessHeap(), 0, (size_t)size + 2);
    if (!index->text) {
        status = NO_MEMORY;
        goto done;
    }
    unsigned pos = 0;
    while (pos < size) {
        unsigned got;
        if (!ReadFile(f, (uint8_t *)index->text + pos, (unsigned)size - pos, &got, NULL) || !got ||
            got > size - pos)
            goto done;
        pos += got;
    }
    status = parse(index, pos / 2, kind);
done:
    CloseHandle(f);
    if (status)
        release(index);
    return status;
}

static unsigned load(struct Index *index) {
    return load_inventory(index, 0);
}

// Counts are UTF-16 units. The input capacity includes the terminator,
// whereas both the probe and the final length exclude it.
static int copy(const Unit *s, Unit *out, unsigned *size) {
    if (!size)
        return 1;
    unsigned length = 0;
    while (s[length])
        length++;
    unsigned cap = out ? *size : 0;
    *size = length;
    if (!out)
        return 1;
    if (length >= cap)
        return 0;
    for (unsigned i = 0; i <= length; i++)
        out[i] = s[i];
    return 1;
}

unsigned API MsiGetPatchInfoW(const Unit *patch, const Unit *property, Unit *value, unsigned *size) {
    if (!guid(patch) || !property || (value && !size))
        return INVALID;
    if (compare(property, L"LocalPackage"))
        return UNKNOWN_PROPERTY;
    struct Index index;
    unsigned status = load_inventory(&index, 1);
    if (status)
        return status;
    status = UNKNOWN_PRODUCT;
    for (unsigned i = 0; i < index.count; i++) {
        const struct Row *row = &index.rows[i];
        if (!compare(row->patch, patch)) {
            status = copy(row->local_package, value, size) ? 0 : MORE_DATA;
            break;
        }
    }
    release(&index);
    return status;
}

unsigned API MsiEnumClientsW(const Unit *component, unsigned n, Unit *product) {
    if (!guid(component) || !product)
        return INVALID;
    struct Index index;
    unsigned status = load(&index);
    if (status)
        return status;
    status = UNKNOWN_COMPONENT;
    const Unit *previous = NULL;
    for (unsigned i = 0; i < index.count; i++) {
        const struct Row *row = &index.rows[i];
        if (compare(row->component, component) || (previous && !compare(row->product, previous)))
            continue;
        previous = row->product;
        status = NO_MORE;
        if (!n--) {
            for (unsigned j = 0; j < 39; j++)
                product[j] = upper(row->product[j]);
            status = 0;
            break;
        }
    }
    release(&index);
    return status;
}

// The WXE inventory only records installed clients.
unsigned API MsiGetProductCodeW(const Unit *component, Unit *product) {
    return MsiEnumClientsW(component, 0, product);
}

static unsigned enum_products(const Unit *upgrade, unsigned n, Unit *product) {
    if (!product)
        return INVALID;
    struct Index index;
    unsigned status = load(&index);
    if (status)
        return status;
    status = NO_MORE;
    for (unsigned i = 0; i < index.count; i++) {
        const Unit *code = index.rows[i].product;
        if (i && !compare(code, index.rows[i - 1].product))
            continue;
        if (upgrade && compare(upgrade, index.rows[i].upgrade))
            continue;
        if (!n--) {
            for (unsigned j = 0; j < 39; j++)
                product[j] = upper(code[j]);
            status = 0;
            break;
        }
    }
    release(&index);
    return status;
}

unsigned API MsiEnumProductsW(unsigned n, Unit *product) {
    return enum_products(NULL, n, product);
}

unsigned API MsiEnumRelatedProductsW(const Unit *upgrade, unsigned reserved, unsigned n,
                                     Unit *product) {
    if (reserved || !guid(upgrade))
        return INVALID;
    return enum_products(upgrade, n, product);
}

unsigned API MsiEnumComponentQualifiersW(const Unit *group, unsigned n, Unit *qualifier, unsigned *size,
                                     Unit *data, unsigned *data_size) {
    if (!guid(group) || !size || (data && !data_size))
        return INVALID;
    struct Index index;
    unsigned status = load(&index);
    if (status)
        return status;
    status = UNKNOWN_COMPONENT;
    for (unsigned i = 0; i < index.count; i++) {
        struct Row *row = &index.rows[i];
        if (compare(row->group, group))
            continue;
        status = NO_MORE;
        if (!n--) {
            int ok = copy(row->qualifier, qualifier, size);
            if (!copy(row->data, data, data_size))
                ok = 0;
            status = ok ? 0 : MORE_DATA;
            break;
        }
    }
    release(&index);
    return status;
}

#ifdef _M_X64
unsigned API MsiProvideQualifiedComponentExW(const Unit *, const Unit *, int, const Unit *, unsigned, unsigned, Unit *,
                                             unsigned *);
#include "msi_registry.h"
#endif

int API MsiGetComponentPathW(const Unit *product, const Unit *component, Unit *out, unsigned *size) {
    if (!guid(product) || !guid(component) || (out && !size))
        return STATE_INVALID;
    struct Index index;
    if (load(&index))
        return STATE_BAD_CONFIG;
    int state = STATE_UNKNOWN;
    for (unsigned i = 0; i < index.count; i++) {
        struct Row *row = &index.rows[i];
        if (compare(row->product, product) || compare(row->component, component))
            continue;
        state = GetFileAttributesW(row->key) == UINT32_MAX ? STATE_ABSENT : STATE_LOCAL;
        if (!copy(row->key, out, size))
            state = STATE_MORE;
        break;
    }
    release(&index);
#ifdef _M_X64
    if (state == STATE_UNKNOWN) {
        unsigned status = registered_path(product, component, 0, out, size);
        state = status == MORE_DATA ? STATE_MORE : status ? STATE_UNKNOWN
              : registered_path(product, component, 1, NULL, NULL) ? STATE_ABSENT : STATE_LOCAL;
    }
#endif
    return state;
}

unsigned API MsiProvideQualifiedComponentExW(const Unit *group, const Unit *qualifier, int mode,
                                         const Unit *product, unsigned reserved1,
                                         unsigned reserved2, Unit *out, unsigned *size) {
    if (!guid(group) || !qualifier || (product && !guid(product)) || reserved1 || reserved2 ||
        (out && !size))
        return INVALID;
    // Only query modes are supported. Provisioning and repair require an
    // installation engine and must never be reported as completed here.
    if (mode != -1 && mode != -2 && mode != -3)
        return NOT_SUPPORTED;
    struct Index index;
    unsigned status = load(&index);
    if (status)
        return status;
    status = UNKNOWN_COMPONENT;
    for (unsigned i = 0; i < index.count; i++) {
        struct Row *row = &index.rows[i];
        if (compare(row->group, group))
            continue;
        status = INDEX_ABSENT;
        if (compare(row->qualifier, qualifier) || (product && compare(row->product, product)))
            continue;
        if (mode == -1 && GetFileAttributesW(row->key) == UINT32_MAX)
            status = MISSING_FILE;
        else
            status = copy(row->key, out, size) ? 0 : MORE_DATA;
        break;
    }
    release(&index);
#ifdef _M_X64
    if (status == UNKNOWN_COMPONENT || status == INDEX_ABSENT) {
        unsigned other = registered_qualifier(group, qualifier, mode, product, out, size);
        if (other != UNKNOWN_COMPONENT && other != INDEX_ABSENT) status = other;
    }
#endif
    return status;
}

#ifdef _M_X64
static unsigned registered_assembly(const Unit *, const Unit *, int, Unit *, unsigned *, unsigned);
unsigned API MsiProvideAssemblyW(const Unit *name, const Unit *context, int mode, unsigned info,
                                 Unit *out, unsigned *size) {
    if (!name || !*name || info > 1 || mode < -4 || mode > 0x7ff || (out && !size))
        return INVALID;
    struct Index index;
    unsigned status = load_inventory(&index, 2);
    if (status)
        return status;
    status = mode < 0 ? MISSING_FILE : UNKNOWN_COMPONENT;
    for (unsigned i = 0; i < index.count; ++i) {
        const struct Row *row = &index.rows[i];
        if (compare(name, row->assembly) || compare(context ? context : L"", row->group) ||
            info != (unsigned)(*row->qualifier - '0'))
            continue;
        if (mode >= -1) {
            unsigned attr = GetFileAttributesW(row->key);
            if (attr == UINT32_MAX || (attr & 16)) {
                status = MISSING_FILE;
                continue;
            }
        }
        status = copy(row->key, out, size) ? 0 : MORE_DATA;
        break;
    }
    release(&index);
    if (!info && (status == MISSING_FILE || status == UNKNOWN_COMPONENT))
        return registered_assembly(name, context, mode, out, size, status);
    return status;
}

#endif
#include "msi_database.h"
#include "msi_session.h"
#include "msi_properties.h"
#include "msi_io.h"
#include "msi_host.h"
#include "msi_message.h"
#include "msi_log.h"
#include "msi_install.h"
#include "msi_products.h"
#include "msi_dll_version.h"
#include "msi_ansi.h"
#include "msi_condition.h"
#ifdef _M_IX86
#include "automation_reader.h"
#endif
#ifdef _M_X64
#include "msi_assembly.h"
#endif
#include "msi_action.h"
#include "msi_record.h"
#ifdef _M_IX86
#include "msi_legacy.h"
#endif
