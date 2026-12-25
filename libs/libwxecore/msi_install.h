// SPDX-License-Identifier: MIT
// The transaction worker accepts only package bytes or a validated product
// code. Never pass a path, an executable or a native command line to it.
#ifdef _M_IX86
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#define WxePipe(fds, flags) wxe_call(0x2a3, (uintptr_t)(fds), flags, 0, 0)
#define WxeMsiStart(in, out) wxe_call(0x303, in, out, 0, 0)
#else
IMPORT unsigned WxeMsiStart(unsigned, unsigned);
#endif
IMPORT void OutputDebugStringA(const char *);
// AppSearch and value publication stay in the caller's registry context.
// Use the ordinary Reg APIs so WOW64 views and user rights are enforced.
IMPORT long RegOpenKeyExW(uintptr_t, const Unit *, unsigned, unsigned, uintptr_t *);
IMPORT long RegQueryValueExW(uintptr_t, const Unit *, unsigned *, unsigned *, void *, unsigned *);
IMPORT long RegCloseKey(uintptr_t);
IMPORT long RegCreateKeyExW(uintptr_t, const Unit *, unsigned, Unit *, unsigned, unsigned,
                            void *, uintptr_t *, unsigned *);
IMPORT long RegSetValueExW(uintptr_t, const Unit *, unsigned, unsigned, const void *, unsigned);
IMPORT long RegDeleteValueW(uintptr_t, const Unit *);
enum { REG_KEY_ONLY = 0x20, REG_QUERY = 0x52564731, REG_PUBLISH, REG_REMOVE, LOCATE, MAX_REG_DATA = 8192 };

IMPORT unsigned ExpandEnvironmentStringsW(const Unit *,Unit *,unsigned);

// Only test a concrete local path. No directory enumeration or launching
// the executable whose parent AppSearch is looking up.
static int locate_path(unsigned fd, const Unit *path, int mode) {
    Unit expanded[480];
    unsigned reply[3] = {2, 1, 0};
    unsigned n = ExpandEnvironmentStringsW(path, expanded, 480);
    if (!n || n >= 480)
        return send_bytes(fd, (const Byte *)reply, sizeof reply);
    --n;
    if (n >= 3 && (expanded[0] == 'C' || expanded[0] == 'c') &&
        expanded[1] == ':' && expanded[2] == '\\') {
        while (n > 3 && expanded[n - 1] == '\\')
            expanded[--n] = 0;
        unsigned attr = GetFileAttributesW(expanded);
        if (attr != UINT32_MAX && !(attr & 0x400) && !!(attr & 16) != (mode != 0)) {
            if (mode == 1) {
                while (n > 3 && expanded[n - 1] != '\\')
                    --n;
            }
            if (mode != 2 && expanded[n - 1] != '\\')
                expanded[n++] = '\\';
            expanded[n] = 0;
            reply[0] = 0;
            reply[2] = 2 * (n + 1);
        }
    }
    return send_bytes(fd, (const Byte *)reply, sizeof reply) &&
           send_bytes(fd, (const Byte *)expanded, reply[2]);
}

