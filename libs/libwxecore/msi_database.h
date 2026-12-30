// SPDX-License-Identifier: MIT
// Read-only PE MSI queries. MSI streams use the CFB sector and mini-sector
// chains, encoded table names and column-major records. No SQL writes.
IMPORT int WideCharToMultiByte(unsigned, unsigned, const Unit *, int, char *, int,
                               const char *, int *);
IMPORT int MultiByteToWideChar(unsigned, unsigned, const char *, int, Unit *, int);
typedef unsigned char Byte;
struct Stream {
    Byte *p;
    unsigned n;
};
struct Database {
    struct Stream dir, mini, minifat, pool, data, tables, columns;
    Byte *bytes, *fat;
    uintptr_t file;
    int backed;
    unsigned *offsets;
    unsigned size, sector, sectors, codepage, refs;
    Unit *path; // absolute, of a database that the program opened itself
};
static unsigned u16(const Byte *p) { return p[0] | p[1] << 8; }
static unsigned u32(const Byte *p) { return u16(p) | u16(p + 2) << 16; }
static void *allocate(unsigned size) { return HeapAlloc(GetProcessHeap(), 8, size); }
static void discard(void *p) {
    if (p)
        HeapFree(GetProcessHeap(), 0, p);
}

static void release_db(struct Database *db) {
    if (--db->refs)
        return;
    discard(db->dir.p);
    discard(db->mini.p);
    discard(db->minifat.p);
    discard(db->pool.p);
    discard(db->data.p);
    discard(db->tables.p);
    discard(db->columns.p);
    discard(db->offsets);
    discard(db->path);
    if (db->backed)
        CloseHandle(db->file);
    discard(db->fat);
    discard(db->bytes);
    discard(db);
}

// Retain only the header, FAT and requested streams for large read-only
// packages. The slot lock serializes queries after the handle is published.
IMPORT int SetFilePointerEx(uintptr_t, int64_t, int64_t *, unsigned);
static int read_sector(struct Database *db, unsigned id, Byte *dst, unsigned len) {
    if (id >= db->size / db->sector - 1 || len > db->sector)
        return 0;
    unsigned offset = (id + 1) * db->sector;
    if (!db->backed) {
        for (unsigned i = 0; i < len; ++i)
            dst[i] = db->bytes[offset + i];
        return 1;
    }
    if (!SetFilePointerEx(db->file, offset, NULL, 0))
        return 0;
    while (len) {
        unsigned n = 0;
        if (!ReadFile(db->file, dst, len, &n, NULL) || !n || n > len)
            return 0;
        dst += n;
        len -= n;
    }
    return 1;
}

static int load_fat(struct Database *db) {
    const Byte *header = db->bytes;
    unsigned count = u32(header + 44), pages = u32(header + 72);
    unsigned step = db->sector, sectors = db->size / step - 1, slots = step / 4 - 1;
    if (count > 8 * LIMIT / step)
        return 0;
    // Sectors that the FAT does not describe belong to no stream. Some
    // packages have such a tail.
    if (sectors > count * (step / 4))
        sectors = count * (step / 4);
    db->sectors = sectors;
    if (!sectors ||
        pages != (count <= 109 ? 0 : (count - 109 + slots - 1) / slots) ||
        count + pages > sectors)
        return 0;
    db->fat = allocate(count * step);
    Byte *page = allocate(step), *seen = allocate(sectors);
    int ok = 0;
    if (!db->fat || !page || !seen)
        goto done;
    unsigned next = u32(header + 68), used = 0;
    for (unsigned k = 0; k <= pages; ++k) {
        const Byte *ids = header + 76;
        if (k) {
            if (next >= sectors || seen[next] || !read_sector(db, next, page, step))
                goto done;
            seen[next] = 4;
            next = u32(page + step - 4);
            ids = page;
        }
        for (unsigned j = 0; j < (k ? slots : 109) && used < count; ++j) {
            unsigned id = u32(ids + 4 * j);
            if (id >= sectors || seen[id] || !read_sector(db, id, db->fat + used * step, step))
                goto done;
            seen[id] = 3;
            ++used;
        }
    }
    if (used != count || (pages && next < 0xfffffffeu))
        goto done;
    for (unsigned i = 0; i < sectors; ++i)
        if (seen[i] && u32(db->fat + 4 * i) != 0u - seen[i])
            goto done;
    ok = 1;
done:
    discard(page);
    discard(seen);
    return ok;
}

// For the directory of a version 3 file the length is unknown until ENDOFCHAIN.
// Cap this chain at 1 MiB. All other streams must match their declared size.
static int chain(struct Database *db, struct Stream *out, unsigned id, unsigned size, int mini,
                 int directory) {
    const unsigned step = mini ? 64 : db->sector;
    if ((size > db->size && !directory) || size > 32 * LIMIT)
        return 0;
    out->p = allocate(size ? size : 1);
    if (!out->p)
        return 0;
    while (id != 0xfffffffeu) {
        if (out->n >= size)
            return 0;
        unsigned n = size - out->n;
        if (n > step)
            n = step;
        if (mini) {
            if (id >= db->mini.n / 64 || id >= db->minifat.n / 4)
                return 0;
            for (unsigned i = 0; i < n; ++i)
                out->p[out->n + i] = db->mini.p[id * 64 + i];
            id = u32(db->minifat.p + id * 4);
        } else {
            if (id >= db->sectors || !read_sector(db, id, out->p + out->n, n))
                return 0;
            id = u32(db->fat + id * 4);
        }
        out->n += n;
    }
    return out->n == size || directory;
}