// Several products may publish the same value, and one of them may have been
// there before. Count the further claims, so that only the last removal
// deletes the value. A later product replaces different content. The mark
// stays, so that the last owner can remove a value that it did not write.
enum { SHARED_KEEP, SHARED_DELETE, SHARED_FAILED };
#define SHARED_MIXED 0x80000000u
static int shared_value(uintptr_t root, unsigned view, const Unit *path, const Unit *name, int step,
                        int differs) {
    unsigned hash[2] = {0x811c9dc5, 0x1b873593};
    const Unit *parts[2] = {path, name};
    for (unsigned p = 0; p < 2; ++p)
        for (const Unit *s = parts[p];; ++s) {
            unsigned c = upper(*s);
            hash[0] = (hash[0] ^ c) * 0x01000193;
            hash[1] = (hash[1] + c) * 0x85ebca6b ^ hash[0] >> 7;
            if (!*s)
                break;
        }
    Unit id[17];
    for (unsigned i = 0; i < 16; ++i)
        id[i] = L"0123456789ABCDEF"[hash[i / 8] >> (28 - 4 * (i & 7)) & 15];
    id[16] = 0;
    static const Unit list[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\WxeSharedValues";
    uintptr_t key;
    unsigned type = 0, count = 0, size = sizeof count, access = 3 | view;
    if (step > 0 ? RegCreateKeyExW(root, list, 0, NULL, 0, access, NULL, &key, NULL)
                 : RegOpenKeyExW(root, list, 0, access, &key))
        return step > 0 || differs ? SHARED_FAILED : SHARED_DELETE;
    if (RegQueryValueExW(key, id, NULL, &type, &count, &size) || type != 4 || size != sizeof count)
        count = 0;
    int result = SHARED_KEEP;
    if (step > 0) {
        count = (count + 1) | (differs ? SHARED_MIXED : 0);
    } else if (count & ~SHARED_MIXED) {
        --count;
    } else {
        result = differs && !count ? SHARED_FAILED : SHARED_DELETE;
        if (!count) {
            RegCloseKey(key);
            return result;
        }
        count = 0;
    }
    if (count ? RegSetValueExW(key, id, 0, 4, &count, sizeof count) : RegDeleteValueW(key, id))
        result = SHARED_FAILED;
    RegCloseKey(key);
    return result;
}

#include "msi_list_value.h"

static int registry_request(unsigned read_fd, unsigned write_fd, unsigned op) {
    unsigned header[3];
    if (!read_bytes(read_fd, header, sizeof header))
        return 0;
    int key_only = op == REG_QUERY && (header[0] & REG_KEY_ONLY);
    if (key_only)
        header[0] &= ~REG_KEY_ONLY;
    if ((op == LOCATE ? (header[0] > 2) : (header[0] & ~0x13u)) ||
        (key_only && header[2]) ||
        !header[1] || header[1] >= 480 || header[2] >= 480)
        return 0;
    Unit path[480], name[480];
    if (!read_bytes(read_fd, path, header[1] * 2) ||
        !read_bytes(read_fd, name, header[2] * 2))
        return 0;
    path[header[1]] = 0;
    name[header[2]] = 0;
    if (op == LOCATE)
        return locate_path(write_fd, path, header[0]);
    uintptr_t root = 0x80000000u | (header[0] & 3);
    unsigned access = 1 | (header[0] & 16 ? 0x100 : 0x200);
    uintptr_t key;
    unsigned reply[3] = {0, 0, 0};
    Byte *data = allocate(2 * MAX_REG_DATA);
    if (!data)
        return 0;
    Byte *expected = data + MAX_REG_DATA;
    unsigned change[2] = {0, 0};
    int different = 0;
    if (op != REG_QUERY) {
        if (!read_bytes(read_fd, change, sizeof change) || 
            (change[0] > 4 && change[0] != 7 && change[0] != LIST_APPEND && change[0] != LIST_PREPEND) ||
            (!change[0] && (op != REG_PUBLISH || header[2] || change[1])) ||
            change[1] > MAX_REG_DATA || !read_bytes(read_fd, expected, change[1])) {
            discard(data);
            return 0;
        }
        key_only = change[0] == 0;
        if (!key_only)
            access |= 2;
    }
    if (op == REG_PUBLISH)
        reply[0] = RegCreateKeyExW(root, path, 0, NULL, 0, access, NULL, &key, NULL);
    else
        reply[0] = RegOpenKeyExW(root, path, 0, access, &key);
    // MSI "+" is a key creation marker. An existing key satisfies it
    // even if its default value is absent, unrelated or too large to read.
    if (!reply[0] && key_only) {
        RegCloseKey(key);
    } else if (!reply[0] && change[0] >= LIST_APPEND) {
        unsigned units = change[1] / 2;
        reply[0] = units && change[1] % 2 == 0
                       ? list_change(root, access & 0x300, key, path, name, (Unit *)data, MAX_REG_DATA / 2,
                                     (const Unit *)expected, units - 1, change[0] == LIST_PREPEND, op == REG_REMOVE)
                       : 87;
        RegCloseKey(key);
    } else if (!reply[0]) {
        reply[2] = MAX_REG_DATA;
        reply[0] = RegQueryValueExW(key, name, NULL, reply + 1, data, reply + 2);
        int matches = !reply[0] && reply[1] == change[0] && reply[2] == change[1];
        for (unsigned i = 0; matches && i < reply[2]; ++i)
            matches = data[i] == expected[i];
        // The worker gets different content back and restores it if the
        // operation fails. Refuse what it could not write again.
        int known = !reply[0] && ((reply[1] && reply[1] <= 4) || reply[1] == 7);
        different = op != REG_QUERY && known && !matches;
        unsigned view = access & 0x300;
        if (op == REG_PUBLISH) {
            if (reply[0] == 2) {
                reply[0] = RegSetValueExW(key, name, 0, change[0], expected, change[1]);
            } else if (!known || shared_value(root, view, path, name, 1, different) != SHARED_KEEP) {
                reply[0] = 183;
            } else if (different) {
                reply[0] = RegSetValueExW(key, name, 0, change[0], expected, change[1]);
                if (reply[0])
                    shared_value(root, view, path, name, -1, 0);
            }
        } else if (op == REG_REMOVE) {
            int shared = known ? shared_value(root, view, path, name, -1, different) : SHARED_FAILED;
            if (shared == SHARED_FAILED)
                reply[0] = 13;
            else if (shared == SHARED_DELETE)
                reply[0] = RegDeleteValueW(key, name);
        }
        RegCloseKey(key);
    }
    if (op != REG_QUERY && !different)
        reply[1] = reply[2] = 0;
    if (reply[0])
        reply[2] = 0;
    int ok = reply[2] <= MAX_REG_DATA && send_bytes(write_fd, (const Byte *)reply, sizeof reply) &&
             send_bytes(write_fd, data, reply[2]);
    discard(data);
    return ok;
}

#include "msi_readonly.h"
#include "msi_selfreg.h"
#include "msi_schedule.h"

// Operation 10 (8 plus client-side action support) sends package and property bytes
// but only on demand. A worker that cannot open its private scratch (or
// predates this protocol) can reject the header without a blocked writer.
enum { MSI_PULL = 0x52564737u, MSI_RANGE, MSI_SELFREG, MSI_READONLY, MSI_LOCATION, MSI_SIGNATURE, MSI_STOP, MSI_CONDITION, MSI_BLOCK = 65536 };
IMPORT unsigned GetFullPathNameW(const Unit *, unsigned, Unit *, Unit **);
#include "msi_signature.h"

// Cabinets and loose files next to the package belong to it. The worker
// accepts only a directory on drive C and reads it with the caller's rights.
static int location_request(unsigned out, const Unit *file) {
    Unit path[261];
    unsigned n = file ? GetFullPathNameW(file, 261, path, NULL) : 0;
    if (n > 260)
        n = 0;
    while (n && path[n - 1] != '\\')
        --n;
    return send_bytes(out, (const Byte *)&n, sizeof n) &&
           send_bytes(out, (const Byte *)path, n * 2);
}
static int send_package_block(unsigned out, uintptr_t file, Byte *buf, unsigned *remaining) {
    unsigned count = *remaining < MSI_BLOCK ? *remaining : MSI_BLOCK;
    if (!count)
        return 0;
    for (unsigned at = 0; at < count;) {
        unsigned n = 0;
        if (!ReadFile(file, buf + at, count - at, &n, NULL) || !n || n > count - at)
            return 0;
        at += n;
    }
    if (!send_bytes(out, buf, count))
        return 0;
    *remaining -= count;
    return 1;
}

// The action keeps the session alive. Serialize only the positional
// database read with other views, never pipe I/O or registry callbacks.
static int session_range(unsigned input, unsigned output, unsigned session,
                         unsigned revision, Byte *chunk) {
    unsigned range[2];
    if (!read_bytes(input, range, sizeof range))
        return 0;
    unsigned at = range[0], size = range[1];
    if (!size || size > MSI_BLOCK)
        return 0;
    lock_slots();
    struct Slot *slot = lookup(session, SESSION);
    if (!slot || !slot->action_running || slot->session->props->revision != revision ||
        at > slot->db->size || size > slot->db->size - at)
        return finish(0);
    const struct Database *db = slot->db;
    if (db->backed) {
        if (!SetFilePointerEx(db->file, at, NULL, 0))
            return finish(0);
        for (unsigned pos = 0; pos < size;) {
            unsigned n = 0;
            if (!ReadFile(db->file, chunk + pos, size - pos, &n, NULL) || !n || n > size - pos)
                return finish(0);
            pos += n;
        }
    } else {
        for (unsigned i = 0; i < size; ++i)
            chunk[i] = db->bytes[at + i];
    }
    finish(0);
    return send_bytes(output, chunk, size);
}

static unsigned worker_request(unsigned action, const Byte *data, unsigned size, Unit *local,
                               const Unit *properties, unsigned length, unsigned session,
                               unsigned revision, uintptr_t *file, const Unit *location) {
    int stream = action == 1 && !data;
    int ranges = action == 5 && size > 16 * LIMIT;
    if (stream && (size <= 16 * LIMIT || size > 1024u * LIMIT || !file || *file == UINTPTR_MAX))
        return INVALID;
    unsigned in[2], out[2], header[2] = {(stream ? 10u : ranges ? 9u : action) | (length << 16), size};
#ifdef _M_IX86
    if (action != 5 && (session || revision ||
        !((action == 3 && size == 38 && local && !properties && !length) ||
          (action == 2 && size == 38 && data && !local && length <= 8192 && (!length || properties)) ||
          (action == 1 && (stream || (data && size >= 512 && size <= 16 * LIMIT)) && !local &&
           length <= 8192 && (!length || properties)))))
        return NOT_SUPPORTED;
#endif
    if (WxePipe(in, 0x10))
        return 1601;
    if (WxePipe(out, 0x10)) {
        CloseHandle(in[0]);
        CloseHandle(in[1]);
        return 1601;
    }
    unsigned tid = WxeMsiStart(in[0], out[1]);
    CloseHandle(in[0]);
    CloseHandle(out[1]);
    unsigned remaining = stream ? size : 0;
    Byte *chunk = stream || ranges ? allocate(MSI_BLOCK) : NULL;
    int ok = tid && ((!stream && !ranges) || chunk) && send_bytes(in[1], (const Byte *)header, sizeof(header)) &&
             (stream || ((ranges || send_bytes(in[1], data, size)) &&
                         send_bytes(in[1], (const Byte *)properties, length * 2)));
    unsigned status = 1601;
    unsigned live = 0;
    struct ActionSource source = {data, size, stream ? file : NULL, NULL};
    while (ok) {
        if (!read_bytes(out[0], &status, sizeof status)) {
            ok = 0;
            break;
        }
        if (status == MSI_RANGE) {
            ok = ranges && session_range(out[0], in[1], session, revision, chunk);
            continue;
        }
        if (status == MSI_PULL) {
            ok = stream && send_package_block(in[1], *file, chunk, &remaining) &&
                 (remaining || send_bytes(in[1], (const Byte *)properties, length * 2));
            continue;
        }
        if (remaining) {
            if (!status || status >= REG_QUERY)
                ok = 0;
            break;
        }
        if (status == MSI_LOCATION) {
            ok = action == 1 && location && location_request(in[1], location);
            continue;
        }
        if (status == MSI_STOP) {
            ok = action == 2 && stop_request(out[0], in[1]);
            continue;
        }
        if (status == MSI_SIGNATURE) {
            ok = action == 1 && location && signature_request(out[0], in[1], location);
            continue;
        }
        if (status == MSI_READONLY) {
            ok = (action == 1 || action == 2) && readonly_request(out[0], in[1]);
            continue;
        }
        if (status == MSI_SELFREG) {
            // Rollback can request the opposite operation on either path.
            ok = (action == 1 || action == 2) && selfreg_request(out[0], in[1]);
            continue;
        }
        if (status == 0x52564736u) {
            ok = action == 1 && deferred_request(out[0], in[1], &source);
            continue;
        }
        if (status == MSI_CONDITION) {
            ok = action == 1 && condition_request(out[0], in[1], &source, &live);
            continue;
        }
        if (status == 0x52564735u) {
            ok = action == 1 && action_request(out[0], in[1], &source, &live);
            continue;
        }
#ifdef _M_IX86
        // Reopening a cached product (3) may run AppSearch just like a
        // session query (5). The common guard below rejects writes for both.
        if (action != 1 && action != 2 && action != 3 && action != 5 && status >= REG_QUERY && status <= LOCATE) {
            ok = 0;
            break;
        }
#endif
        if (status < REG_QUERY || status > LOCATE)
            break;
        if (status != REG_QUERY && status != LOCATE && action != 1 && action != 2) {
            ok = 0;
            break;
        }
        ok = registry_request(out[0], in[1], status);
    }
    discard(chunk);
    CloseHandle(in[1]);
    if (!ok) {
        // Requests have consecutive numbers from REG_QUERY on.
        char line[] = "[wxe-msi] the transaction ended at request 00\n";
        const unsigned request = status - REG_QUERY;
        if (request < 100) {
            line[43] = (char)('0' + request / 10);
            line[44] = (char)('0' + request % 10);
            OutputDebugStringA(line);
        }
        status = 1601;
    }
    if (status == 1639)
        OutputDebugStringA("[wxe-msi] worker rejected property list\n");
    if (!status && session) {
        unsigned units = 0;
        status = read_bytes(out[0], &units, sizeof units)
                     ? receive_changes(session, out[0], units, revision) : 1601;
    }
    if (!status && local) {
        Byte path[256];
        if (!read_bytes(out[0], path, sizeof path))
            status = 1601;
        if (!status) {
            for (unsigned i = 0; i < sizeof(path); ++i)
                local[i] = path[i];
            local[255] = 0;
        }
    }
    CloseHandle(out[0]);
    if (live)
        MsiCloseHandle(live);
    if (source.db) {
        lock_slots();
        release_db(source.db);
        finish(0);
    }
    return status;
}

static unsigned transact(unsigned action, const Byte *data, unsigned size, Unit *local,
                         const Unit *properties, uintptr_t *file, const Unit *location) {
    unsigned length = 0;
    while (properties && properties[length]) {
        if (length == 8192) {
            OutputDebugStringA("[wxe-msi] property list exceeds 8192 UTF-16 units\n");
            return 1639;
        }
        ++length;
    }
    int logged = action == 1 || action == 2;
    if (logged)
        log_operation(action == 2, location, NULL);
    unsigned status = worker_request(action, data, size, local, properties, length, 0, 0, file, location);
    if (logged)
        log_operation(action == 2, location, &status);
    return status;
}

// A read-only AppSearch request has no file transaction and is not
// allowed to publish or remove registry values.
static unsigned session_search(unsigned session) {
    struct PropertyBlock props = {0};
    unsigned result = snapshot_changes(session, &props);
    if (result)
        return result;
    const struct Database *db = slots[session % SLOTS].db;
    result = props.units > 8192 ? NOT_SUPPORTED :
        worker_request(5, db->bytes, db->size, NULL, props.text, props.units, session, props.revision, 0, NULL);
    discard(props.text);
    return result;
}

static unsigned install_product(const Unit *file, const Unit *properties) {
    uintptr_t f = CreateFileW(file, 0x80000000u, 1, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX)
        return 1619;
    uint64_t size;
    unsigned status = 1620;
    if (GetFileSizeEx(f, &size) && size >= 512 && size <= 1024u * LIMIT) {
        if (size > 16 * LIMIT) {
            status = transact(1, NULL, (unsigned)size, NULL, properties, &f, file);
            if (f != UINTPTR_MAX)
                CloseHandle(f);
            return status;
        }
        Byte *data = allocate((unsigned)size);
        if (!data)
            status = NO_MEMORY;
        unsigned got = 0;
        while (data && got < size) {
            unsigned n = 0;
            if (!ReadFile(f, data + got, (unsigned)size - got, &n, NULL) || !n || n > size - got)
                break;
            got += n;
        }
        if (got == size)
            status = transact(1, data, got, NULL, properties, 0, file);
        discard(data);
    }
    CloseHandle(f);
    return status;
}

unsigned API MsiSetInternalUI(unsigned, uintptr_t *);
#include "msi_interactive.h"

// CP_ACP may be multibyte. Bound the byte scan separately from the UTF-16
// limits and never install with a truncated path or property list.
static unsigned install_text(const char *text, unsigned limit, unsigned too_long, Unit **out) {
    unsigned n = 0;
    while (n <= 4 * limit && text[n])
        ++n;
    if (n > 4 * limit)
        return too_long;
    int units = MultiByteToWideChar(0, 0, text, n + 1, NULL, 0);
    if (units <= 0)
        return 1113;
    if ((unsigned)units > limit + 1)
        return too_long;
    Unit *wide = allocate(units * sizeof(Unit));
    if (!wide)
        return NO_MEMORY;
    if (MultiByteToWideChar(0, 0, text, n + 1, wide, units) != units || wide[units - 1]) {
        discard(wide);
        return 1113;
    }
    *out = wide;
    return 0;
}

#ifdef _M_IX86
unsigned API MsiInstallProductA(const char *file, const char *properties) {
    if (!file || !*file)
        return INVALID;
    Unit *path = NULL, *args = NULL;
    unsigned status = install_text(file, 32767, 1619, &path);
    if (!status && properties)
        status = install_text(properties, 8192, 1639, &args);
    if (!status)
        status = MsiInstallProductW(path, args);
    discard(args);
    discard(path);
    return status;
}
#endif

unsigned API MsiConfigureProductExW(const Unit *code, int level, int state,
                                    const Unit *properties) {
    if (!guid(code))
        return INVALID;
    if (level < 0 || level > 32767)
        return INVALID;
    if (state != STATE_ABSENT)
        return NOT_SUPPORTED;
    Byte guid_bytes[38];
    for (unsigned i = 0; i < 38; ++i)
        guid_bytes[i] = (Byte)code[i];
    return transact(2, guid_bytes, sizeof(guid_bytes), NULL, properties, 0, NULL);
}

// Process-global installation UI policy and parent window, protected as one
// pair so concurrent callers always receive a consistent previous setting.
static struct {
    Byte lock;
    unsigned level;
    uintptr_t owner;
} internal_ui = {0, 1, 0};
unsigned API MsiSetInternalUI(unsigned level, uintptr_t *owner) {
    if ((level & 15) > 5 || (level & ~0x3ffu))
        return 0;
    while (__atomic_test_and_set(&internal_ui.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    unsigned previous = internal_ui.level;
    if (level)
        internal_ui.level = level;
    if (owner) {
        uintptr_t old = internal_ui.owner;
        internal_ui.owner = *owner;
        *owner = old;
    }
    __atomic_clear(&internal_ui.lock, __ATOMIC_RELEASE);
    return previous;
}

int API MsiLocateComponentW(const Unit *component, Unit *out, unsigned *size) {
    if (!guid(component) || (out && !size))
        return STATE_INVALID;
    Unit product[39];
    unsigned status = MsiGetProductCodeW(component, product);
    if (status)
        return status == UNKNOWN_COMPONENT ? STATE_UNKNOWN : STATE_BAD_CONFIG;
    return MsiGetComponentPathW(product, component, out, size);
}

#ifdef _M_X64
// The transaction worker looks for a per-product receipt in each immediate
// child of Program Files (x86). Only skip it after a complete negative scan.
// A candidate still requires the worker's package and receipt validation.
static int missing_local_package(const Unit *product) {
    static const Unit root[] = L"C:\\Program Files (x86)\\";
    struct {
        unsigned attributes, created[2], accessed[2], written[2], high, low, reserved[2];
        Unit name[260], alternate[14];
    } item;
    uintptr_t search = FindFirstFileW(L"C:\\Program Files (x86)\\*", &item);
    if (search == UINTPTR_MAX) return 0;
    int missing = 0;
    Unit path[350];
    appv_copy(path, root, sizeof root);
    for (unsigned entries = 0; entries < 256; ++entries) {
        int dot = item.name[0] == '.' && (!item.name[1] ||
                  (item.name[1] == '.' && !item.name[2]));
        if ((item.attributes & 16) && !dot) {
            unsigned i = 0, pos = sizeof(root) / 2 - 1;
            for (; i < 260 && item.name[i]; ++i) {
                if (item.name[i] == '\\' || item.name[i] == '/') goto done;
                path[pos++] = item.name[i];
            }
            if (!i || pos + 46 > 260 || (item.attributes & 0x400)) break;
            appv_copy(path + pos, L"\\wxe-", sizeof(L"\\wxe-"));
            pos += 5;
            for (unsigned j = 1; j <= 36; ++j) {
                Unit c = product[j];
                path[pos++] = c >= 'A' && c <= 'F' ? c + 32 : c;
            }
            appv_copy(path + pos, L".msi", sizeof(L".msi"));
            if (GetFileAttributesW(path) != UINT32_MAX || GetLastError() != MISSING_FILE) break;
        }
        if (!FindNextFileW(search, &item)) {
            missing = GetLastError() == 18; // ERROR_NO_MORE_FILES
            break;
        }
    }
done:
    FindClose(search);
    return missing;
}
#endif

static unsigned local_package(const Unit *product, Unit *path) {
#ifdef _M_X64
    // Installers ask for hundreds of products that are not there.
    if (missing_local_package(product))
        return UNKNOWN_PRODUCT;
#endif
    Byte code[38];
    for (unsigned i = 0; i < 38; ++i)
        code[i] = (Byte)product[i];
    return worker_request(3, code, sizeof code, path, NULL, 0, 0, 0, 0, NULL);
}
// Resolve through the installer inventory, never an arbitrary source path.
// A cached MSI opens as an independent session and keeps its database alive.
unsigned API MsiOpenProductW(const Unit *product, unsigned *out) {
    if (!out) return INVALID;
    *out = 0;
    if (!guid(product)) return INVALID;
    Unit path[256];
    unsigned status = local_package(product, path);
    if (status) return status;
    unsigned session;
    status = MsiOpenPackageW(path, &session);
    if (status) return status;
    status = MsiSetPropertyW(session, L"Installed", L"1");
    if (status) MsiCloseHandle(session);
    else *out = session;
    return status;
}

unsigned API MsiOpenProductA(const char *product, unsigned *out) {
    if (!out) return INVALID;
    *out = 0;
    Unit code[39];
    if (!product || !MultiByteToWideChar(0, 0, product, -1, code, 39)) return INVALID;
    return MsiOpenProductW(code, out);
}

static int indexed_product(const Unit *product) {
    struct Index index;
    if (load(&index))
        return 0;
    int found = 0;
    for (unsigned i = 0; i < index.count; ++i)
        if (!compare(index.rows[i].product, product)) {
            found = 1;
            break;
        }
    release(&index);
    return found;
}

int API MsiQueryProductStateW(const Unit *product) {
    if (!guid(product))
        return STATE_INVALID;
    Unit package[256];
    return indexed_product(product) || !local_package(product, package) ? 5 : STATE_UNKNOWN;
}

// WXE never applies a patch, so a product has none that could be removed.
unsigned API MsiRemovePatchesW(const Unit *patches, const Unit *product, unsigned type,
                               const Unit *properties) {
    (void)properties;
    if (!patches || !*patches || !guid(product) || type != 2) // INSTALLTYPE_SINGLE_INSTANCE
        return INVALID;
    return MsiQueryProductStateW(product) == STATE_UNKNOWN ? UNKNOWN_PRODUCT : 1647; // ERROR_UNKNOWN_PATCH
}

int API MsiQueryProductStateA(const char *product) {
    Unit code[39];
    if (!product || !MultiByteToWideChar(0, 0, product, -1, code, 39))
        return STATE_INVALID;
    return MsiQueryProductStateW(code);
}

// Neither the package inventory nor the install worker registers personal
// user, organization or serial information. A known product with no such
// values is USERINFOSTATE_ABSENT, distinct from an unknown product.
int API MsiGetUserInfoW(const Unit *product, Unit *user, unsigned *user_size,
                        Unit *org, unsigned *org_size, Unit *serial, unsigned *serial_size) {
    if ((user && !user_size) || (org && !org_size) || (serial && !serial_size))
        return -2; // USERINFOSTATE_INVALIDARG
    int state = MsiQueryProductStateW(product);
    if (state == STATE_INVALID) return -2;
    if (state == STATE_UNKNOWN) return -1;
    if (user && *user_size) *user = 0;
    if (org && *org_size) *org = 0;
    if (serial && *serial_size) *serial = 0;
    if (user_size) *user_size = 0;
    if (org_size) *org_size = 0;
    if (serial_size) *serial_size = 0;
    return 0;
}

// Read only from a worker-validated product cache. A random MSI opened with
// MsiOpenDatabase does not make its product or features installed.
static unsigned property_row(const Unit *package, const Unit *key, Unit *out,
                             unsigned *size) {
    unsigned db = 0, view = 0, row = 0;
    unsigned status = MsiOpenDatabaseW(package, NULL, &db);
    if (!status)
        status = MsiDatabaseOpenViewW(
            db, L"SELECT * FROM `Property`", &view);
    if (!status)
        status = MsiViewExecute(view, 0);
    while (!status && !(status = MsiViewFetch(view, &row))) {
        Unit name[256];
        unsigned n = 256;
        status = MsiRecordGetStringW(row, 1, name, &n);
        if (!status && !compare(name, key)) {
            if (size)
                status = MsiRecordGetStringW(row, 2, out, size);
            MsiCloseHandle(row);
            break;
        }
        MsiCloseHandle(row);
    }
    MsiCloseHandle(view);
    MsiCloseHandle(db);
    return status == NO_MORE ? UNKNOWN_PROPERTY : status;
}

int API MsiQueryFeatureStateW(const Unit *product, const Unit *feature) {
    if (!guid(product) || !feature || !*feature)
        return STATE_INVALID;
    Byte code[38];
    for (unsigned i = 0; i < 38; ++i)
        code[i] = (Byte)product[i];
    unsigned status;
#ifdef _M_X64
    if (missing_local_package(product))
        status = UNKNOWN_PRODUCT;
    else
#endif
        status = transact(4, code, sizeof(code), NULL, feature, 0, NULL);
#ifdef _M_X64
    if (status == UNKNOWN_PRODUCT) {
        struct Index index;
        if (!load(&index)) {
            int state = index.borrowed ? package_feature_state(product, feature) : STATE_UNKNOWN;
            release(&index);
            return state;
        }
    }
#endif
    return status == 0 ? STATE_LOCAL : status == 1 ? 1 /* INSTALLSTATE_ADVERTISED */ :
           status == 1611 ? STATE_ABSENT : STATE_UNKNOWN;
}

// INSTALLMODE_NODETECTION is a state query. Never install or repair a
// feature in response to a use notification.
int API MsiUseFeatureExW(const Unit *product, const Unit *feature, unsigned mode, unsigned reserved) {
    if (mode != (unsigned)-2 || reserved) return STATE_INVALID;
    return MsiQueryFeatureStateW(product, feature);
}

// The WXE installer inventory records feature states, not usage counters.
// As for MsiUseFeatureExW, leave advertised features unmodified.
int API MsiUseFeatureW(const Unit *product, const Unit *feature) {
    return MsiQueryFeatureStateW(product, feature);
}

unsigned API MsiGetProductInfoW(const Unit *product, const Unit *property, Unit *out,
                                unsigned *size) {
    if (!guid(product) || !property || (out && !size))
        return INVALID;
    Unit package[256];
    unsigned status = local_package(product, package);
    if (status) {
        if (!indexed_product(product))
            return status;
        if (compare(property, L"State"))
            return UNKNOWN_PROPERTY;
    }
    if (!compare(property, L"State"))
        return copy(L"5", out, size) ? 0 : MORE_DATA;
    if (!compare(property, L"LocalPackage"))
        return copy(package, out, size) ? 0 : MORE_DATA;
    if (!compare(property, L"InstallLocation")) {
        unsigned n = 0;
        while (package[n])
            n++;
        while (n && package[n - 1] != '\\')
            n--;
        package[n] = 0;
        return copy(package, out, size) ? 0 : MORE_DATA;
    }
    if (!compare(property, L"InstalledProductName"))
        property = L"ProductName";
    else if (!compare(property, L"VersionString"))
        property = L"ProductVersion";
    else if (!compare(property, L"Publisher"))
        property = L"Manufacturer";
    else if (!compare(property, L"Language"))
        property = L"ProductLanguage";
    return property_row(package, property, out, size);
}

unsigned API MsiGetProductInfoA(const char *product, const char *property, char *out,
                                unsigned *size) {
    Unit code[39], key[256];
    if (!product || !property || (out && !size) ||
        !MultiByteToWideChar(0, 0, product, -1, code, 39) ||
        !MultiByteToWideChar(0, 0, property, -1, key, 256))
        return INVALID;
    unsigned units = 0;
    unsigned status = MsiGetProductInfoW(code, key, NULL, &units);
    if (status || !size)
        return status;
    if (units >= 0x7fffffff)
        return NO_MEMORY;
    ++units;
    Unit *value = allocate(units * sizeof(Unit));
    if (!value)
        return NO_MEMORY;
    status = MsiGetProductInfoW(code, key, value, &units);
    if (!status)
        status = copy_property_a(value, units, out, size);
    discard(value);
    return status;
}