static int stream_name(const Byte *entry, const Unit *name, int table) {
    static const char digits[] = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
    unsigned len = u16(entry + 64);
    if (len < 4 || len > 64 || len % 2 || u16(entry + len - 2) || (u16(entry) == 0x4840) != table)
        return 0;
    for (unsigned i = table ? 2 : 0; i < len - 2; i += 2) {
        unsigned c = u16(entry + i);
        if (c >= 0x3800 && c < 0x4840) {
            if (*name++ != digits[c & 63])
                return 0;
            if (c < 0x4800 && *name++ != digits[(c - 0x3800) >> 6])
                return 0;
        } else if (!c || *name++ != c)
            return 0;
    }
    return !*name;
}

static int find_stream(struct Database *db, const Unit *name, struct Stream *out, int table) {
    for (unsigned off = 128; off < db->dir.n; off += 128) {
        const Byte *e = db->dir.p + off;
        if (e[66] != 2 || !stream_name(e, name, table))
            continue;
        unsigned n = u32(e + 120);
        return !u32(e + 124) && (!n || chain(db, out, u32(e + 116), n, n < 4096, 0));
    }
    return 0;
}

static int stream(struct Database *db, const Unit *name, struct Stream *out) {
    return find_stream(db, name, out, 1);
}

static int decode_storage(struct Database *db, unsigned clsid) {
    const Byte *p = db->bytes;
    if (db->size < 512 || u32(p) != 0xe011cfd0 || u32(p + 4) != 0xe11ab1a1 ||
        u16(p + 28) != 0xfffe || u16(p + 32) != 6 || u32(p + 56) != 4096)
        return 0;
    if (u16(p + 26) == 3 && u16(p + 30) == 9)
        db->sector = 512;
    else if (u16(p + 26) == 4 && u16(p + 30) == 12)
        db->sector = 4096;
    else
        return 0;
    if (db->size % db->sector || u32(p + 64) > db->size / db->sector ||
        !load_fat(db) || !chain(db, &db->dir, u32(p + 48), LIMIT, 0, 1) || !db->dir.n ||
        (db->sector == 4096 && u32(p + 40) != db->dir.n / db->sector))
        return 0;
    const Byte *root = db->dir.p;
    if (root[66] != 5 || u32(root + 80) != clsid || u32(root + 84) || u32(root + 88) != 0xc0 ||
        u32(root + 92) != 0x46000000 || u32(root + 124) ||
        !chain(db, &db->mini, u32(root + 116), u32(root + 120), 0, 0) ||
        !chain(db, &db->minifat, u32(p + 60), u32(p + 64) * db->sector, 0, 0))
        return 0;
    return 1;
}

static int decode_db(struct Database *db) {
    if (!decode_storage(db, 0xc1084) || !stream(db, L"_StringPool", &db->pool) ||
        !stream(db, L"_StringData", &db->data) || !stream(db, L"_Tables", &db->tables) ||
        !stream(db, L"_Columns", &db->columns) || db->tables.n % 2 || db->columns.n % 8 ||
        db->pool.n < 4 || db->pool.n % 4 || db->pool.n > 65536 * 4 || u16(db->pool.p + 2))
        return 0;
    db->offsets = allocate(db->pool.n + 4);
    if (!db->offsets)
        return 0;
    db->codepage = u16(db->pool.p);
    unsigned total = 0, count = 1;
    for (unsigned i = 1; i < db->pool.n / 4; ++i) {
        unsigned n = u16(db->pool.p + 4 * i);
        // A text of 64 KiB and more has its length in a second entry, which
        // does not count as a text of its own.
        if (!n && u16(db->pool.p + 4 * i + 2)) {
            if (++i == db->pool.n / 4)
                return 0;
            n = u32(db->pool.p + 4 * i);
        }
        if (n > db->data.n - total)
            return 0;
        db->offsets[++count] = total += n;
    }
    // From here on the pool only stands for the number of its texts.
    db->pool.n = 4 * count;
    return total == db->data.n;
}

static int matches(struct Database *db, unsigned id, const Unit *name) {
    if (!id || id >= db->pool.n / 4)
        return 0;
    for (unsigned i = db->offsets[id]; i < db->offsets[id + 1]; ++i)
        if (!*name || *name++ != db->data.p[i])
            return 0;
    return !*name;
}
static unsigned table_id(struct Database *db, const Unit *name) {
    for (unsigned off = 0; off < db->tables.n; off += 2) {
        unsigned id = u16(db->tables.p + off);
        if (matches(db, id, name))
            return id;
    }
    return 0;
}

enum {
    BAD_HANDLE = 6,
    BAD_QUERY = 1615,
    OPEN_FAILED = 1620,
    MAX_FIELDS = 32,
    DATABASE = 1,
    VIEW,
    RECORD,
    SESSION,
    SLOTS = 512
};
struct Override;
struct Column {
    unsigned name, offset, width, text, binary, primary;
};
struct View {
    unsigned refs, rows, fields, position, executed, table_id, physical;
    Unit *literal;
    unsigned *order;
    unsigned filter, bound; // one-based physical column and string pool ID
    // A temporary _Property view owns the rows from its last execution.
    unsigned live;
    struct Override *properties, *next_property;
    struct Stream data;
    struct Column columns[MAX_FIELDS];
    unsigned projection[MAX_FIELDS];
};
// Fetched rows retain their immutable view. Only allocate an override
// array on the first write, and keep it local to this record handle.
struct Slot;
struct RecordField {
    Unit *text;
    int number;
    unsigned changed;
};
struct Session;
static void release_session(struct Session *session);
static void free_overrides(struct Override *head);
static struct Session *share_properties(struct Session *session);
static int prepare_properties(struct View *, const Unit *query);
static unsigned execute_properties(struct Slot *, const Unit *filter);
static unsigned fetch_property(struct Slot *, unsigned *out);
struct Cursor {
    struct Cursor *next;
    struct Stream data;
    unsigned field, pos;
};
#ifdef _M_IX86
IMPORT unsigned GetCurrentThreadId(void);
#endif
struct Slot {
#ifdef _M_IX86
    unsigned owner;
#endif
    struct Cursor *streams;
    struct Session *session;
    struct RecordField *fields;
    unsigned count;
    unsigned generation, kind, row, action_running;
    struct Database *db;
    struct View *view;
};
static struct Slot slots[SLOTS];
static Byte db_lock;
static void lock_slots(void) {
    while (__atomic_test_and_set(&db_lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
}
static unsigned finish(unsigned status) {
    __atomic_clear(&db_lock, __ATOMIC_RELEASE);
    return status;
}
static struct Slot *lookup(unsigned h, unsigned kind) {
    struct Slot *s = &slots[h % SLOTS];
    return s->kind == kind && s->generation == h / SLOTS ? s : NULL;
}
static unsigned add_slot(unsigned kind, struct Database *db, struct View *v, unsigned row) {
    for (unsigned i = 0; i < SLOTS; i++) {
        struct Slot *s = &slots[i];
        if (s->kind)
            continue;
        if (++s->generation > UINT32_MAX / SLOTS)
            s->generation = 1;
#ifdef _M_IX86
        s->owner = GetCurrentThreadId();
#endif
        s->kind = kind;
        s->db = db;
        s->view = v;
        s->row = row;
        s->count = kind == RECORD && v ? v->fields : 0;
        if (db)
            ++db->refs;
        if (v)
            ++v->refs;
        return s->generation * SLOTS + i;
    }
    return 0;
}
static void free_view(struct View *v) {
    free_overrides(v->properties);
    discard(v->order);
    discard(v->literal);
    discard(v->data.p);
    discard(v);
}

static void clear_fields(struct Slot *s) {
    while (s->streams) {
        struct Cursor *cursor = s->streams;
        s->streams = cursor->next;
        discard(cursor->data.p);
        discard(cursor);
    }
    if (s->fields) {
        for (unsigned i = 0; i <= s->count; ++i)
            discard(s->fields[i].text);
        discard(s->fields);
        s->fields = NULL;
    }
}

unsigned API MsiCloseHandle(unsigned h) {
    if (!h)
        return 0;
    lock_slots();
    struct Slot *s = &slots[h % SLOTS];
    if (!s->kind || h / SLOTS != s->generation)
        return finish(BAD_HANDLE);
    if (s->action_running)
        return finish(170); // ERROR_BUSY
    struct Session *session = s->session;
    s->session = NULL;
    clear_fields(s);
    if (s->view && !--s->view->refs)
        free_view(s->view);
    if (s->db)
        release_db(s->db);
    s->kind = 0;
    finish(0);
    // Library detach callbacks may re-enter MSI.
    release_session(session);
    return 0;
}

#ifdef _M_IX86
unsigned API MsiCloseAllHandles(void) {
    // Snapshot generations under the lock. A detach callback can create a
    // new handle or close another one, and must never run under db_lock.
    unsigned handles[SLOTS], count = 0;
    unsigned owner = GetCurrentThreadId();
    lock_slots();
    for (unsigned i = 0; i < SLOTS; ++i) {
        const struct Slot *s = &slots[i];
        if (s->kind && s->owner == owner)
            handles[count++] = s->generation * SLOTS + i;
    }
    finish(0);
    for (unsigned i = 0; i < count; ++i)
        MsiCloseHandle(handles[i]);
    return count;
}
#endif

IMPORT unsigned GetFullPathNameW(const Unit *, unsigned, Unit *, Unit **);
// Later changes of the working directory must not redirect a source.
static Unit *absolute_path(const Unit *file) {
    enum { LONGEST = 32768 };
    Unit *path = allocate(LONGEST * sizeof(Unit));
    unsigned n = path ? GetFullPathNameW(file, LONGEST, path, NULL) : 0;
    if (n && n < LONGEST)
        return path;
    discard(path);
    return NULL;
}

static unsigned load_storage(const Unit *file, struct Database **out) {
    uintptr_t f = CreateFileW(file, 0x80000000u, 1, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX)
        return 1619;
    struct Database *db = allocate(sizeof(*db));
    if (!db) {
        CloseHandle(f);
        return NO_MEMORY;
    }
    db->refs = 1;
    uint64_t size;
    unsigned got = 0;
    unsigned result = OPEN_FAILED;
    if (GetFileSizeEx(f, &size) && size >= 512 && size <= 1024u * LIMIT) {
        db->size = (unsigned)size;
        unsigned retained = size > 32 * LIMIT ? 512 : db->size;
        db->bytes = allocate(retained);
        if (!db->bytes)
            result = NO_MEMORY;
        while (db->bytes && got < retained) {
            unsigned n = 0;
            if (!ReadFile(f, db->bytes + got, retained - got, &n, NULL) || !n || n > retained - got)
                break;
            got += n;
        }
        if (got == retained) {
            if (retained < db->size) {
                db->backed = 1;
                db->file = f;
            }
            db->path = absolute_path(file);
            result = db->path ? 0 : NO_MEMORY;
        }
    }
    if (!db->backed)
        CloseHandle(f);
    if (result)
        release_db(db);
    else
        *out = db;
    return result;
}

unsigned API MsiOpenDatabaseW(const Unit *file, const Unit *mode, unsigned *out) {
    if (!out || !file || !*file)
        return INVALID;
    *out = 0;
    if (mode)
        return NOT_SUPPORTED;
    struct Database *db = NULL;
    unsigned result = load_storage(file, &db);
    if (result)
        return result;
    if (!decode_db(db)) {
        release_db(db);
        return OPEN_FAILED;
    }
    lock_slots();
    *out = add_slot(DATABASE, db, NULL, 0);
    release_db(db);
    return finish(*out ? 0 : NO_MEMORY);
}

// An MSP is a different storage class from an MSI. Refuse to mutate an
// installation unless the engine can actually execute the patch transforms.
unsigned API MsiApplyPatchW(const Unit *patch, const Unit *package, unsigned type,
                            const Unit *properties) {
    (void)properties;
    if (!patch || !*patch || type > 2 || (type && (!package || !*package)))
        return INVALID;
    struct Database *db = NULL;
    unsigned status = load_storage(patch, &db);
    if (status)
        return status == 1619 ? 1635 : status == OPEN_FAILED ? 1636 : status;
    status = decode_storage(db, 0xc1086) ? 1637 : 1636;
    release_db(db);
    return status;
}

int API MsiDatabaseIsTablePersistentW(unsigned h, const Unit *name) {
    lock_slots();
    struct Slot *s = lookup(h, DATABASE);
    if (!s || !name)
        return finish(3);
    return finish(table_id(s->db, name) ? 1 : 2);
}

static void spaces(const Unit **q) {
    while (**q == ' ' || **q == '\t' || **q == '\r' || **q == '\n')
        ++*q;
}
static int keyword(const Unit **q, const char *word) {
    spaces(q);
    while (*word) {
        if (upper(**q) != *word++)
            return 0;
        ++*q;
    }
    return **q == ' ' || **q == '\t' || **q == '\r' || **q == '\n';
}
static int identifier(const Unit **q, Unit *out) {
    spaces(q);
    int quoted = **q == '`';
    if (quoted)
        ++*q;
    unsigned n = 0;
    for (;;) {
        Unit c = **q;
        if (quoted ? !c || c == '`'
                   : !(c == '_' || (c >= '0' && c <= '9') || (upper(c) >= 'A' && upper(c) <= 'Z')))
            break;
        if (n == 63)
            return 0;
        out[n++] = c;
        ++*q;
    }
    out[n] = 0;
    if (quoted && *(*q)++ != '`')
        return 0;
    spaces(q);
    return n != 0;
}

// _Columns supplies the schema, including the biased integer fields.
static int open_table(struct Database *db, struct View *v, const Unit *table) {
    unsigned id = table_id(db, table);
    if (!id)
        return 0;
    unsigned n = db->columns.n / 8, total = 0, width = 0;
    for (unsigned i = 0; i < n; ++i) {
        const Byte *row = db->columns.p + i * 2;
        if (u16(row) != id)
            continue;
        unsigned col = u16(row + n * 2) ^ 0x8000;
        if (!col || col > MAX_FIELDS || v->columns[col - 1].width)
            return 0;
        struct Column *c = &v->columns[col - 1];
        c->name = u16(row + n * 4);
        unsigned type = u16(row + n * 6) ^ 0x8000;
        c->text = type & 0x800;
        c->binary = (type & ~0x1000u) == 0x900;
        c->primary = type & 0x2000;
        c->width = c->text ? 2 : type & 255;
        if (c->width != 2 && c->width != 4)
            return 0;
        width += c->width;
        ++total;
    }
    if (!total || !stream(db, table, &v->data) || v->data.n % width)
        return 0;
    v->rows = v->data.n / width;
    v->fields = total;
    v->table_id = id;
    v->physical = total;
    unsigned off = 0;
    for (unsigned i = 0; i < total; ++i) {
        if (!v->columns[i].width)
            return 0;
        v->columns[i].offset = off;
        off += v->columns[i].width * v->rows;
        v->projection[i] = i;
    }
    return 1;
}

struct JoinField {
    unsigned side, index;
};

// Resolve a column, with or without its table. A name that both tables have
// is rejected rather than silently selecting the wrong one.
static int join_field(struct Database *db, const Unit **q, Unit tables[2][64],
                      struct View inputs[2], struct JoinField *out) {
    Unit name[64];
    unsigned first = 0, last = 1, found = 0;
    if (!identifier(q, name))
        return 0;
    if (**q == '.') {
        first = last = compare(name, tables[0]) ? 1 : 0;
        if (first && compare(name, tables[1]))
            return 0;
        ++*q;
        if (!identifier(q, name))
            return 0;
    }
    for (unsigned side = first; side <= last; ++side)
        for (unsigned i = 0; i < inputs[side].fields; ++i)
            if (matches(db, inputs[side].columns[i].name, name)) {
                *out = (struct JoinField){side, i};
                ++found;
            }
    return found == 1;
}

// A condition or an order may refer to a column that the caller did not
// project. It then follows the others. Returns the count of fields at failure.
static unsigned join_column(struct JoinField *columns, unsigned *count, struct JoinField field) {
    unsigned i = 0;
    while (i < *count && (columns[i].side != field.side || columns[i].index != field.index))
        ++i;
    if (i == *count && *count < MAX_FIELDS)
        columns[(*count)++] = field;
    return i;
}

static unsigned key_at(struct View *v, unsigned index, unsigned row) {
    const struct Column *col = &v->columns[index];
    const Byte *p = v->data.p + col->offset + row * col->width;
    return col->width == 2 ? u16(p) : u32(p);
}

enum { MAX_ORDER = 8 };

static int follows(struct View *v, const unsigned *cols, unsigned count, unsigned a, unsigned b) {
    for (unsigned i = 0; i < count; ++i) {
        const unsigned x = key_at(v, cols[i], a), y = key_at(v, cols[i], b);
        if (x != y)
            return x > y;
    }
    return 0;
}

// MSI stores signed integers biased by their sign bit, with zero
// reserved for NULL. Unsigned comparison thus sorts NULL first, then
// negative and positive sequence numbers. Texts sort by their number in the
// string pool, not by the alphabet. Keep physical record IDs intact.
static int order_rows(struct View *v, const unsigned *cols, unsigned count) {
    if (v->rows > LIMIT)
        return 0;
    if (v->rows < 2)
        return 1;
    unsigned *rows = allocate(v->rows * sizeof(unsigned));
    unsigned *tmp = allocate(v->rows * sizeof(unsigned));
    if (!rows || !tmp) {
        discard(rows);
        discard(tmp);
        return 0;
    }
    for (unsigned i = 0; i < v->rows; ++i)
        rows[i] = i;
    for (unsigned span = 1; span < v->rows; span *= 2) {
        for (unsigned start = 0; start < v->rows; start += span * 2) {
            unsigned mid = start + span, end = mid + span;
            if (mid > v->rows) mid = v->rows;
            if (end > v->rows) end = v->rows;
            unsigned a = start, b = mid;
            for (unsigned i = start; i < end; ++i) {
                int left = b == end || (a < mid && !follows(v, cols, count, rows[a], rows[b]));
                tmp[i] = left ? rows[a++] : rows[b++];
            }
        }
        unsigned *swap = rows;
        rows = tmp;
        tmp = swap;
    }
    discard(tmp);
    v->order = rows;
    return 1;
}

static int order_table(struct Database *db, struct View *v, const Unit *table, const Unit *q) {
    unsigned cols[MAX_ORDER], count = 0;
    if (!keyword(&q, "ORDER") || !keyword(&q, "BY"))
        return 0;
    do {
        Unit name[64];
        if (count)
            ++q;
        if (count == MAX_ORDER || !identifier(&q, name))
            return 0;
        if (*q == '.') {
            ++q;
            if (compare(name, table) || !identifier(&q, name))
                return 0;
        }
        unsigned col = 0;
        while (col < v->physical && !matches(db, v->columns[col].name, name))
            ++col;
        if (col == v->physical || v->columns[col].binary)
            return 0;
        cols[count++] = col;
    } while (*q == ',');
    return !*q && order_rows(v, cols, count);
}

// Materialize the projection in the same column-major layout as a native
// MSI stream. Limit both the comparison work and the result size in case
// the query has many duplicate keys. Equal string IDs share the same pool.
static int join_rows(struct Database *db, struct View *out, struct View input[2],
                     struct JoinField *columns, const unsigned key[2]) {
    const struct Column *left = &input[0].columns[key[0]], *right = &input[1].columns[key[1]];
    if (left->width != right->width || left->text != right->text ||
        (input[0].rows && input[1].rows > 4 * LIMIT / input[0].rows))
        return 0;
    unsigned width = 0;
    for (unsigned i = 0; i < out->fields; ++i) {
        out->columns[i] = input[columns[i].side].columns[columns[i].index];
        width += out->columns[i].width;
        out->projection[i] = i;
    }
    for (unsigned pass = 0; pass < 2; ++pass) {
        unsigned matched = 0;
        for (unsigned a = 0; a < input[0].rows; ++a) {
            unsigned x = key_at(&input[0], key[0], a);
            if (!x)
                continue;
            if (left->text && x >= db->pool.n / 4)
                return 0;
            for (unsigned b = 0; b < input[1].rows; ++b) {
                unsigned y = key_at(&input[1], key[1], b);
                if (right->text && y >= db->pool.n / 4)
                    return 0;
                if (x != y)
                    continue;
                if (pass) {
                    for (unsigned i = 0; i < out->fields; ++i) {
                        struct View *v = &input[columns[i].side];
                        struct Column *c = &v->columns[columns[i].index];
                        unsigned row = columns[i].side ? b : a;
                        const Byte *src = v->data.p + c->offset + row * c->width;
                        Byte *dst = out->data.p + out->columns[i].offset + matched * c->width;
                        for (unsigned j = 0; j < c->width; ++j)
                            dst[j] = src[j];
                    }
                }
                if (++matched > 16 * LIMIT / width)
                    return 0;
            }
        }
        if (!pass) {
            out->rows = matched;
            out->data.n = matched * width;
            out->data.p = allocate(out->data.n ? out->data.n : 1);
            if (!out->data.p)
                return 0;
            unsigned offset = 0;
            for (unsigned i = 0; i < out->fields; ++i) {
                out->columns[i].offset = offset;
                offset += matched * out->columns[i].width;
            }
        }
    }
    return 1;
}

static int predicate_tail(struct View *v, const Unit *q) {
    if (*q++ != '=')
        return 0;
    spaces(&q);
    if (*q == '?') {
        ++q;
    } else if (*q == '\'') {
        // The ANSI entry point releases its converted query after OpenView.
        const Unit *start = ++q;
        unsigned n = 0;
        while (*q && *q != '\'') {
            if (++n > 65535)
                return 0;
            ++q;
        }
        if (*q++ != '\'')
            return 0;
        v->literal = allocate((n + 1) * sizeof(Unit));
        if (!v->literal)
            return 0;
        for (unsigned i = 0; i < n; ++i)
            v->literal[i] = start[i];
        v->literal[n] = 0;
    } else {
        return 0;
    }
    spaces(&q);
    return !*q;
}

static int prepare_join(struct Database *db, struct View *out, const Unit *fields,
                        unsigned count, Unit tables[2][64], const Unit *q) {
    if (!count || !identifier(&q, tables[1]) || !compare(tables[0], tables[1]) ||
        !keyword(&q, "WHERE"))
        return 0;
    struct View *input = allocate(2 * sizeof(*input));
    if (!input)
        return 0;
    struct JoinField columns[MAX_FIELDS], a, b;
    int ok = 0;
    if (!open_table(db, &input[0], tables[0]) || !open_table(db, &input[1], tables[1]))
        goto done;
    for (unsigned i = 0; i < count; ++i) {
        if (i)
            ++fields;
        if (!join_field(db, &fields, tables, input, &columns[i]))
            goto done;
    }
    if (!join_field(db, &q, tables, input, &a) || *q++ != '=' ||
        !join_field(db, &q, tables, input, &b) || a.side == b.side)
        goto done;
    unsigned projected = count, order[MAX_ORDER], keys = 0;
    struct JoinField field;
    if (upper(*q) == 'A') {
        if (!keyword(&q, "AND") || !join_field(db, &q, tables, input, &field) ||
            !input[field.side].columns[field.index].text || !predicate_tail(out, q))
            goto done;
        out->filter = join_column(columns, &count, field) + 1;
        if (out->filter > MAX_FIELDS)
            goto done;
    } else if (*q) {
        if (!keyword(&q, "ORDER") || !keyword(&q, "BY"))
            goto done;
        do {
            if (keys)
                ++q;
            if (keys == MAX_ORDER || !join_field(db, &q, tables, input, &field) ||
                input[field.side].columns[field.index].binary)
                goto done;
            order[keys] = join_column(columns, &count, field);
            if (order[keys++] == MAX_FIELDS)
                goto done;
        } while (*q == ',');
        if (*q)
            goto done;
    }
    unsigned key[2];
    key[a.side] = a.index;
    key[b.side] = b.index;
    out->fields = count;
    ok = join_rows(db, out, input, columns, key) && (!keys || order_rows(out, order, keys));
    out->fields = projected;
done:
    discard(input[0].data.p);
    discard(input[1].data.p);
    discard(input);
    return ok;
}

static int prepare(struct Database *db, struct View *v, const Unit *q) {
    if (!keyword(&q, "SELECT"))
        return 0;
    spaces(&q);
    const Unit *fields = q;
    unsigned count = 0;
    Unit name[64], tables[2][64];
    Unit *table = tables[0];
    if (*q == '*')
        ++q;
    else
        for (;;) {
            if (++count > MAX_FIELDS || !identifier(&q, name))
                return 0;
            if (*q == '.') {
                ++q;
                if (!identifier(&q, name))
                    return 0;
            }
            if (*q != ',')
                break;
            ++q;
        }
    if (!keyword(&q, "FROM") || !identifier(&q, table))
        return 0;
    if (*q == ',')
        return prepare_join(db, v, fields, count, tables, q + 1);
    if (!open_table(db, v, table))
        return 0;
    unsigned total = v->fields;
    if (upper(*q) == 'O') {
        if (!order_table(db, v, table, q))
            return 0;
    } else if (*q) {
        if (!keyword(&q, "WHERE") || !identifier(&q, name))
            return 0;
        if (*q == '.') {
            ++q;
            if (compare(name, table) || !identifier(&q, name))
                return 0;
        }
        unsigned j = 0;
        while (j < total && !matches(db, v->columns[j].name, name))
            ++j;
        if (j == total || !v->columns[j].text || !predicate_tail(v, q))
            return 0;
        v->filter = j + 1;
    }
    if (count)
        v->fields = count;
    for (unsigned i = 0; i < count; ++i) {
        if (i)
            ++fields;
        if (!identifier(&fields, name))
            return 0;
        if (*fields == '.') {
            ++fields;
            if (compare(name, table) || !identifier(&fields, name))
                return 0;
        }
        unsigned j = 0;
        while (j < total && !matches(db, v->columns[j].name, name))
            ++j;
        if (j == total)
            return 0;
        v->projection[i] = j;
    }
    return 1;
}

// HOLD and FREE keep temporary rows in memory. A session holds them until
// it ends, so both only verify the table.
static int prepare_alter(struct Database *db, const Unit *q) {
    Unit table[64];
    if (!keyword(&q, "ALTER") || !keyword(&q, "TABLE") || !identifier(&q, table) ||
        !table_id(db, table))
        return 0;
    static const char *const words[] = {"HOLD", "FREE"};
    for (unsigned i = 0; i < 2; ++i) {
        const Unit *p = q;
        const char *word = words[i];
        while (*word && upper(*p) == *word)
            ++p, ++word;
        spaces(&p);
        if (!*word && !*p)
            return 1;
    }
    return 0;
}

unsigned API MsiDatabaseOpenViewW(unsigned h, const Unit *query, unsigned *out) {
    if (!out || !query)
        return INVALID;
    *out = 0;
    lock_slots();
    struct Slot *s = lookup(h, DATABASE);
    if (!s)
        return finish(BAD_HANDLE);
    struct View *v = allocate(sizeof(*v));
    if (!v)
        return finish(NO_MEMORY);
    if (!(s->session && prepare_properties(v, query)) && !prepare_alter(s->db, query) &&
        !prepare(s->db, v, query)) {
        free_view(v);
        return finish(BAD_QUERY);
    }
    // The view can outlive both the database handle and the session.
    // Views of the Registry table can add rows to the installation.
    int shared = s->session && (v->live || (v->table_id && matches(s->db, v->table_id, L"Registry")));
    struct Session *session = shared ? share_properties(s->session) : NULL;
    if (!shared || session)
        *out = add_slot(VIEW, s->db, v, 0);
    if (*out)
        slots[*out % SLOTS].session = session;
    else {
        free_view(v);
        release_session(session);
    }
    return finish(*out ? 0 : NO_MEMORY);
}
static unsigned read_field(struct Slot *, unsigned, struct RecordField *, Unit **);

unsigned API MsiViewExecute(unsigned h, unsigned params) {
    lock_slots();
    struct Slot *s = lookup(h, VIEW);
    if (!s)
        return finish(BAD_HANDLE);
    struct View *v = s->view;
    v->executed = 0;
    if (v->filter) {
        Unit *scratch = NULL;
        struct RecordField value = {v->literal, INT32_MIN, 0};
        unsigned result = 0;
        if (v->literal) {
            if (params)
                return finish(NOT_SUPPORTED);
        } else {
            struct Slot *record = lookup(params, RECORD);
            if (!record || !record->count)
                return finish(INVALID);
            result = read_field(record, 1, &value, &scratch);
            if (!result && value.number != INT32_MIN)
                result = NOT_SUPPORTED;
        }
        v->bound = 0;
        if (!result && v->live) {
            result = execute_properties(s, value.text ? value.text : L"");
        } else if (!result && value.text && *value.text) {
            // Compare bytes in the database code page, including non-ASCII
            // values. A substitution during conversion cannot be a match.
            unsigned n = 0;
            while (value.text[n])
                ++n;
            int used_default = 0;
            int *used = s->db->codepage == 65001 ? NULL : &used_default;
            int bytes = WideCharToMultiByte(s->db->codepage, 0, value.text, n, NULL, 0, NULL, used);
            char *encoded = bytes > 0 ? allocate(bytes) : NULL;
            if (!encoded)
                result = bytes > 0 ? NO_MEMORY : 1627;
            else if (WideCharToMultiByte(s->db->codepage, 0, value.text, n, encoded, bytes,
                                         NULL, used) != bytes)
                result = 1627;
            else if (!used_default) {
                for (unsigned id = 1; id < s->db->pool.n / 4; ++id) {
                    unsigned start = s->db->offsets[id];
                    if (s->db->offsets[id + 1] - start != (unsigned)bytes)
                        continue;
                    int i = 0;
                    while (i < bytes && s->db->data.p[start + i] == (Byte)encoded[i])
                        ++i;
                    if (i == bytes) {
                        v->bound = id;
                        break;
                    }
                }
            }
            discard(encoded);
        }
        discard(scratch);
        if (result)
            return finish(result);
    } else if (params)
        return finish(NOT_SUPPORTED);
    else if (v->live) {
        unsigned result = execute_properties(s, NULL);
        if (result)
            return finish(result);
    }
    s->view->executed = 1;
    s->view->position = 0;
    return finish(0);
}
unsigned API MsiViewFetch(unsigned h, unsigned *out) {
    if (!out)
        return INVALID;
    *out = 0;
    lock_slots();
    struct Slot *s = lookup(h, VIEW);
    if (!s)
        return finish(BAD_HANDLE);
    struct View *v = s->view;
    if (!v->executed)
        return finish(1627);
    if (v->live)
        return finish(fetch_property(s, out));
    if (v->filter) {
        if (!v->bound)
            return finish(NO_MORE);
        while (v->position < v->rows && key_at(v, v->filter - 1, v->position) != v->bound)
            ++v->position;
    }
    if (v->position == v->rows)
        return finish(NO_MORE);
    unsigned row = v->order ? v->order[v->position] : v->position;
    *out = add_slot(RECORD, s->db, v, row);
    if (*out)
        ++v->position;
    return finish(*out ? 0 : NO_MEMORY);
}

unsigned API MsiCreateRecord(unsigned count) {
    if (count > 65535)
        return 0;
    lock_slots();
    unsigned handle = add_slot(RECORD, NULL, NULL, 0);
    if (handle)
        slots[handle % SLOTS].count = count;
    return finish(handle);
}

unsigned API MsiRecordGetFieldCount(unsigned h) {
    lock_slots();
    struct Slot *s = lookup(h, RECORD);
    return finish(s ? s->count : UINT32_MAX);
}

// Read a projected database field or its record-local replacement. Text
// converted from the database belongs to the caller until discard(scratch).
static unsigned read_field(struct Slot *s, unsigned field, struct RecordField *out,
                           Unit **scratch) {
    out->number = INT32_MIN; // MSI_NULL_INTEGER
    out->text = NULL;
    if (field > s->count)
        return 0;
    if (s->fields && s->fields[field].changed) {
        *out = s->fields[field];
        return 0;
    }
    if (!field || !s->view)
        return 0;
    struct View *v = s->view;
    const struct Column *c = &v->columns[v->projection[field - 1]];
    const Byte *p = v->data.p + c->offset + s->row * c->width;
    unsigned x = c->width == 2 ? u16(p) : u32(p);
    if (!x || c->binary)
        return 0;
    if (!c->text) {
        out->number = (int)(x - (c->width == 2 ? 0x8000u : 0x80000000u));
        return 0;
    }
    struct Database *db = s->db;
    if (x >= db->pool.n / 4)
        return OPEN_FAILED;
    unsigned len = db->offsets[x + 1] - db->offsets[x];
    if (!len)
        return 0;
    *scratch = allocate((len + 1) * sizeof(Unit));
    if (!*scratch)
        return NO_MEMORY;
    if (MultiByteToWideChar(db->codepage, 0, (const char *)db->data.p + db->offsets[x],
                            len, *scratch, len) <= 0)
        return 1627;
    out->text = *scratch;
    return 0;
}

unsigned API MsiRecordGetStringW(unsigned h, unsigned field, Unit *out, unsigned *size) {
    if (!size)
        return INVALID;
    lock_slots();
    struct Slot *s = lookup(h, RECORD);
    if (!s)
        return finish(BAD_HANDLE);
    Unit integer[12], *digits = integer + 11, *scratch = NULL;
    *digits = 0;
    struct RecordField f;
    unsigned status = read_field(s, field, &f, &scratch);
    if (!status) {
        if (f.number != INT32_MIN) {
            unsigned mag = f.number < 0 ? -f.number : f.number;
            do {
                *--digits = '0' + mag % 10;
            } while ((mag /= 10));
            if (f.number < 0)
                *--digits = '-';
        }
        if (!copy(f.text ? f.text : digits, out, size))
            status = MORE_DATA;
    }
    discard(scratch);
    return finish(status);
}

static int record_number(const Unit *text) {
    int negative = *text == '-';
    if (negative)
        ++text;
    if (!*text)
        return INT32_MIN;
    int value = 0;
    while (*text) {
        int digit = *text++ - '0';
        if (digit < 0 || digit > 9 || value > (INT32_MAX - digit) / 10)
            return INT32_MIN;
        value = value * 10 + digit;
    }
    return negative ? -value : value;
}

int API MsiRecordGetInteger(unsigned h, unsigned field) {
    lock_slots();
    struct Slot *s = lookup(h, RECORD);
    Unit *scratch = NULL;
    struct RecordField f;
    int result = INT32_MIN;
    if (s && !read_field(s, field, &f, &scratch))
        result = f.text ? record_number(f.text) : f.number;
    discard(scratch);
    finish(0);
    return result;
}

static int binary_field(struct Slot *s, unsigned field) {
    if (!s || !field || !s->view || field > s->count || (s->fields && s->fields[field].changed))
        return 0;
    unsigned index = s->view->projection[field - 1];
    return s->view->columns[index].binary && key_at(s->view, index, s->row);
}

int API MsiRecordIsNull(unsigned h, unsigned field) {
    lock_slots();
    struct Slot *s = lookup(h, RECORD);
    Unit *scratch = NULL;
    struct RecordField f;
    if (binary_field(s, field))
        return finish(0);
    int result = !s || read_field(s, field, &f, &scratch) ||
                 (!f.text && f.number == INT32_MIN);
    discard(scratch);
    return finish(result);
}

static unsigned set_field(unsigned h, unsigned field, int number, const Unit *text,
                          const char *ansi) {
    lock_slots();
    struct Slot *s = lookup(h, RECORD);
    if (!s || field > s->count)
        return finish(s ? INVALID : BAD_HANDLE);
    if (!s->fields) {
        s->fields = allocate((s->count + 1) * sizeof(*s->fields));
        if (!s->fields)
            return finish(NO_MEMORY);
    }
    unsigned len = 0;
    while ((text && text[len]) || (ansi && ansi[len]))
        if (++len > LIMIT)
            return finish(INVALID);
    Unit *value = NULL;
    if (len) {
        value = allocate((len + 1) * sizeof(Unit));
        if (!value)
            return finish(NO_MEMORY);
        if (text) {
            for (unsigned i = 0; i < len; ++i)
                value[i] = text[i];
        } else if (MultiByteToWideChar(0, 0, ansi, len, value, len) <= 0) {
            discard(value);
            return finish(1627);
        }
    }
    discard(s->fields[field].text);
    s->fields[field] = (struct RecordField){value, number, 1};
    return finish(0);
}
unsigned API MsiRecordSetInteger(unsigned h, unsigned field, int value) {
    return set_field(h, field, value, NULL, NULL);
}
unsigned API MsiRecordSetStringW(unsigned h, unsigned field, const Unit *value) {
    return set_field(h, field, INT32_MIN, value, NULL);
}
unsigned API MsiRecordSetStringA(unsigned h, unsigned field, const char *value) {
    return set_field(h, field, INT32_MIN, NULL, value);
}
unsigned API MsiRecordClearData(unsigned h) {
    lock_slots();
    struct Slot *s = lookup(h, RECORD);
    if (!s)
        return finish(BAD_HANDLE);
    if (s->view && !--s->view->refs)
        free_view(s->view);
    s->view = NULL;
    clear_fields(s);
    return finish(0);
}

// Object streams use the unprefixed CFB name Table.PrimaryKey [...], with
// at most 31 packed UTF-16 code units (62 decoded identifier characters).
static int append_key(struct Database *db, Unit *name, unsigned *n, unsigned id) {
    if (!id || id >= db->pool.n / 4)
        return 0;
    unsigned start = db->offsets[id], len = db->offsets[id + 1] - start;
    if (!len || *n >= 62)
        return 0;
    int units = MultiByteToWideChar(db->codepage, 0, (const char *)db->data.p + start,
                                    len, name + *n, 62 - *n);
    if (units <= 0)
        return 0;
    *n += units;
    return 1;
}

static unsigned load_object(struct Slot *s, struct Stream *out) {
    struct View *v = s->view;
    Unit name[63];
    unsigned n = 0, keys = 0;
    if (!append_key(s->db, name, &n, v->table_id))
        return NOT_SUPPORTED;
    for (unsigned i = 0; i < v->physical; ++i) {
        if (!v->columns[i].primary)
            continue;
        if (!v->columns[i].text || n >= 62)
            return NOT_SUPPORTED;
        name[n++] = '.';
        if (!append_key(s->db, name, &n, key_at(v, i, s->row)))
            return OPEN_FAILED;
        ++keys;
    }
    name[n] = 0;
    return keys && find_stream(s->db, name, out, 0) ? 0 : OPEN_FAILED;
}

// Called with the lock held. The record keeps the data it has loaded.
static unsigned open_cursor(struct Slot *s, unsigned field, struct Cursor **out) {
    if (!s || !binary_field(s, field))
        return s ? INVALID : BAD_HANDLE;
    struct Cursor *cursor = s->streams;
    while (cursor && cursor->field != field)
        cursor = cursor->next;
    if (!cursor) {
        cursor = allocate(sizeof(*cursor));
        if (!cursor)
            return NO_MEMORY;
        unsigned status = load_object(s, &cursor->data);
        if (status) {
            discard(cursor->data.p);
            discard(cursor);
            return status;
        }
        cursor->field = field;
        cursor->next = s->streams;
        s->streams = cursor;
    }
    *out = cursor;
    return 0;
}

unsigned API MsiRecordReadStream(unsigned h, unsigned field, Byte *out, unsigned *size) {
    if (!size)
        return INVALID;
    lock_slots();
    struct Cursor *cursor;
    unsigned status = open_cursor(lookup(h, RECORD), field, &cursor);
    if (status)
        return finish(status);
    unsigned remaining = cursor->data.n - cursor->pos;
    if (out) {
        if (remaining > *size)
            remaining = *size;
        for (unsigned i = 0; i < remaining; ++i)
            out[i] = cursor->data.p[cursor->pos++];
    }
    *size = remaining;
    return finish(0);
}
